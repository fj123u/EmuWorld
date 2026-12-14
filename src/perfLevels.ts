// Numbers of the overlay's Perfs strip (see PerfStrip.tsx and src-tauri/src/perf.rs).

/** What `get_game_perf` returns (src-tauri/src/perf.rs, snake_case). */
export interface PerfSnapshot {
  running: boolean;
  game_cpu: number | null;
  game_ram_bytes: number | null;
  system_cpu: number;
  ram_used_bytes: number;
  ram_total_bytes: number;
  session_secs: number;
}

export type PerfLevel = "ok" | "warn" | "high";

/** Normal below 80 %, warning from 80 to 95 %, high above 95 %. */
export function perfLevel(percent: number): PerfLevel {
  if (percent > 95) return "high";
  if (percent >= 80) return "warn";
  return "ok";
}

/** `part` as a percentage of `total` (0 when the total is unknown). */
export function percentOf(part: number, total: number): number {
  return total > 0 ? (part / total) * 100 : 0;
}

/** Bytes as gigabytes with one decimal. */
export function formatGb(bytes: number): string {
  return (bytes / 1024 ** 3).toFixed(1);
}

/** Seconds as H:MM:SS. */
export function formatSession(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const two = (n: number) => String(n).padStart(2, "0");
  return `${Math.floor(s / 3600)}:${two(Math.floor((s % 3600) / 60))}:${two(s % 60)}`;
}
