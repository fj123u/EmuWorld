//! Performance of the running game: the emulator process launched with a
//! game is remembered (its PID, and its executable name to find a successor,
//! like RPCS3 relaunching itself) and measured for the overlay's Perfs strip.

use serde::Serialize;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

/// One reading for the overlay's Perfs strip.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PerfSnapshot {
    pub running: bool,
    pub game_cpu: Option<f32>,
    pub game_ram_bytes: Option<u64>,
    pub system_cpu: f32,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub session_secs: u64,
}

struct Tracked {
    pid: u32,
    exe_name: String,
    started: Instant,
    warned_missing: bool,
    /// The launched child hasn't been reaped yet, so its PID can't have been
    /// reused: it is the game whatever name it runs under now (the RetroArch
    /// redirect of RetroAchievements, an AppImage exec'ing its inner binary).
    launched_alive: bool,
}

fn tracked() -> &'static Mutex<Option<Tracked>> {
    static TRACKED: OnceLock<Mutex<Option<Tracked>>> = OnceLock::new();
    TRACKED.get_or_init(|| Mutex::new(None))
}

fn system() -> &'static Mutex<System> {
    static SYSTEM: OnceLock<Mutex<System>> = OnceLock::new();
    SYSTEM.get_or_init(|| Mutex::new(System::new()))
}

/// sysinfo counts a process's CPU as 100 % per busy core; the strip shows a
/// share of the whole PC (100 % = every core busy).
pub fn cpu_share(process_cpu: f32, cores: usize) -> f32 {
    if cores == 0 {
        return 0.0;
    }
    (process_cpu / cores as f32).clamp(0.0, 100.0)
}

/// Process names compared the way both systems give them: case-insensitive,
/// no `.exe`, at most 15 characters (Linux `comm` is cut there).
fn names_match(process_name: &str, exe_name: &str) -> bool {
    fn key(name: &str) -> String {
        let lower = name.trim().to_lowercase();
        let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
        stem.chars().take(15).collect()
    }
    let k = key(process_name);
    !k.is_empty() && k == key(exe_name)
}

/// The launched process (while it hasn't exited: whatever its name; after:
/// only if it still runs under its name), else a successor with the same
/// executable (RPCS3 relaunches itself), else none.
pub fn pick_process(candidates: &[(u32, String)], pid: u32, launched_alive: bool, exe_name: &str) -> Option<u32> {
    if candidates.iter().any(|(p, n)| *p == pid && (launched_alive || names_match(n, exe_name))) {
        return Some(pid);
    }
    candidates.iter().find(|(_, n)| names_match(n, exe_name)).map(|(p, _)| *p)
}

/// Remembers the emulator process launched with a game.
pub fn track(pid: u32, exe_name: &str) {
    crate::push_log("INFO", &format!("Perfs: suivi de {} (pid {})", exe_name, pid));
    if let Ok(mut t) = tracked().lock() {
        *t = Some(Tracked { pid, exe_name: exe_name.to_string(), started: Instant::now(), warned_missing: false, launched_alive: true });
    }
}

/// The launched process `pid` has exited (its successor, if any, is found by name).
pub fn launched_exited(pid: u32) {
    if let Ok(mut t) = tracked().lock() {
        if let Some(t) = t.as_mut().filter(|t| t.pid == pid) {
            t.launched_alive = false;
        }
    }
}

/// Forgets the session of `pid` at its end (not another game's).
pub fn untrack(pid: u32) {
    let Ok(mut t) = tracked().lock() else { return };
    if t.as_ref().is_some_and(|t| t.pid == pid) {
        let old = t.take().expect("checked above");
        crate::push_log("INFO", &format!("Perfs: suivi terminé ({}, {} s)", old.exe_name, old.started.elapsed().as_secs()));
    }
}

/// CPU and RAM of the game's emulator and of the PC, polled by the overlay
/// every second — off the main thread (`async`), and refreshing only the
/// launched process while it runs (a full process scan only to find a successor).
#[tauri::command(async)]
pub fn get_game_perf() -> PerfSnapshot {
    let mut sys = system().lock().unwrap_or_else(|e| e.into_inner());
    sys.refresh_cpu_usage();
    sys.refresh_memory();
    let mut snapshot = PerfSnapshot {
        running: false,
        game_cpu: None,
        game_ram_bytes: None,
        system_cpu: sys.global_cpu_usage().clamp(0.0, 100.0),
        ram_used_bytes: sys.used_memory(),
        ram_total_bytes: sys.total_memory(),
        session_secs: 0,
    };
    let Ok(mut guard) = tracked().lock() else { return snapshot };
    let Some(t) = guard.as_mut() else { return snapshot };
    snapshot.session_secs = t.started.elapsed().as_secs();

    let kind = ProcessRefreshKind::nothing().with_cpu().with_memory();
    if t.launched_alive {
        let pid = Pid::from_u32(t.pid);
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, kind);
        if let Some(p) = sys.process(pid) {
            snapshot.running = true;
            snapshot.game_cpu = Some(cpu_share(p.cpu_usage(), sys.cpus().len()));
            snapshot.game_ram_bytes = Some(p.memory());
            return snapshot;
        }
    }
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    let candidates: Vec<(u32, String)> = sys
        .processes()
        .iter()
        .map(|(pid, p)| (pid.as_u32(), p.name().to_string_lossy().to_string()))
        .collect();
    match pick_process(&candidates, t.pid, t.launched_alive, &t.exe_name).and_then(|pid| sys.process(Pid::from_u32(pid))) {
        Some(p) => {
            snapshot.running = true;
            snapshot.game_cpu = Some(cpu_share(p.cpu_usage(), sys.cpus().len()));
            snapshot.game_ram_bytes = Some(p.memory());
        }
        None => {
            if !t.warned_missing {
                t.warned_missing = true;
                crate::push_log("WARN", &format!("Perfs: processus {} introuvable", t.exe_name));
            }
        }
    }
    snapshot
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_share_is_a_share_of_the_whole_pc() {
        assert_eq!(cpu_share(400.0, 8), 50.0);
        assert_eq!(cpu_share(900.0, 8), 100.0);
        assert_eq!(cpu_share(-5.0, 4), 0.0);
        assert_eq!(cpu_share(50.0, 0), 0.0);
    }

    #[test]
    fn the_launched_process_is_measured_whatever_its_name_until_it_exits() {
        // RetroAchievements: Mesen's game runs in retroarch.exe; a Linux
        // AppImage exec's into its inner binary under the same PID.
        let c: Vec<(u32, String)> = vec![(20, "retroarch.exe".into()), (30, "Mesen.exe".into())];
        assert_eq!(pick_process(&c, 20, true, "Mesen.exe"), Some(20));
        let appimage: Vec<(u32, String)> = vec![(7, "dolphin-emu".into()), (8, "Dolphin.AppImag".into())];
        assert_eq!(pick_process(&appimage, 7, true, "Dolphin.AppImage"), Some(7));
        // Gone from the list: look for a successor even while "alive".
        assert_eq!(pick_process(&c, 99, true, "Mesen.exe"), Some(30));
    }

    #[test]
    fn after_it_exits_a_successor_with_the_same_name_is_measured() {
        let c: Vec<(u32, String)> = vec![(10, "rpcs3.exe".into()), (20, "RPCS3.exe".into()), (30, "other.exe".into())];
        assert_eq!(pick_process(&c, 20, false, "rpcs3.exe"), Some(20));
        assert_eq!(pick_process(&c, 99, false, "rpcs3.exe"), Some(10));
        // The PID was reused by another program: not the game any more.
        assert_eq!(pick_process(&c, 30, false, "rpcs3.exe"), Some(10));
        assert_eq!(pick_process(&c, 1, false, "dolphin.exe"), None);
        // Linux `comm` is cut at 15 characters and has no extension.
        assert_eq!(pick_process(&[(5, "duckstation-qt-".into())], 1, false, "duckstation-qt-x64-ReleaseLTCG"), Some(5));
        assert_eq!(pick_process(&[(6, "ppsspp".into())], 1, false, "PPSSPPWindows64.exe"), None);
    }

    // One test: tracking is global state, several tests would race.
    #[test]
    fn snapshots_follow_the_tracked_process() {
        let me = std::process::id();
        untrack(me);
        let idle = get_game_perf();
        assert!(!idle.running);
        assert_eq!(idle.game_cpu, None);
        assert_eq!(idle.game_ram_bytes, None);
        assert_eq!(idle.session_secs, 0);
        assert!(idle.ram_total_bytes > 0);

        // Tracked under another name (the RetroArch redirect): still measured.
        track(me, "Mesen.exe");
        let busy = get_game_perf();
        assert!(busy.running);
        assert!(busy.game_ram_bytes.unwrap_or(0) > 0);
        assert!(busy.game_cpu.is_some());

        // Another game's end doesn't stop this one's tracking.
        untrack(me + 1);
        assert!(get_game_perf().running);

        // Once the launched process is reaped, only its name counts.
        launched_exited(me);
        assert!(!get_game_perf().running);

        untrack(me);
        assert!(!get_game_perf().running);
    }
}
