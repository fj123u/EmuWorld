import { readFileSync, readdirSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { CLOUD_MAX_LAUNCHES, CLOUD_MAX_SECONDS, playtimeGameRow } from "./App";

const entry = (seconds: number, launches = 1, longest_session = 0) => ({
  console: "NES", name: "Zelda", seconds, launches, last_played: null, first_played: null,
  favorite: false, last_emulator_id: null, longest_session,
});

/** Lowest `<column> <= N` of the playtime_games checks, migrations applied in order. */
function lowestCap(column: string) {
  const dir = "supabase/migrations";
  const sql = readdirSync(dir).sort().map((f) => readFileSync(`${dir}/${f}`, "utf8")).join("\n");
  const dropped = new Set([...sql.matchAll(/drop constraint if exists (\w+)/g)].map((m) => m[1]));
  const caps = [...sql.matchAll(/add constraint (\w+) CHECK \((.*)\);/g)]
    .filter((m) => !dropped.has(m[1]))
    .flatMap((m) => [...m[2].matchAll(new RegExp(`\\b${column} <= (\\d+)`, "g"))].map((c) => Number(c[1])));
  return Math.min(...caps);
}

describe("playtime cloud limits", () => {
  // The database refused more than 876,000 s (243 h) for one game, and as all
  // games go in one upsert, a single long game blocked the sync of every game.
  it("the database accepts 1000 hours of play for one game", () => {
    expect(lowestCap("seconds")).toBe(CLOUD_MAX_SECONDS);
    expect(CLOUD_MAX_SECONDS).toBeGreaterThanOrEqual(1000 * 3600);
  });

  it("the app's limits are the database's", () => {
    expect(lowestCap("launches")).toBe(CLOUD_MAX_LAUNCHES);
    expect(lowestCap("longest_session")).toBe(CLOUD_MAX_SECONDS);
  });

  it("never sends a row the database would refuse", () => {
    const row = playtimeGameRow("me", entry(5_000_000, 250_000, 9_000_000));
    expect(row.seconds).toBe(CLOUD_MAX_SECONDS);
    expect(row.launches).toBe(CLOUD_MAX_LAUNCHES);
    expect(row.longest_session).toBe(CLOUD_MAX_SECONDS);
    expect(playtimeGameRow("me", entry(-3, 2)).seconds).toBe(0);
    expect(playtimeGameRow("me", entry(4000.7, 2)).seconds).toBe(4000);
  });
});
