# Perfs dans l'overlay Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A "Perfs" strip at the top of the in-game overlay showing the emulator's CPU and RAM, the whole PC's CPU and RAM, and the session time, refreshed every second.

**Architecture:** A new Rust module `perf.rs` remembers the emulator process of the running game (PID at launch + executable name to find a successor) and answers a `get_game_perf` command with one snapshot, measured with the `sysinfo` crate (Windows and Linux). The overlay renders a `PerfStrip` component that polls that command every second; colour thresholds live in a small pure TS module.

**Tech Stack:** Rust (Tauri v2 commands, `sysinfo` crate), React 19 + TypeScript, Vitest + Testing Library.

**Spec:** docs/superpowers/specs/2026-12-15-perfs-overlay-design.md

## Global Constraints

- Shown values: emulator CPU in % **of the whole PC** (100 % = every core busy), emulator RAM in GB, PC CPU %, PC RAM used / total, session time.
- Refresh **every second** while the overlay is open; nothing polls when it is closed.
- Colours: normal below 80 %, **warn (orange)** from 80 to 95 % inclusive, **high (red)** above 95 %. Applied to PC CPU, PC RAM, emulator CPU, and emulator RAM measured against total RAM.
- No game running, or emulator process not found → the strip shows "Aucun jeu en cours" / "No game running" (PC numbers may still show), never an error.
- No FPS, no latency, no permanent corner window (out of scope).
- Every visible text via `t("perf.…")`, keys in both `src/i18n/fr.ts` and `src/i18n/en.ts`.
- Logs (`push_log`): when tracking of a process starts, when it ends, and once (WARN) when the tracked process can't be found. Never log anything else per poll (the strip polls every second).
- Windows **and** Linux: no Windows-only API in `perf.rs`.
- Case-insensitive file system: don't create two files differing only by case (e.g. `perfStrip.ts` + `PerfStrip.tsx`).
- Work on branch `perfs-overlay`; `src/App.tsx` is stored with CRLF and odd endings — stage it with `git -c core.autocrlf=false`, and check `git diff --cached --stat` shows only real changes.

## Review Focus

1. RPCS3-style relaunch: the launched PID exits but a process with the same executable keeps running → the strip keeps showing it (Task 1 `pick_process` test).
2. Overlay opened with no game running → PC numbers + "Aucun jeu en cours" (Task 1 untracked snapshot test, Task 2 render test).
3. The command fails (backend error) → no crash, strip shows "Aucun jeu en cours" (Task 2 test).
4. A process using several cores reports more than 100 % per sysinfo → shown as at most 100 % of the PC (Task 1 `cpu_share` test).
5. Closing the overlay stops the polling (Task 2 unmount test); RAM total of 0 never divides by zero (Task 2 `percentOf` test).

---

### Task 1: Rust process tracking and `get_game_perf`

**Files:**
- Create: `src-tauri/src/perf.rs` (with its own `#[cfg(test)] mod tests`)
- Modify: `src-tauri/Cargo.toml` (add `sysinfo = "0.40"`; keep default features unless a smaller set covers CPU, memory and processes), `src-tauri/src/lib.rs` (`mod perf;`, register `perf::get_game_perf` in the invoke handler, call `perf::track` / `perf::untrack` in `launch_game`), `src/test/tauriMock.ts` (handler)

**Interfaces:**
- Produces (Rust):
  - `#[derive(Serialize, Clone, Debug, PartialEq)] pub struct PerfSnapshot { pub running: bool, pub game_cpu: Option<f32>, pub game_ram_bytes: Option<u64>, pub system_cpu: f32, pub ram_used_bytes: u64, pub ram_total_bytes: u64, pub session_secs: u64 }` (field names serialized as-is, snake_case).
  - `pub fn cpu_share(process_cpu: f32, cores: usize) -> f32` — sysinfo's per-process % (100 per busy core) → % of the PC, clamped to 0..=100; `cores == 0` → 0.
  - `pub fn pick_process(candidates: &[(u32, String)], pid: u32, exe_name: &str) -> Option<u32>` — the tracked PID if it is in the list with a matching name, else the first candidate whose name matches `exe_name`, else None. Name match: case-insensitive, ignoring a `.exe` suffix on either side, and comparing only the first 15 characters (Linux `comm` is cut at 15).
  - `pub fn track(pid: u32, exe_name: &str)`, `pub fn untrack()` — global state (`OnceLock<Mutex<…>>`) with pid, exe name and start `Instant`; `track` logs INFO `Perfs: suivi de {exe} (pid {pid})`, `untrack` logs INFO `Perfs: suivi terminé ({exe}, {n} s)` only if something was tracked.
  - `#[tauri::command] pub fn get_game_perf() -> PerfSnapshot` — keeps one `sysinfo::System` in a static `Mutex` and refreshes CPU, memory and processes on each call (the first call's CPU values may be 0; that's expected). Untracked → `running: false`, game fields `None`, session 0. Tracked but no matching process → `running: false` and log WARN `Perfs: processus {exe} introuvable` once per tracked session.
- Produces (mock): `get_game_perf: () => ({ running: false, game_cpu: null, game_ram_bytes: null, system_cpu: 0, ram_used_bytes: 0, ram_total_bytes: 0, session_secs: 0 })` in `defaultHandlers()`.

- [ ] **Step 1: Write the failing tests** in `perf.rs`:
  - `cpu_share_is_a_share_of_the_whole_pc`: `cpu_share(400.0, 8) == 50.0`; `cpu_share(900.0, 8) == 100.0`; `cpu_share(-5.0, 4) == 0.0`; `cpu_share(50.0, 0) == 0.0`.
  - `the_launched_process_is_preferred_then_a_successor`: candidates `[(10, "rpcs3.exe"), (20, "RPCS3.exe"), (30, "other.exe")]` → `pick_process(.., 20, "rpcs3.exe") == Some(20)`; `pick_process(.., 99, "rpcs3.exe") == Some(10)`; `pick_process(.., 30, "rpcs3.exe") == Some(10)` (pid 30 has another name); `pick_process(.., 1, "dolphin.exe") == None`; Linux comm: `[(5, "duckstation-qt-")]` with `"duckstation-qt-x64-ReleaseLTCG"` → `Some(5)`; `[(6, "ppsspp")]` with `"PPSSPPWindows64.exe"` → `None`.
  - `a_snapshot_without_a_game_has_only_pc_numbers`: after `untrack()`, `get_game_perf()` has `running == false`, `game_cpu == None`, `game_ram_bytes == None`, `session_secs == 0`, `ram_total_bytes > 0`.
  - `a_tracked_process_is_measured`: `track(std::process::id(), <current exe file name>)` → `get_game_perf()` has `running == true`, `game_ram_bytes > Some(0)`, `game_cpu.is_some()`; then `untrack()` → `running == false`. (These two share global state: run them in one test or guard with a test-local `Mutex`.)
- [ ] **Step 2: Run** `cd src-tauri && cargo test perf::` — Expected: FAIL (module/functions missing).
- [ ] **Step 3: Implement** `perf.rs` per the Interfaces block; add the dependency; `mod perf;` in lib.rs; register `perf::get_game_perf`.
- [ ] **Step 4: Wire `launch_game`** (lib.rs, the ROM-context branch after `cmd.spawn()`): `perf::track(child.id(), &exe_name)` once the child is spawned; `perf::untrack()` in the wait thread right before the `game-closed` emit. No tracking for a bare emulator launch (no ROM context).
- [ ] **Step 5: Add the mock handler** in `src/test/tauriMock.ts`.
- [ ] **Step 6: Run** `cd src-tauri && cargo test` and `npx tsc --noEmit` — Expected: all pass.
- [ ] **Step 7: Commit** `src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/src/perf.rs src-tauri/src/lib.rs src/test/tauriMock.ts` — "feat(perf): track the game's emulator process and measure CPU / RAM".

### Task 2: `PerfStrip` in the overlay

**Files:**
- Create: `src/perfLevels.ts`, `src/perfLevels.test.ts`, `src/PerfStrip.tsx`, `src/PerfStrip.test.tsx`
- Modify: `src/App.tsx` (render `<PerfStrip />` in `OverlayWindow`, between the header row with the tabs and the tab content — or right above the tab row; visible on every tab), `src/App.css` (`.perf-strip*` rules; the overlay is always dark), `src/i18n/fr.ts`, `src/i18n/en.ts`

**Interfaces:**
- Consumes: `get_game_perf` → `PerfSnapshot` (Task 1, snake_case fields).
- Produces:
  - `src/perfLevels.ts`: `export type PerfLevel = "ok" | "warn" | "high"`; `export function perfLevel(percent: number): PerfLevel` (<80 ok, 80..=95 warn, >95 high); `export function percentOf(part: number, total: number): number` (0 when total ≤ 0); `export function formatGb(bytes: number): string` (one decimal, `(bytes / 1024 ** 3).toFixed(1)`); `export function formatSession(secs: number): string` (`H:MM:SS`); `export interface PerfSnapshot` mirroring the Rust struct.
  - `src/PerfStrip.tsx`: `export default function PerfStrip()` — polls `invoke<PerfSnapshot>("get_game_perf")` immediately and every 1000 ms; clears the interval on unmount; a rejected call keeps the last values (or shows the no-game state if none yet).
- Displayed (labels via t): `perf.title` "Perfs"/"Perf", `perf.emulator` "Émulateur"/"Emulator", `perf.system` "PC"/"PC", `perf.cpu` "Processeur {value} %"/"CPU {value} %", `perf.ram` "RAM {value} Go"/"RAM {value} GB", `perf.ramOf` "RAM {used} / {total} Go"/"RAM {used} / {total} GB", `perf.session` "Session {value}"/"Session {value}", `perf.noGame` "Aucun jeu en cours"/"No game running". CPU values rounded to integers. Each value element gets class `perf-strip__value` plus `perf-strip__value--warn` or `perf-strip__value--high` from `perfLevel` (orange `#f59e0b`, red `#ef4444`).
- No interactive element (no gamepad class needed).

- [ ] **Step 1: Write the failing tests.**
  - `perfLevels.test.ts`: `perfLevel(79.9) == "ok"`, `perfLevel(80) == "warn"`, `perfLevel(95) == "warn"`, `perfLevel(95.1) == "high"`; `percentOf(4, 16) == 25`, `percentOf(5, 0) == 0`; `formatGb(1610612736) == "1.5"`; `formatSession(3909) == "1:05:09"`, `formatSession(59) == "0:00:59"`.
  - `PerfStrip.test.tsx` (mock `get_game_perf` with `mockBackend({ get_game_perf: … })` from `src/test/tauriMock.ts`, or the pattern other component tests use):
    - running snapshot `{ running: true, game_cpu: 25.4, game_ram_bytes: 2147483648, system_cpu: 85, ram_used_bytes: 15.5 * 1024**3, ram_total_bytes: 16 * 1024**3, session_secs: 3909 }` → text contains "25 %", "2.0", "85 %", "15.5 / 16.0", "1:05:09"; the PC CPU value has class `perf-strip__value--warn`, the PC RAM value (96.9 %) has `perf-strip__value--high`.
    - `{ running: false, … }` → shows the `perf.noGame` text and no emulator values.
    - `get_game_perf` rejecting → renders the `perf.noGame` text, no thrown error.
    - with fake timers: 2 calls after advancing 1000 ms; after unmount and advancing 3000 ms, no further call.
- [ ] **Step 2: Run** `npx vitest run src/perfLevels.test.ts src/PerfStrip.test.tsx` — Expected: FAIL (modules missing).
- [ ] **Step 3: Implement** `perfLevels.ts`, `PerfStrip.tsx`, the CSS, the i18n keys, and render it in `OverlayWindow`.
- [ ] **Step 4: Run** the two test files, then `npx tsc --noEmit` and full `npx vitest run` — Expected: all pass.
- [ ] **Step 5: Commit** (App.tsx with `-c core.autocrlf=false`) — "feat(overlay): Perfs strip with CPU, RAM and session time".

### Task 3: Changelog, plan, full check

**Files:**
- Modify: `src/changelog.ts` (add a line to the existing newest, unreleased entry `3.3.0`), `scratch/plan.md` (l.34 "Performance monitoring")

- [ ] **Step 1:** Changelog line in French, emoji first, e.g. "📊 Overlay en jeu : un bandeau Perfs montre le processeur et la RAM de l'émulateur et du PC, et la durée de la session".
- [ ] **Step 2:** `scratch/plan.md`: mark "Performance monitoring" as `[~]` with "processeur / RAM / session faits (15/12) ; FPS et latence pas mesurables de l'extérieur".
- [ ] **Step 3: Run** `npm run test:all` — Expected: tsc OK, all Vitest files pass, all cargo tests pass.
- [ ] **Step 4: Commit** `src/changelog.ts scratch/plan.md` — "docs: changelog and plan for the overlay perf strip"; push branch `perfs-overlay`.
