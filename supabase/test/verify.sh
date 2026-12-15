#!/usr/bin/env bash
# Rebuilds the database from supabase/migrations/ in a throwaway Postgres 17
# (Docker) and checks that its structure is the live project's:
#   - the md5 of each kind of fingerprint line must equal live-hashes.txt,
#     which was read from the live project (supabase/tools/live_hashes.sql);
#   - the full list must equal live-fingerprint.txt, if present.
# Usage: bash supabase/test/verify.sh           (check)
#        bash supabase/test/verify.sh --write   (after a schema change and new
#            live-hashes.txt: regenerates live_hashes.sql and, when every hash
#            matches, live-fingerprint.txt)
# Needs Docker; touches nothing but its own container.
set -euo pipefail
cd "$(dirname "$0")/../.."

hashes=supabase/test/live-hashes.txt
hash_query=supabase/tools/live_hashes.sql
reference=supabase/test/live-fingerprint.txt
mode="${1:-}"
work=$(mktemp -d)
name="emuworld-schema-check-$$"

# live_hashes.sql is fingerprint.sql with its last line turned into the
# per-kind md5 that live-hashes.txt holds: it must stay exactly that.
hash_select='select k || '\''|'\'' || n || '\''|'\'' || h from (select split_part(line, '\''|'\'', 1) as k, count(*) as n, md5(string_agg(line, chr(10) order by line collate "C")) as h from lines group by 1 union all select '\''ALL'\'', count(*), md5(string_agg(line, chr(10) order by line collate "C")) from lines) x order by k collate "C";'
make_hash_query() {
  echo "-- Generated from supabase/fingerprint.sql by supabase/test/verify.sh --write: do not edit."
  echo "-- Run it on the live project (Supabase SQL editor or execute_sql, default search_path)"
  echo "-- and put its rows below the header of supabase/test/live-hashes.txt."
  local last='select line from lines order by line collate "C";'
  while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    if [ "$line" = "$last" ]; then printf '%s\n' "$hash_select"; else printf '%s\n' "$line"; fi
  done < supabase/fingerprint.sql
}
if [ "$mode" = "--write" ]; then
  make_hash_query > "$hash_query"
elif ! diff <(make_hash_query) <(tr -d '\r' < "$hash_query") > /dev/null; then
  echo "FAIL: $hash_query is out of date with supabase/fingerprint.sql (run verify.sh --write)."
  exit 1
fi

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
run_psql -At < "$hash_query" | tr -d '\r' > "$work/hashes.txt"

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

# The hash query must compute exactly what this script computes.
if ! diff <(tr -d '\r' < "$hashes" | grep -v -e '^#' -e '^[[:space:]]*$') "$work/hashes.txt" > "$work/hash-diff.txt"; then
  echo "live_hashes.sql gives other rows than $hashes (< file, > rebuilt):"
  cat "$work/hash-diff.txt"
  status=1
fi

if [ -f "$reference" ]; then
  if ! diff <(tr -d '\r' < "$reference") "$work/fingerprint.txt" > "$work/diff.txt"; then
    if [ "$mode" = "--write" ]; then
      # After a schema change the old list is out of date by definition: the
      # hashes taken from live are the check, the diff is only shown.
      echo "Changes since $reference (< old, > new):"
      cat "$work/diff.txt"
    else
      echo "Differences with $reference (< live, > rebuilt):"
      cat "$work/diff.txt"
      status=1
    fi
  fi
fi

if [ "$status" -ne 0 ]; then
  echo "FAIL: the rebuilt schema is not the live one."
  exit 1
fi
if [ "$mode" = "--write" ]; then
  cp "$work/fingerprint.txt" "$reference"
  echo "Wrote $reference and $hash_query."
fi
echo "OK: the migrations rebuild the live schema."
