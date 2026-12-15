#!/usr/bin/env bash
# Rebuilds the database from supabase/migrations/ in a throwaway Postgres 17
# (Docker) and checks that its structure is the live project's:
#   - the md5 of each kind of fingerprint line must equal live-hashes.txt,
#     which was read from the live project (supabase/fingerprint.sql);
#   - the full list must equal live-fingerprint.txt, if present.
# Usage: bash supabase/test/verify.sh           (check)
#        bash supabase/test/verify.sh --write   (also writes live-fingerprint.txt,
#                                                only when every hash matches)
# Needs Docker; touches nothing but its own container.
set -euo pipefail
cd "$(dirname "$0")/../.."

hashes=supabase/test/live-hashes.txt
reference=supabase/test/live-fingerprint.txt
work=$(mktemp -d)
name="emuworld-schema-check-$$"

cleanup() { docker rm -f "$name" >/dev/null 2>&1 || true; rm -rf "$work"; }
trap cleanup EXIT

echo "Starting postgres:17…"
docker run -d --name "$name" -e POSTGRES_PASSWORD=test postgres:17 >/dev/null
# The image starts a temporary server for its init, then the real one.
for _ in $(seq 1 90); do
  if docker logs "$name" 2>&1 | grep -q 'PostgreSQL init process complete' \
     && docker exec "$name" pg_isready -U postgres -q 2>/dev/null; then
    break
  fi
  sleep 1
done
docker exec "$name" pg_isready -U postgres -q

run_psql() { docker exec -i "$name" psql -U postgres -d postgres -v ON_ERROR_STOP=1 -q "$@"; }

echo "Applying the prelude and the migrations…"
run_psql < supabase/test/prelude.sql
for migration in supabase/migrations/*.sql; do
  echo "  $migration"
  run_psql < "$migration"
done

run_psql -At < supabase/fingerprint.sql | tr -d '\r' > "$work/fingerprint.txt"

md5_of() { printf '%s' "$1" | md5sum | cut -d' ' -f1; }
status=0
while IFS='|' read -r kind count hash; do
  case "$kind" in ''|'#'*) continue ;; esac
  if [ "$kind" = ALL ]; then
    lines=$(cat "$work/fingerprint.txt")
  else
    lines=$(grep "^$kind|" "$work/fingerprint.txt" || true)
  fi
  got_count=$(printf '%s' "$lines" | grep -c '' || true)
  got_hash=$(md5_of "$lines")
  if [ "$got_hash" = "$hash" ] && [ "$got_count" = "$count" ]; then
    echo "  ok    $kind ($count)"
  else
    echo "  DIFF  $kind: live $count lines $hash, rebuilt $got_count lines $got_hash"
    status=1
  fi
done < <(tr -d '\r' < "$hashes")

if [ -f "$reference" ]; then
  if ! diff <(tr -d '\r' < "$reference") "$work/fingerprint.txt" > "$work/diff.txt"; then
    echo "Differences with $reference (< live, > rebuilt):"
    cat "$work/diff.txt"
    status=1
  fi
fi

if [ "$status" -ne 0 ]; then
  echo "FAIL: the rebuilt schema is not the live one."
  exit 1
fi
if [ "${1:-}" = "--write" ]; then
  cp "$work/fingerprint.txt" "$reference"
  echo "Wrote $reference."
fi
echo "OK: the migrations rebuild the live schema."
