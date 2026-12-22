use serde::{Deserialize, Serialize};
use regex::Regex;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use tauri::Emitter;
use reqwest;
use urlencoding;
use base64::Engine;
use std::io::Write;
use image::ImageReader;
use std::io::Cursor;

/// Returns the base data directory for EmuWorld.
/// In portable mode (portable.txt next to exe), uses the exe's directory.
/// Otherwise uses %LOCALAPPDATA%/EmuWorld.
pub fn emuworld_base_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("portable.txt").exists() {
                let base = dir.join("EmuWorld_Data");
                let _ = fs::create_dir_all(&base);
                return base;
            }
        }
    }
    let base = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("EmuWorld");
    let _ = fs::create_dir_all(&base);
    base
}

#[derive(Default)]
struct CurrentPlayingState {
    game_name: Option<String>,
    console: Option<String>,
}

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

static APP_LOGS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
static BANDWIDTH_LIMIT_KBPS: AtomicU64 = AtomicU64::new(0);
static COVER_URLS: OnceLock<Mutex<std::collections::HashMap<String, String>>> = OnceLock::new();
static CANCELLED_DOWNLOADS: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();

fn cancelled_downloads() -> &'static Mutex<std::collections::HashSet<String>> {
    CANCELLED_DOWNLOADS.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

static ACTIVE_DOWNLOADS: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();

/// IDs of downloads currently in flight. Two tasks writing the same file at
/// once corrupt it, so a second request for the same ID is refused.
fn active_downloads() -> &'static Mutex<std::collections::HashSet<String>> {
    ACTIVE_DOWNLOADS.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

/// Registers `id` as in flight for as long as the guard lives. On drop it
/// also clears any cancel flag for `id`: a cancel that arrives after the last
/// chunk (or before the first) would otherwise linger and instantly cancel
/// the *next* download of the same game.
struct ActiveDownloadGuard {
    id: String,
}

impl ActiveDownloadGuard {
    fn acquire(id: &str) -> Option<Self> {
        let mut active = active_downloads().lock().ok()?;
        if !active.insert(id.to_string()) {
            return None;
        }
        // Drop any stale cancel request left over from a previous attempt.
        cancelled_downloads().lock().map(|mut s| s.remove(id)).ok();
        Some(Self { id: id.to_string() })
    }
}

impl Drop for ActiveDownloadGuard {
    fn drop(&mut self) {
        active_downloads().lock().map(|mut s| s.remove(&self.id)).ok();
        cancelled_downloads().lock().map(|mut s| s.remove(&self.id)).ok();
    }
}

/// A download written to `<dest>.part` and only renamed to `dest` once
/// complete. If the transfer fails or is cancelled, the guard deletes the
/// partial file on drop, so a truncated ROM never lands in the ROMs folder
/// where the library scanner would list it as a playable game.
struct PartialDownload {
    part: PathBuf,
    finished: bool,
}

impl PartialDownload {
    fn new(dest: &std::path::Path) -> Self {
        let mut part = dest.as_os_str().to_owned();
        part.push(".part");
        Self { part: PathBuf::from(part), finished: false }
    }

    fn path(&self) -> &std::path::Path {
        &self.part
    }

    /// Moves the finished file into place. The write handle must be closed first.
    fn commit(mut self, dest: &std::path::Path) -> Result<(), String> {
        if dest.exists() {
            fs::remove_file(dest).map_err(|e| format!("Cannot replace {}: {}", dest.display(), e))?;
        }
        fs::rename(&self.part, dest).map_err(|e| format!("Cannot finalize {}: {}", dest.display(), e))?;
        self.finished = true;
        Ok(())
    }
}

impl Drop for PartialDownload {
    fn drop(&mut self) {
        if !self.finished {
            let _ = fs::remove_file(&self.part);
        }
    }
}

/// Extracts a safe file name from a `Content-Disposition` header.
/// Prefers RFC 5987 `filename*=UTF-8''…` (percent-decoded) over `filename=`.
/// The result is reduced to a single path component without Windows-illegal
/// characters, so a hostile or malformed header can neither escape the
/// destination folder nor make file creation fail.
fn filename_from_content_disposition(header: &str) -> Option<String> {
    let extended = Regex::new(r#"(?i)filename\*\s*=\s*[^']*'[^']*'([^;\s]+)"#).ok()
        .and_then(|re| re.captures(header).map(|c| c[1].to_string()))
        .and_then(|enc| urlencoding::decode(&enc).ok().map(|s| s.into_owned()));
    let plain = || {
        Regex::new(r#"(?i)(?:^|;)\s*filename\s*=\s*(?:"([^"]*)"|([^;]+))"#).ok()
            .and_then(|re| re.captures(header).map(|c| {
                c.get(1).or_else(|| c.get(2)).map(|m| m.as_str().trim().to_string()).unwrap_or_default()
            }))
    };
    extended.or_else(plain).and_then(|raw| safe_file_name(&raw))
}

/// Reduces an untrusted name to one valid Windows file name (no directories).
fn safe_file_name(raw: &str) -> Option<String> {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let cleaned: String = sanitize_filename(last).chars().filter(|c| !c.is_control()).collect();
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() || cleaned.chars().all(|c| c == '.') {
        None
    } else {
        Some(cleaned)
    }
}

fn cover_urls() -> &'static Mutex<std::collections::HashMap<String, String>> {
    COVER_URLS.get_or_init(|| {
        let path = emuworld_base_dir().join("cover_urls.json");
        let map = if let Ok(data) = fs::read_to_string(&path) {
            serde_json::from_str::<std::collections::HashMap<String, String>>(&data).unwrap_or_default()
        } else {
            std::collections::HashMap::new()
        };
        Mutex::new(map)
    })
}

fn store_cover_url(key: &str, url: &str) {
    if let Ok(mut map) = cover_urls().lock() {
        if map.get(key).map(|v| v.as_str()) != Some(url) {
            map.insert(key.to_string(), url.to_string());
            let path = emuworld_base_dir().join("cover_urls.json");
            let _ = fs::write(&path, serde_json::to_string(&*map).unwrap_or_default());
        }
    }
}

fn app_logs() -> &'static Mutex<Vec<String>> {
    APP_LOGS.get_or_init(|| Mutex::new(Vec::new()))
}

fn log_file_path() -> PathBuf {
    let logs_dir = emuworld_base_dir().join("logs");
    fs::create_dir_all(&logs_dir).ok();
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    logs_dir.join(format!("emuworld_{}.log", date))
}

/// Writes a line to the logs (daily file + the Settings log view). Secrets
/// are hidden whatever the caller wrote, and a line repeated back to back is
/// written once, then counted (logging.rs).
pub fn push_log(level: &str, msg: &str) {
    static DEDUPER: OnceLock<Mutex<logging::Deduper>> = OnceLock::new();
    let msg = logging::redact(msg);
    let lines = DEDUPER
        .get_or_init(|| Mutex::new(logging::Deduper::default()))
        .lock()
        .map(|mut d| d.feed(level, &msg))
        .unwrap_or_else(|_| vec![(level.to_string(), msg.clone())]);
    for (level, msg) in lines {
        write_log_line(&level, &msg);
    }
}

fn write_log_line(level: &str, msg: &str) {
    let now = chrono::Local::now();
    let timestamp = now.format("%H:%M:%S").to_string();
    let entry = format!("[{}] {} — {}", level, timestamp, msg);
    println!("[LOG] {}", entry);

    // In-memory logs for UI
    if let Ok(mut logs) = app_logs().lock() {
        logs.push(entry.clone());
        if logs.len() > 500 { logs.drain(0..100); }
    }

    // Unit tests exercise real commands (scan, downloads…): keep their log
    // lines out of the user's daily log file in %LOCALAPPDATA%.
    if cfg!(test) {
        return;
    }

    // Write to file
    let log_path = log_file_path();
    let file_entry = format!("[{}] [{}] {}\n", now.format("%Y-%m-%d %H:%M:%S"), level, msg);
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
        let _ = file.write_all(file_entry.as_bytes());
    }

    // Auto-cleanup: delete log files older than 14 days. Done once per app run —
    // push_log is called hundreds of times during a scan (one line per cover
    // fetch), and listing the logs folder on every call was pure disk churn.
    static LOG_CLEANUP_DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if LOG_CLEANUP_DONE.swap(true, AtomicOrdering::Relaxed) {
        return;
    }
    if let Ok(entries) = fs::read_dir(emuworld_base_dir().join("logs")) {
        let cutoff = now - chrono::Duration::days(14);
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if let Ok(modified) = meta.modified() {
                    let modified_dt: chrono::DateTime<chrono::Local> = modified.into();
                    if modified_dt < cutoff {
                        fs::remove_file(entry.path()).ok();
                    }
                }
            }
        }
    }
}

// Low-level keyboard hook for overlay shortcut (works in fullscreen)
static OVERLAY_APP_HANDLE: OnceLock<Mutex<Option<tauri::AppHandle>>> = OnceLock::new();

fn overlay_app_handle() -> &'static Mutex<Option<tauri::AppHandle>> {
    OVERLAY_APP_HANDLE.get_or_init(|| Mutex::new(None))
}

#[cfg(target_os = "windows")]
fn start_keyboard_hook(app_handle: tauri::AppHandle) {
    use winapi::um::winuser::*;
    use winapi::um::libloaderapi::GetModuleHandleW;
    use winapi::shared::windef::HHOOK;
    use std::sync::atomic::{AtomicBool, Ordering};

    static SHIFT_DOWN: AtomicBool = AtomicBool::new(false);
    // Speedrun numpad keys currently held (bit = vk - 0x60): a held key
    // repeats WM_KEYDOWN, but must split only once.
    static SPEEDRUN_KEYS_DOWN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    match overlay_app_handle().lock() {
        Ok(mut guard) => *guard = Some(app_handle),
        Err(poisoned) => *poisoned.into_inner() = Some(app_handle),
    };

    unsafe extern "system" fn hook_proc(
        code: i32,
        w_param: usize,
        l_param: isize,
    ) -> isize {
        if code >= 0 {
            let kb = &*(l_param as *const KBDLLHOOKSTRUCT);
            let vk = kb.vkCode as i32;

            match w_param as u32 {
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    if vk == VK_SHIFT || vk == VK_LSHIFT || vk == VK_RSHIFT {
                        SHIFT_DOWN.store(true, Ordering::Relaxed);
                    }
                    // Speedrun timer hotkeys: only while its window is open, and
                    // never swallowed (the game still receives the key).
                    if let Some(action) = speedrun::hotkey_action(vk) {
                        let bit = 1u32 << (vk - 0x60);
                        if SPEEDRUN_KEYS_DOWN.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
                            if let Ok(guard) = overlay_app_handle().lock() {
                                if let Some(ref handle) = *guard {
                                    use tauri::{Emitter, Manager};
                                    if handle.get_webview_window(speedrun::WINDOW_LABEL).is_some() {
                                        let _ = handle.emit_to(speedrun::WINDOW_LABEL, "speedrun-hotkey", action);
                                    }
                                }
                            }
                        }
                    }
                    if vk == VK_TAB && SHIFT_DOWN.load(Ordering::Relaxed) {
                        push_log("INFO", "Overlay: Shift+Tab détecté (hook)");
                        if let Ok(guard) = overlay_app_handle().lock() {
                            if let Some(ref handle) = *guard {
                                toggle_overlay(handle);
                            }
                        }
                    }
                },
                WM_KEYUP | WM_SYSKEYUP => {
                    if vk == VK_SHIFT || vk == VK_LSHIFT || vk == VK_RSHIFT {
                        SHIFT_DOWN.store(false, Ordering::Relaxed);
                    }
                    if speedrun::hotkey_action(vk).is_some() {
                        SPEEDRUN_KEYS_DOWN.fetch_and(!(1u32 << (vk - 0x60)), Ordering::Relaxed);
                    }
                },
                _ => {}
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, w_param, l_param)
    }

    unsafe {
        let hook: HHOOK = SetWindowsHookExW(
            WH_KEYBOARD_LL,
            Some(hook_proc),
            GetModuleHandleW(std::ptr::null()),
            0,
        );
        if hook.is_null() {
            println!("[Overlay] FAILED to install keyboard hook");
            return;
        }
        println!("[Overlay] Low-level keyboard hook installed successfully");
        // Message loop required for the hook to work
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Opens the in-game overlay, or closes it when it is open (Shift+Tab, the
/// gamepad combo).
pub(crate) fn toggle_overlay(handle: &tauri::AppHandle) {
    use tauri::Manager;
    if let Some(overlay_win) = handle.get_webview_window("overlay") {
        let _ = overlay_win.close();
        push_log("INFO", "Overlay fermé");
        return;
    }
    let handle_clone = handle.clone();
    std::thread::spawn(move || {
        use tauri::WebviewWindowBuilder;
        let url = tauri::WebviewUrl::App("index.html?overlay=1".into());
        let builder = WebviewWindowBuilder::new(&handle_clone, "overlay", url)
            .title("EmuWorld Overlay")
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .fullscreen(true)
            .skip_taskbar(true)
            .focused(true);
        match builder.build() {
            Ok(_) => push_log("INFO", "Overlay ouvert"),
            Err(e) => push_log("ERROR", &format!("Overlay impossible à ouvrir: {}", e)),
        }
    });
}

/// Linux: no keyboard hook. Shift+Tab is a global shortcut (X11 grabs it:
/// the game no longer receives it); Wayland gives no global shortcuts to
/// apps, the gamepad combo opens the overlay there.
#[cfg(not(target_os = "windows"))]
fn start_keyboard_hook(app_handle: tauri::AppHandle) {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
    if is_wayland_session(std::env::var("XDG_SESSION_TYPE").ok().as_deref(), std::env::var("WAYLAND_DISPLAY").ok().as_deref()) {
        push_log("WARN", "Session Wayland : pas de raccourcis clavier globaux (Shift+Tab, Ctrl+F12, pavé numérique du chrono) ; l'overlay s'ouvre avec Select + R3 à la manette");
    }
    let handle = app_handle.clone();
    let result = app_handle.global_shortcut().on_shortcut("shift+Tab", move |_app, _shortcut, event| {
        if event.state == ShortcutState::Pressed {
            push_log("INFO", "Overlay: Shift+Tab détecté (raccourci global)");
            toggle_overlay(&handle);
        }
    });
    if let Err(e) = result {
        push_log("WARN", &format!("Overlay: Shift+Tab indisponible ({}) ; Select + R3 à la manette reste possible", e));
    }
}

/// A Wayland session (no global keyboard shortcuts for apps).
#[cfg_attr(windows, allow(dead_code))]
fn is_wayland_session(session_type: Option<&str>, wayland_display: Option<&str>) -> bool {
    session_type.map(|t| t.eq_ignore_ascii_case("wayland")).unwrap_or(false) || wayland_display.map(|d| !d.is_empty()).unwrap_or(false)
}

mod emulators;
mod playtime;
mod discord_rpc;
mod achievements;
mod gamepad;
mod retroachievements;
mod cloud_backup;
mod dpapi;
mod atomic_file;
mod iidb;
mod iidb_api;
mod cover_dedup;
mod savestates;
mod netplay;
mod speedrun;
mod libretro_index;
mod launchbox;
mod ps_games;
mod steamgriddb;
mod sessions;
mod logging;
mod perf;
mod fps_counter;
mod mods;

/// The cover-search trace is a debugging aid, not an archive: past this size it
/// starts over (it had reached 12 MB on a real library).
const BOXART_LOG_MAX_BYTES: u64 = 2 * 1024 * 1024;

/// Empties `path` when it is larger than `max_bytes`. Returns true if it did.
fn reset_log_if_large(path: &std::path::Path, max_bytes: u64) -> bool {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() > max_bytes => std::fs::write(path, b"").is_ok(),
        _ => false,
    }
}

/// A cover already saved under the game's exact file name, read without
/// listing the console's whole cover folder (hundreds of files, and this runs
/// once per game card). Files under `min_size` are leftovers of failed downloads.
fn exact_cached_cover(console_covers_dir: &std::path::Path, safe_name: &str, min_size: usize) -> Option<(Vec<u8>, &'static str)> {
    for (ext, mime) in [("webp", "image/webp"), ("png", "image/png")] {
        let path = console_covers_dir.join(format!("{}.{}", safe_name, ext));
        if let Ok(data) = std::fs::read(&path) {
            if data.len() >= min_size {
                return Some((data, mime));
            }
        }
    }
    None
}

fn write_to_boxart_log(message: &str) {
    let mut path = emuworld_base_dir();
    path.push("boxart_fetch.log");
    reset_log_if_large(&path, BOXART_LOG_MAX_BYTES);

    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path) {
        let timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        // Compose line in memory to minimize interleaving
        let line = format!("[{}] {}\n", timestamp, message);
        let _ = file.write_all(line.as_bytes());
    }
}

/// At most `max` bytes of `s`, cut before a character rather than inside one
/// (`&s[..max]` panics when byte `max` falls inside an accented letter).
pub fn head_bytes(s: &str, max: usize) -> &str {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// App configuration stored as JSON
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AppConfig {
    pub roms_directory: String,
    pub emulators_directory: String,
    pub covers_directory: String,
    #[serde(default)]
    pub bandwidth_limit_kbps: u64,
    /// RetroArch rewind: `None` leaves retroarch.cfg as the user set it,
    /// `Some(b)` writes `rewind_enable = "b"` before each RetroArch launch.
    #[serde(default)]
    pub retroarch_rewind: Option<bool>,
    /// In-game FPS counter of the emulators: `None` touches nothing, `Some(b)`
    /// switches the emulator's own counter on or off before each launch.
    #[serde(default)]
    pub fps_counter: Option<bool>,
}

impl Default for AppConfig {
    fn default() -> Self {
        let base = emuworld_base_dir();
        Self {
            roms_directory: base.join("ROMs").to_string_lossy().to_string(),
            emulators_directory: base.join("Emulators").to_string_lossy().to_string(),
            covers_directory: base.join("Covers").to_string_lossy().to_string(),
            bandwidth_limit_kbps: 0,
            retroarch_rewind: None,
            fps_counter: None,
        }
    }
}

fn config_path() -> PathBuf {
    emuworld_base_dir().join("config.json")
}

#[tauri::command]
fn is_portable_mode() -> bool {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("portable.txt").exists();
        }
    }
    false
}

/// Reads config.json without ever losing it: a field that does not parse
/// falls back to its default and the others are kept; a file that is not
/// JSON at all is copied to `config.json.corrupt` (and logged) before the
/// defaults are used, so the next save cannot erase the only copy.
fn load_config_file(path: &std::path::Path) -> AppConfig {
    let data = match fs::read(path) {
        Ok(d) => d,
        Err(e) => {
            push_log("ERROR", &format!("config.json illisible ({}): valeurs par défaut utilisées", e));
            return AppConfig::default();
        }
    };
    let text = String::from_utf8_lossy(&data);
    let parsed: serde_json::Value = match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(serde_json::Value::Object(map)) => serde_json::Value::Object(map),
        Ok(_) | Err(_) => {
            let backup = path.with_extension("json.corrupt");
            if fs::read(&backup).ok().as_deref() != Some(&data[..]) {
                match fs::write(&backup, &data) {
                    Ok(()) => push_log("ERROR", &format!("config.json abîmé: copie gardée dans {}, valeurs par défaut utilisées", backup.display())),
                    Err(e) => push_log("ERROR", &format!("config.json abîmé et copie impossible ({}): valeurs par défaut utilisées", e)),
                }
            }
            return AppConfig::default();
        }
    };
    if let Ok(config) = serde_json::from_value::<AppConfig>(parsed.clone()) {
        return config;
    }
    // Some field has an unexpected value: keep every field that still parses.
    let mut merged = serde_json::to_value(AppConfig::default()).unwrap_or_default();
    let mut dropped = Vec::new();
    if let (Some(target), Some(source)) = (merged.as_object_mut(), parsed.as_object()) {
        for (key, value) in source {
            let previous = target.insert(key.clone(), value.clone());
            if serde_json::from_value::<AppConfig>(serde_json::Value::Object(target.clone())).is_err() {
                match previous {
                    Some(v) => { target.insert(key.clone(), v); }
                    None => { target.remove(key); }
                }
                dropped.push(key.clone());
            }
        }
    }
    push_log("WARN", &format!("config.json: valeur inattendue pour {:?}, valeur par défaut gardée pour ces réglages", dropped));
    serde_json::from_value(merged).unwrap_or_default()
}

#[tauri::command]
fn get_config() -> AppConfig {
    let path = config_path();
    let config = if path.exists() {
        load_config_file(&path)
    } else {
        static TOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !TOLD.swap(true, AtomicOrdering::Relaxed) {
            push_log("INFO", "Aucune config existante, utilisation des valeurs par défaut");
        }
        AppConfig::default()
    };

    fs::create_dir_all(&config.roms_directory).ok();
    fs::create_dir_all(&config.emulators_directory).ok();
    fs::create_dir_all(&config.covers_directory).ok();
    BANDWIDTH_LIMIT_KBPS.store(config.bandwidth_limit_kbps, AtomicOrdering::Relaxed);

    config
}

#[tauri::command]
fn save_config(config: AppConfig) -> Result<(), String> {
    // Block UNC paths and traversal attempts
    for dir in [&config.roms_directory, &config.emulators_directory, &config.covers_directory] {
        if dir.starts_with("\\\\") || dir.starts_with("//") || dir.contains("..") {
            return Err("Invalid directory path (UNC and .. are not allowed)".to_string());
        }
    }
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    BANDWIDTH_LIMIT_KBPS.store(config.bandwidth_limit_kbps, AtomicOrdering::Relaxed);
    let data = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    // Atomic: a crash or power cut mid-write must not leave half a config.
    atomic_file::write(&path, data.as_bytes()).map_err(|e| {
        push_log("ERROR", &format!("Config non sauvegardée: {}", e));
        e.to_string()
    })?;
    push_log("INFO", &format!("Config sauvegardée (ROMs: {}, Émulateurs: {}, BW limit: {} KB/s, rewind RetroArch: {:?}, compteur FPS: {:?})", config.roms_directory, config.emulators_directory, config.bandwidth_limit_kbps, config.retroarch_rewind, config.fps_counter));
    Ok(())
}

#[tauri::command]
fn get_emulator_catalog() -> Vec<emulators::EmulatorInfo> {
    emulators::get_catalog()
}

#[tauri::command]
fn get_installed_emulators() -> Vec<String> {
    let config = get_config();
    let emu_dir = PathBuf::from(&config.emulators_directory);
    if !emu_dir.exists() {
        return vec![];
    }
    let mut installed = vec![];
    if let Ok(entries) = fs::read_dir(&emu_dir) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                let has_files = fs::read_dir(entry.path())
                    .map(|mut rd| rd.next().is_some())
                    .unwrap_or(false);
                if has_files {
                    if let Some(name) = entry.file_name().to_str() {
                        installed.push(name.to_lowercase());
                    }
                }
            }
        }
    }
    // Check retroarch-* emulators by core presence in shared retroarch/
    let ra_dir = emu_dir.join("retroarch");
    if ra_dir.exists() {
        if let Some(ra_exe) = find_executable(&ra_dir, emulators::RETROARCH_EXE) {
            let cores_dir = emulators::retroarch_data_dir(&ra_exe).join("cores");
            let catalog = emulators::get_catalog();
            for emu in &catalog {
                if emu.id.starts_with("retroarch-") && !installed.contains(&emu.id) {
                    if let Some(core) = &emu.core_name {
                        if cores_dir.join(core).exists() {
                            installed.push(emu.id.clone());
                        }
                    }
                }
            }
        }
    }
    installed
}

#[tauri::command]
async fn install_emulator(emulator_id: String, app_handle: tauri::AppHandle) -> Result<String, String> {
    install_emulator_from(emulator_id, app_handle, None).await
}

/// Installs an emulator from the catalog's archive, or from `archive`
/// (url, "zip" | "7z"): the newer release an update found.
async fn install_emulator_from(emulator_id: String, app_handle: tauri::AppHandle, archive: Option<(String, &'static str)>) -> Result<String, String> {
    let catalog = emulators::get_catalog();
    let mut emu = catalog
        .iter()
        .find(|e| e.id == emulator_id)
        .ok_or_else(|| format!("Emulator '{}' not found in catalog", emulator_id))?
        .clone();
    if let Some((url, archive_type)) = archive {
        push_log("INFO", &format!("Installation de {} depuis la release: {}", emu.id, url));
        emu.download_url = url;
        emu.archive_type = archive_type.to_string();
    }
    push_log("INFO", &format!("Installation de {} ({})...", emu.name, emu.id));

    let config = get_config();
    let is_shared_retroarch = emu.id.starts_with("retroarch-");
    let install_dir = if is_shared_retroarch {
        PathBuf::from(&config.emulators_directory).join("retroarch")
    } else {
        PathBuf::from(&config.emulators_directory).join(&emu.id)
    };

    let _ = app_handle.emit("install-progress", serde_json::json!({
        "emulator_id": emulator_id,
        "status": "downloading",
        "progress": 5
    }));

    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(10))
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .map_err(|e| format!("Failed to create HTTP client: {}", e))?;

    // For shared RetroArch: only download base if not already installed
    let ra_already_installed = is_shared_retroarch && find_executable(&install_dir, emulators::RETROARCH_EXE).is_some();

    // If installing a retroarch-* core but RetroArch base is not installed, install RetroArch first
    if is_shared_retroarch && !ra_already_installed {
        push_log("INFO", "RetroArch non installé — installation automatique de la base RetroArch...");
        let _ = app_handle.emit("install-progress", serde_json::json!({
            "emulator_id": emulator_id,
            "status": "downloading",
            "progress": 10,
            "message": "Installing RetroArch base..."
        }));

        fs::create_dir_all(&install_dir).map_err(|e| format!("Failed to create directory: {}", e))?;

        // Download RetroArch base using streaming to avoid timeout on large files
        let ra_url = emulators::retroarch_url();
        push_log("INFO", &format!("Téléchargement RetroArch depuis: {}", ra_url));

        let response = client
            .get(ra_url)
            .header("User-Agent", "EmuWorld/2.0 (Windows; Desktop)")
            .send()
            .await
            .map_err(|e| format!("RetroArch download failed: {}", e))?;

        if !response.status().is_success() {
            push_log("ERROR", &format!("RetroArch download HTTP {}", response.status()));
            return Err(format!("RetroArch download failed with HTTP status: {}", response.status()));
        }

        let total_size = response.content_length().unwrap_or(0);
        push_log("INFO", &format!("RetroArch taille: {} Mo", total_size / 1_048_576));

        // Stream to disk to avoid memory issues with large 7z files
        let archive_path = install_dir.join("archive.7z");
        {
            let mut file = fs::File::create(&archive_path)
                .map_err(|e| format!("Failed to create archive file: {}", e))?;
            let mut downloaded: u64 = 0;
            let mut last_emit = std::time::Instant::now();
            let mut stream = response;
            while let Some(chunk) = stream.chunk().await.map_err(|e| format!("Download stream error: {}", e))? {
                file.write_all(&chunk).map_err(|e| format!("Write error: {}", e))?;
                downloaded += chunk.len() as u64;
                if last_emit.elapsed().as_millis() >= 500 {
                    let progress = if total_size > 0 {
                        (downloaded as f64 / total_size as f64 * 50.0) as u32 + 10
                    } else { 30 };
                    let _ = app_handle.emit("install-progress", serde_json::json!({
                        "emulator_id": emulator_id,
                        "status": "downloading",
                        "progress": progress
                    }));
                    last_emit = std::time::Instant::now();
                }
            }
        }

        push_log("INFO", "RetroArch téléchargé, extraction en cours...");
        let _ = app_handle.emit("install-progress", serde_json::json!({
            "emulator_id": emulator_id,
            "status": "extracting",
            "progress": 60
        }));

        extract_7z(&archive_path, &install_dir).map_err(|e| {
            push_log("ERROR", &format!("Extraction RetroArch échouée: {}", e));
            format!("RetroArch 7z extraction failed: {}", e)
        })?;

        fs::remove_file(&archive_path).ok();

        if find_executable(&install_dir, emulators::RETROARCH_EXE).is_none() {
            push_log("ERROR", &format!("{} introuvable après extraction", emulators::RETROARCH_EXE));
            return Err(format!("RetroArch installation failed: {} not found after extraction.", emulators::RETROARCH_EXE));
        }
        if let Some(ra_exe) = find_executable(&install_dir, emulators::RETROARCH_EXE) {
            make_executable(&ra_exe).map_err(|e| format!("RetroArch: {}", e))?;
            // Linux: the AppImage is portable only while its `.home` folder exists.
            fs::create_dir_all(emulators::retroarch_data_dir(&ra_exe).join("cores")).map_err(|e| format!("RetroArch: {}", e))?;
        }
        push_log("INFO", "RetroArch base installé avec succès");
    }

    if !ra_already_installed && !is_shared_retroarch {
        // Standalone emulator install
        if install_dir.exists() {
            fs::remove_dir_all(&install_dir).ok();
        }
        fs::create_dir_all(&install_dir).map_err(|e| format!("Failed to create directory: {}", e))?;

        let _ = app_handle.emit("install-progress", serde_json::json!({
            "emulator_id": emulator_id,
            "status": "downloading",
            "progress": 10
        }));

        let response = client
            .get(&emu.download_url)
            .header("User-Agent", "EmuWorld/2.0 (Windows; Desktop)")
            .send()
            .await
            .map_err(|e| format!("Download failed: {}", e))?;

        if !response.status().is_success() {
            push_log("ERROR", &format!("Download échoué HTTP {}: {}", response.status(), emu.download_url));
            return Err(format!("Download failed with HTTP status: {}", response.status()));
        }

        let total_size = response.content_length().unwrap_or(0);
        const MAX_DOWNLOAD_SIZE: u64 = 1_500_000_000; // 1.5 GB max for emulators

        if total_size > MAX_DOWNLOAD_SIZE {
            return Err(format!("Download too large ({} MB) — max {} MB", total_size / 1_048_576, MAX_DOWNLOAD_SIZE / 1_048_576));
        }

        // Stream to disk for large files (>50 MB), buffer in memory for small ones
        let archive_ext = match emu.archive_type.as_str() {
            "7z" => "7z",
            "tar.gz" => "tar.gz",
            "appimage" => "AppImage",
            _ => "zip",
        };
        let archive_path = install_dir.join(format!("archive.{}", archive_ext));

        if total_size > 50_000_000 {
            push_log("INFO", &format!("Gros fichier ({} Mo), téléchargement en streaming...", total_size / 1_048_576));
            let mut file = fs::File::create(&archive_path)
                .map_err(|e| format!("Failed to create archive file: {}", e))?;
            let mut downloaded: u64 = 0;
            let mut last_emit = std::time::Instant::now();
            let mut stream = response;
            while let Some(chunk) = stream.chunk().await.map_err(|e| format!("Download stream error: {}", e))? {
                file.write_all(&chunk).map_err(|e| format!("Write error: {}", e))?;
                downloaded += chunk.len() as u64;
                if downloaded > MAX_DOWNLOAD_SIZE {
                    drop(file);
                    let _ = fs::remove_file(&archive_path);
                    return Err("Download exceeded maximum size limit".to_string());
                }
                if last_emit.elapsed().as_millis() >= 500 {
                    let progress = if total_size > 0 {
                        (downloaded as f64 / total_size as f64 * 50.0) as u32 + 10
                    } else { 30 };
                    let _ = app_handle.emit("install-progress", serde_json::json!({
                        "emulator_id": emulator_id,
                        "status": "downloading",
                        "progress": progress
                    }));
                    last_emit = std::time::Instant::now();
                }
            }
        } else {
            let bytes = response.bytes().await.map_err(|e| format!("Failed to read download data: {}", e))?;
            if bytes.is_empty() {
                return Err("Downloaded file is empty".to_string());
            }
            if bytes.len() as u64 > MAX_DOWNLOAD_SIZE {
                return Err("Downloaded file exceeds maximum size limit".to_string());
            }
            fs::write(&archive_path, &bytes).map_err(|e| format!("Failed to save archive: {}", e))?;
        }

        let _ = app_handle.emit("install-progress", serde_json::json!({
            "emulator_id": emulator_id,
            "status": "extracting",
            "progress": 60
        }));

        push_log("INFO", &format!("Extraction de l'archive ({})...", archive_ext));
        if emu.archive_type == "zip" {
            extract_zip(&archive_path, &install_dir).map_err(|e| {
                push_log("ERROR", &format!("Extraction zip échouée: {}", e));
                format!("Zip extraction failed: {}", e)
            })?;
        } else if emu.archive_type == "7z" {
            extract_7z(&archive_path, &install_dir).map_err(|e| {
                push_log("ERROR", &format!("Extraction 7z échouée: {}", e));
                format!("7z extraction failed: {}", e)
            })?;
        } else if emu.archive_type == "tar.gz" {
            extract_tar_gz(&archive_path, &install_dir).map_err(|e| {
                push_log("ERROR", &format!("Extraction tar.gz échouée: {}", e));
                format!("tar.gz extraction failed: {}", e)
            })?;
        } else if emu.archive_type == "appimage" {
            // The program itself: kept under the catalog's name.
            fs::rename(&archive_path, install_dir.join(&emu.executable_name)).map_err(|e| {
                push_log("ERROR", &format!("AppImage impossible à placer: {}", e));
                format!("AppImage install failed: {}", e)
            })?;
        } else {
            return Err(format!("Unsupported archive type: {}", emu.archive_type));
        }

        fs::remove_file(&archive_path).ok();
    } else if ra_already_installed {
        // RetroArch already installed, skip to core download
        push_log("INFO", "RetroArch déjà installé, passage au téléchargement du core...");
        let _ = app_handle.emit("install-progress", serde_json::json!({
            "emulator_id": emulator_id,
            "status": "extracting",
            "progress": 70
        }));
    }

    // Verify executable exists (and can run: archives often lose the bit)
    match find_executable(&install_dir, &emu.executable_name) {
        Some(exe) => make_executable(&exe).map_err(|e| {
            push_log("ERROR", &format!("{} non exécutable: {}", exe.display(), e));
            format!("Installation failed: {}", e)
        })?,
        None => {
            push_log("ERROR", &format!("{} introuvable après l'installation de {}", emu.executable_name, emu.id));
            return Err(format!("Installation failed: Executable '{}' not found in the extracted files.", emu.executable_name));
        }
    }

    // Download setup files (keys, firmware, BIOS, cores)
    if !emu.setup_files.is_empty() {
        push_log("INFO", &format!("Téléchargement de {} fichier(s) de setup...", emu.setup_files.len()));
        let _ = app_handle.emit("install-progress", serde_json::json!({
            "emulator_id": emulator_id,
            "status": "setup",
            "progress": 85
        }));

        // Resolve setup file paths relative to the exe's parent dir (handles nested archive folders)
        // (RetroArch: its data folder, where it looks for cores and BIOS files)
        let exe_base_dir = find_executable(&install_dir, &emu.executable_name)
            .and_then(|p| if is_shared_retroarch || emu.id == "retroarch" { Some(emulators::retroarch_data_dir(&p)) } else { p.parent().map(|d| d.to_path_buf()) })
            .unwrap_or_else(|| install_dir.clone());
        push_log("INFO", &format!("Setup base dir: {}", exe_base_dir.display()));

        for sf in &emu.setup_files {
            if sf.url.starts_with("PLACEHOLDER") { continue; }
            let dest_path = exe_base_dir.join(&sf.dest);
            if let Some(parent) = dest_path.parent() {
                fs::create_dir_all(parent).ok();
            }
            push_log("INFO", &format!("Setup: {} → {} (extract: {})", sf.url, dest_path.display(), sf.extract));
            match client.get(&sf.url)
                .header("User-Agent", "EmuWorld/2.0 (Windows; Desktop)")
                .send().await
            {
                Ok(resp) => {
                    if resp.status().is_success() {
                        match resp.bytes().await {
                            Ok(data) => {
                                push_log("INFO", &format!("Setup: téléchargé {} octets pour {}", data.len(), sf.dest));
                                // Verify SHA256 integrity if expected hash is set
                                if let Some(ref expected) = sf.expected_sha256 {
                                    use sha2::Digest;
                                    let mut hasher = sha2::Sha256::new();
                                    hasher.update(&data);
                                    let actual = format!("{:x}", hasher.finalize());
                                    if actual != expected.to_lowercase() {
                                        push_log("ERROR", &format!("Setup: SHA256 mismatch for {} — expected {} got {}", sf.dest, expected, actual));
                                        continue;
                                    }
                                    push_log("INFO", &format!("Setup: SHA256 verified for {}", sf.dest));
                                }
                                if sf.extract {
                                    let tmp_zip = install_dir.join("_setup_tmp.zip");
                                    if fs::write(&tmp_zip, &data).is_ok() {
                                        fs::create_dir_all(&dest_path).ok();
                                        match extract_zip(&tmp_zip, &dest_path) {
                                            Ok(_) => push_log("INFO", &format!("Setup: extrait dans {}", dest_path.display())),
                                            Err(e) => push_log("ERROR", &format!("Setup: extraction échouée pour {}: {}", sf.dest, e)),
                                        }
                                        fs::remove_file(&tmp_zip).ok();
                                    }
                                } else {
                                    let _ = fs::write(&dest_path, &data);
                                    push_log("INFO", &format!("Setup: fichier écrit: {}", dest_path.display()));
                                }
                            }
                            Err(e) => push_log("ERROR", &format!("Setup: lecture échouée pour {}: {}", sf.dest, e)),
                        }
                    } else {
                        push_log("ERROR", &format!("Setup: HTTP {} pour {}", resp.status(), sf.url));
                    }
                }
                Err(e) => push_log("ERROR", &format!("Setup: téléchargement échoué pour {}: {}", sf.dest, e)),
            }
        }

        // RPCS3: auto-install firmware after download
        if emu.id == "rpcs3" {
            let fw_path = exe_base_dir.join("PS3UPDAT.PUP");
            if !fw_path.exists() {
                push_log("WARN", "Setup: firmware PS3 absent après le téléchargement, RPCS3 le demandera au premier jeu");
            } else if let Some(rpcs3_exe) = find_executable(&install_dir, &emu.executable_name) {
                push_log("INFO", "Setup: installation du firmware PS3 (rpcs3 --installfw)...");
                let r = install_ps3_firmware(&rpcs3_exe, &fw_path);
                log_action("Setup: firmware PS3", &r, |_| "installé".to_string());
                if r.is_ok() {
                    fs::remove_file(&fw_path).ok();
                }
            }
        }
    }

    let _ = app_handle.emit("install-progress", serde_json::json!({
        "emulator_id": emulator_id,
        "status": "done",
        "progress": 100
    }));

    push_log("INFO", &format!("{} installé avec succès", emu.name));
    Ok(format!("{} installed successfully!", emu.name))
}

fn extract_zip(archive_path: &PathBuf, install_dir: &PathBuf) -> Result<(), String> {
    let file = fs::File::open(archive_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let outpath = match entry.enclosed_name() {
            Some(name) => install_dir.join(name),
            None => continue,
        };
        if entry.is_dir() {
            fs::create_dir_all(&outpath).ok();
        } else {
            if let Some(p) = outpath.parent() { fs::create_dir_all(p).ok(); }
            let mut outfile = fs::File::create(&outpath).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut outfile).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            if let Some(mode) = entry.unix_mode() {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&outpath, fs::Permissions::from_mode(mode & 0o777)).ok();
            }
        }
    }
    Ok(())
}

/// tar.gz extraction (Linux builds) that stays inside `dest`, like the 7z one.
/// Files and folders only: links are skipped, a link could point anywhere.
fn extract_tar_gz(archive_path: &std::path::Path, dest: &std::path::Path) -> Result<(), String> {
    let file = fs::File::open(archive_path).map_err(|e| e.to_string())?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
    let mut skipped = 0usize;
    for entry in archive.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        let name = entry.path().map_err(|e| e.to_string())?.to_string_lossy().to_string();
        let kind = entry.header().entry_type();
        let Some(out) = archive_entry_path(dest, &name) else {
            if name.trim_matches(['.', '/']).is_empty() {
                continue; // "./": the archive's root
            }
            skipped += 1;
            push_log("WARN", &format!("Archive tar.gz : entrée refusée (chemin hors du dossier) : {:?}", name));
            continue;
        };
        if kind.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        } else if kind.is_file() {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            entry.unpack(&out).map_err(|e| e.to_string())?;
        } else {
            skipped += 1;
        }
    }
    if skipped > 0 {
        push_log("WARN", &format!("Archive tar.gz {} : {} entrée(s) ignorée(s) (liens ou chemins refusés)", archive_path.display(), skipped));
    }
    Ok(())
}

/// Lets a downloaded program run (zip and 7z extraction may lose the bit).
#[cfg(unix)]
fn make_executable(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(path)?.permissions().mode();
    if mode & 0o111 != 0o111 {
        fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o755))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn make_executable(_path: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}

/// A ROM path as the emulator gets it: Windows wants backslashes and no
/// `\\?\` prefix; Linux paths are passed as they are.
fn launch_path(rom: &str, os: &str) -> String {
    if os == "windows" {
        rom.replace(r"\\?\", "").replace('/', "\\")
    } else {
        rom.to_string()
    }
}

/// MAME's chdman (CD-i games need CHD): shipped next to EmuWorld on
/// Windows, from the mame-tools package on Linux.
fn chdman_path() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("binaries").join("chdman.exe")))
    } else {
        find_in_path("chdman")
    }
}

/// `name` in one of the PATH folders.
fn find_in_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

/// Where an archive entry may be written: under `dest`, never outside.
/// Absolute names, drive letters (`C:`), `..` and empty names are refused
/// (zip's `enclosed_name()` does the same for ZIP files).
pub(crate) fn archive_entry_path(dest: &std::path::Path, name: &str) -> Option<PathBuf> {
    let mut out = dest.to_path_buf();
    let mut parts = 0;
    for part in name.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return None,
            p if p.contains(':') => return None,
            p => {
                out.push(p);
                parts += 1;
            }
        }
    }
    (parts > 0).then_some(out)
}

/// 7z extraction that stays inside `dest`. sevenz-rust's own
/// `decompress_file` joins entry names as they are (RUSTSEC-2026-0245): a
/// crafted archive from a ROM store could write anywhere on the disk.
fn decompress_7z_safely(archive_path: &std::path::Path, dest: &std::path::Path) -> Result<(), String> {
    let mut refused = 0usize;
    sevenz_rust::decompress_file_with_extract_fn(archive_path, dest, |entry, reader, _unchecked| {
        match archive_entry_path(dest, entry.name()) {
            Some(path) => sevenz_rust::default_entry_extract_fn(entry, reader, &path),
            None => {
                refused += 1;
                push_log("WARN", &format!("Archive 7z : entrée refusée (chemin hors du dossier) : {:?}", entry.name()));
                // Read it through: in a solid archive the next entry follows it.
                std::io::copy(reader, &mut std::io::sink()).map_err(sevenz_rust::Error::io)?;
                Ok(true)
            }
        }
    })
    .map_err(|e| e.to_string())?;
    if refused > 0 {
        push_log("WARN", &format!("Archive 7z {} : {} entrée(s) dangereuse(s) ignorée(s)", archive_path.display(), refused));
    }
    Ok(())
}

fn extract_7z(archive_path: &PathBuf, install_dir: &PathBuf) -> Result<(), String> {
    // Look for bundled 7za.exe next to our executable first, then system 7-Zip
    let mut candidates: Vec<PathBuf> = Vec::new();

    // Bundled 7za.exe (shipped with EmuWorld)
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            candidates.push(exe_dir.join("7za.exe"));
            candidates.push(exe_dir.join("binaries").join("7za.exe"));
        }
    }
    // System-installed 7-Zip
    #[cfg(windows)]
    {
        candidates.push(PathBuf::from(r"C:\Program Files\7-Zip\7z.exe"));
        candidates.push(PathBuf::from(r"C:\Program Files (x86)\7-Zip\7z.exe"));
    }
    // Linux: the 7zip / p7zip-full packages
    #[cfg(not(windows))]
    candidates.extend(["7zz", "7z", "7za"].iter().filter_map(|name| find_in_path(name)));

    for sz_path in &candidates {
        if sz_path.exists() {
            push_log("INFO", &format!("Extraction 7z avec {}", sz_path.display()));
            let mut sz_cmd = Command::new(sz_path);
            sz_cmd.args(&["x", "-y", &format!("-o{}", install_dir.display())])
                .arg(archive_path)
                .current_dir(sz_path.parent().unwrap_or(install_dir));
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                sz_cmd.creation_flags(0x08000000);
            }
            let output = sz_cmd.output()
                .map_err(|e| format!("7z exec failed: {}", e))?;
            if output.status.success() {
                return Ok(());
            }
            let stderr = String::from_utf8_lossy(&output.stderr);
            push_log("WARN", &format!("Extraction 7z: {} a échoué ({}), essai suivant", sz_path.display(), stderr.trim()));
        }
    }
    // Fallback to pure-Rust (slower but always works)
    push_log("INFO", "Extraction 7z: pas de 7-Zip installé, extraction intégrée (plus lente pour les gros fichiers)");
    decompress_7z_safely(archive_path, install_dir)
}

/// The installer's archive type ("zip", "7z", "tar.gz", "appimage") of a
/// file, from its name.
fn archive_type_of(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    if lower.ends_with(".zip") {
        Some("zip")
    } else if lower.ends_with(".7z") {
        Some("7z")
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        Some("tar.gz")
    } else if lower.ends_with(".appimage") {
        Some("appimage")
    } else {
        None
    }
}

/// Whether a release file is the x86-64 build of an emulator for `os`.
fn is_x64_asset_for(name: &str, os: &str) -> bool {
    if os == "windows" {
        return is_windows_x64_asset(name);
    }
    let name = name.to_lowercase();
    (name.contains("linux") || name.ends_with(".appimage"))
        && (name.contains("x64") || name.contains("x86_64") || name.contains("amd64") || name.contains("linux64"))
        && !name.contains("dbg")
}

/// The file of a newer release that replaces the catalog's archive.
///
/// The catalog pins one known-good file per emulator (the Windows 64-bit
/// build, not the installer, the debug symbols or the libretro core). The
/// same file of the new release is the catalog's file name with the version
/// swapped ("PPSSPP-v1.20.3-Windows-x64.zip" → "…v1.20.4…"), possibly as the
/// other archive type. Projects that renamed their files fall back to the
/// only plausible Windows 64-bit archive; when several remain, none is
/// chosen: no update is better than the wrong program.
fn release_asset_for(catalog_url: &str, catalog_version: &str, latest_version: &str, assets: &[(String, String)], os: &str) -> Option<(String, &'static str)> {
    let pick = |(name, url): &(String, String)| archive_type_of(name).map(|kind| (url.clone(), kind));
    let catalog_file = catalog_url.rsplit('/').next().unwrap_or("").to_lowercase();
    let expected = if catalog_version.is_empty() {
        catalog_file.clone()
    } else {
        catalog_file.replace(&catalog_version.to_lowercase(), &latest_version.to_lowercase())
    };
    let stem = |name: &str| name.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or_else(|| name.to_string());

    if let Some(asset) = assets.iter().find(|(name, _)| name.to_lowercase() == expected) {
        return pick(asset);
    }
    if let Some(asset) = assets.iter().find(|(name, _)| archive_type_of(name).is_some() && stem(&name.to_lowercase()) == stem(&expected)) {
        return pick(asset);
    }

    const NOT_THE_PROGRAM: [&str; 11] = ["installer", "symbols", "pdb", "dbg", "debug", "libretro", "arm64", "aarch64", "room", "src", "source"];
    let for_os = |lower: &str| if os == "windows" { lower.contains("win") } else { lower.contains("linux") || lower.ends_with(".appimage") };
    let candidates: Vec<&(String, String)> = assets.iter()
        .filter(|(name, _)| {
            let lower = name.to_lowercase();
            archive_type_of(&lower).is_some() && for_os(&lower) && !NOT_THE_PROGRAM.iter().any(|word| lower.contains(word))
        })
        .collect();
    let x64: Vec<&(String, String)> = candidates.iter().copied().filter(|(name, _)| is_x64_asset_for(name, os)).collect();
    match (x64.as_slice(), candidates.as_slice()) {
        ([only], _) => pick(only),
        ([], [only]) => pick(only),
        _ => None,
    }
}

/// (name, download url) of a release's files, from the GitHub / Forgejo JSON.
fn release_assets(release: &serde_json::Value) -> Vec<(String, String)> {
    release["assets"].as_array()
        .map(|assets| assets.iter()
            .filter_map(|a| Some((a["name"].as_str()?.to_string(), a["browser_download_url"].as_str()?.to_string())))
            .collect())
        .unwrap_or_default()
}

/// An update may only download from the place its emulator's releases live:
/// the URL comes back from the UI, so it is checked again here.
fn trusted_update_archive(emulator_id: &str, url: &str) -> Option<(String, &'static str)> {
    let kind = archive_type_of(url.split(['?', '#']).next().unwrap_or(""))?;
    let allowed_prefix = match emulators::update_info(emulator_id)? {
        emulators::UpdateSource::GitHub(repo, _) => format!("https://github.com/{}/releases/download/", repo),
        emulators::UpdateSource::Forgejo(api_url, _) => {
            let host = api_url.strip_prefix("https://")?.split('/').next()?;
            format!("https://{}/", host)
        }
        emulators::UpdateSource::DolphinEmu(_) => "https://dl.dolphin-emu.org/releases/".to_string(),
    };
    if url.starts_with(&allowed_prefix) && !url.contains("..") {
        Some((url.to_string(), kind))
    } else {
        None
    }
}

/// Folder an emulator's previous install waits in while its update is installed.
fn update_backup_dir(emulators_dir: &std::path::Path, emulator_id: &str) -> PathBuf {
    emulators_dir.join(format!("{}.update-backup", emulator_id))
}

/// Directory holding the emulator's executable inside `install_dir` (archives
/// often extract into a versioned sub-folder), or `install_dir` itself.
pub(crate) fn executable_dir(install_dir: &PathBuf, executable_name: &str) -> PathBuf {
    find_executable(install_dir, executable_name)
        .and_then(|exe| exe.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| install_dir.clone())
}

/// A file of the emulator itself rather than of the user: a program, a
/// library, its symbols or a Qt plugin. An update must not bring back the
/// ones the new version removed or renamed (a stale DLL next to the new
/// executable can stop it from starting). RetroArch cores (`cores/`) are
/// the user's choice and stay.
fn is_program_file(relative: &std::path::Path) -> bool {
    let first = relative.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase());
    if first.as_deref() == Some("cores") {
        return false;
    }
    let qt_plugin_dirs = ["platforms", "imageformats", "styles", "iconengines", "tls", "networkinformation", "multimedia", "generic", "platforminputcontexts", "sqldrivers"];
    if relative.components().count() > 1 && first.as_deref().is_some_and(|d| qt_plugin_dirs.contains(&d)) {
        return true;
    }
    let ext = relative.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = relative.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "exe" | "dll" | "so" | "dylib" | "pdb" | "appimage") || name.contains(".so.")
}

/// After an update: brings back from the previous install every file the new
/// one does not have — saves, memory cards, settings, keys, firmware, shader
/// caches… whatever the emulator or the user put next to its executable
/// (shadPS4's `user/`, Ryubing's `portable/`, PPSSPP's `memstick/`…).
/// Files shipped by the new version are never replaced. Returns how many
/// files were brought back.
fn carry_over_user_files(previous: &PathBuf, updated: &PathBuf, executable_name: &str) -> std::io::Result<usize> {
    let old_root = executable_dir(previous, executable_name);
    let new_root = executable_dir(updated, executable_name);
    let mut restored = 0;
    for entry in walkdir::WalkDir::new(&old_root) {
        let entry = entry.map_err(std::io::Error::other)?;
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(relative) = entry.path().strip_prefix(&old_root) else { continue };
        if is_program_file(relative) {
            continue;
        }
        let target = new_root.join(relative);
        if target.exists() {
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        // Same disk: a rename is instant even for gigabytes of saves or shaders.
        if fs::rename(entry.path(), &target).is_err() {
            fs::copy(entry.path(), &target)?;
        }
        restored += 1;
    }
    Ok(restored)
}

/// Updates an emulator without losing what lives in its folder. Updating used
/// to be "uninstall, then install": the whole folder was deleted, and with it
/// the saves of every emulator that keeps them next to its executable.
/// Now the previous install is set aside, the new version is installed, the
/// user's files are brought back, and only then is the old folder removed. If
/// the install fails, the previous install is put back untouched.
#[tauri::command]
async fn update_emulator(emulator_id: String, download_url: String, app_handle: tauri::AppHandle) -> Result<String, String> {
    push_log("INFO", &format!("Mise à jour de l'émulateur: {} ({})", emulator_id, download_url));
    let id = emulator_id.to_lowercase();
    // Installing the catalog's archive again would not be an update.
    let Some(archive) = trusted_update_archive(&id, &download_url) else {
        push_log("ERROR", &format!("Mise à jour de {} refusée: archive inattendue ({})", id, download_url));
        return Err("Mise à jour impossible : fichier de la nouvelle version introuvable".to_string());
    };
    let emu = emulators::get_catalog().into_iter().find(|e| e.id == id)
        .ok_or_else(|| format!("Emulator '{}' not found in catalog", emulator_id))?;
    let emulators_dir = PathBuf::from(&get_config().emulators_directory);
    let install_dir = emulators_dir.join(&id);
    let backup = update_backup_dir(&emulators_dir, &id);

    // RetroArch cores share one folder that an update never deletes; and with
    // nothing installed there is nothing to keep.
    if id.starts_with("retroarch-") || !install_dir.exists() {
        return install_emulator_from(id, app_handle, Some(archive)).await;
    }

    // Left by an update the app did not survive: its files were never brought back.
    if backup.exists() {
        push_log("WARN", &format!("Mise à jour de {}: reprise d'une sauvegarde laissée par une mise à jour interrompue", id));
        match carry_over_user_files(&backup, &install_dir, &emu.executable_name) {
            Ok(_) => { let _ = fs::remove_dir_all(&backup); }
            Err(e) => {
                push_log("ERROR", &format!("Mise à jour de {}: reprise impossible ({}), mise à jour annulée", id, e));
                return Err(format!("Mise à jour annulée : l'ancienne sauvegarde {} n'a pas pu être reprise ({})", backup.display(), e));
            }
        }
    }

    if let Err(e) = fs::rename(&install_dir, &backup) {
        push_log("ERROR", &format!("Mise à jour de {}: dossier verrouillé ({})", id, e));
        return Err("Mise à jour impossible : ferme l'émulateur puis réessaie".to_string());
    }

    match install_emulator_from(id.clone(), app_handle, Some(archive)).await {
        Ok(message) => {
            match carry_over_user_files(&backup, &install_dir, &emu.executable_name) {
                Ok(count) => {
                    push_log("INFO", &format!("Mise à jour de {} terminée: {} fichier(s) conservé(s)", id, count));
                    if let Err(e) = fs::remove_dir_all(&backup) {
                        push_log("WARN", &format!("Mise à jour de {}: ancien dossier non supprimé ({})", id, e));
                    }
                }
                // Nothing is lost: the previous install stays on disk and is
                // picked up again by the next update.
                Err(e) => push_log("ERROR", &format!("Mise à jour de {}: fichiers non repris ({}), ancien dossier gardé dans {}", id, e, backup.display())),
            }
            Ok(message)
        }
        Err(e) => {
            push_log("ERROR", &format!("Mise à jour de {} échouée ({}): retour à la version précédente", id, e));
            let _ = fs::remove_dir_all(&install_dir);
            if let Err(restore) = fs::rename(&backup, &install_dir) {
                push_log("ERROR", &format!("Mise à jour de {}: version précédente restée dans {} ({})", id, backup.display(), restore));
            }
            Err(e)
        }
    }
}

#[tauri::command]
fn uninstall_emulator(emulator_id: String) -> Result<String, String> {
    push_log("INFO", &format!("Désinstallation de l'émulateur: {}", emulator_id));
    let id_lower = emulator_id.to_lowercase();
    let config = get_config();
    let catalog = emulators::get_catalog();

    // For retroarch-* emulators: only remove the core DLL from the shared retroarch folder
    if id_lower.starts_with("retroarch-") && id_lower != "retroarch" {
        let ra_dir = PathBuf::from(&config.emulators_directory).join("retroarch");
        if let Some(emu) = catalog.iter().find(|e| e.id == id_lower) {
            if let Some(core) = &emu.core_name {
                if let Some(ra_exe) = find_executable(&ra_dir, emulators::RETROARCH_EXE) {
                    let cores_dir = emulators::retroarch_data_dir(&ra_exe).join("cores");
                    let core_path = cores_dir.join(core);
                    if core_path.exists() {
                        fs::remove_file(&core_path).ok();
                    }
                }
            }
        }
        // Also remove old standalone folder if it exists
        let old_dir = PathBuf::from(&config.emulators_directory).join(&id_lower);
        if old_dir.exists() {
            fs::remove_dir_all(&old_dir).ok();
        }
        return Ok(format!("Emulator '{}' uninstalled (core removed)", id_lower));
    }

    let install_dir = PathBuf::from(&config.emulators_directory).join(&id_lower);
    if install_dir.exists() {
        fs::remove_dir_all(&install_dir).map_err(|e| {
            if e.to_string().contains("Access is denied") {
                format!("Uninstallation failed: The emulator folder is locked. Please make sure the emulator is closed before uninstalling.")
            } else {
                format!("Failed to uninstall {}: {}", id_lower, e)
            }
        })?;
        Ok(format!("Emulator '{}' uninstalled", id_lower))
    } else {
        Err(format!("Emulator '{}' is not installed (checked {})", id_lower, install_dir.display()))
    }
}

/// Settings EmuWorld writes to retroarch.cfg before every RetroArch launch:
/// borderless fullscreen that keeps running when unfocused (the overlay
/// takes focus), plus rewind when the user chose it in the settings.
fn retroarch_launch_settings(rewind: Option<bool>, fps: Option<bool>) -> Vec<(&'static str, &'static str)> {
    let mut settings = vec![
        ("video_fullscreen", "true"),
        ("video_windowed_fullscreen", "true"),
        ("pause_nonactive", "false"),
        ("menu_pause_libretro", "false"),
        // Save states get a screenshot, shown by the save states manager.
        ("savestate_thumbnail_enable", "true"),
    ];
    if let Some(enabled) = rewind {
        settings.push(("rewind_enable", if enabled { "true" } else { "false" }));
    }
    if let Some(shown) = fps {
        settings.push(("fps_show", if shown { "true" } else { "false" }));
    }
    settings
}

/// Sets `key = "value"` lines in a retroarch.cfg. A key is matched exactly
/// (`video_fullscreen` never touches `video_fullscreen_x`); missing keys are
/// appended and every other line is kept as is.
/// xemu.toml with the BIOS, disk and game paths of `files` in `[sys.files]`.
/// Every other setting the user made in xemu is kept; a first config also
/// skips the welcome screen. Paths are written as escaped TOML strings: a
/// game named "Tony Hawk's…" used to break the file (it was '…' literal).
fn xemu_toml(existing: &str, files: &[(&str, String)]) -> Result<String, String> {
    use toml_edit::{value, DocumentMut, Item, Table};
    let mut doc: DocumentMut = existing.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    let fresh = doc.as_table().is_empty();
    fn table<'a>(parent: &'a mut Table, key: &str) -> Result<&'a mut Table, String> {
        if !parent.contains_key(key) {
            let mut t = Table::new();
            t.set_implicit(true);
            parent.insert(key, Item::Table(t));
        }
        parent.get_mut(key).and_then(Item::as_table_mut).ok_or_else(|| format!("[{}] n'est pas une table", key))
    }
    if fresh {
        // What EmuWorld always wrote before: no welcome screen, stretched picture, 128 MB.
        let general = table(doc.as_table_mut(), "general")?;
        general.insert("show_welcome", value(false));
        let ui = table(general, "ui")?;
        ui.insert("fit", value("stretch"));
        ui.insert("animation", value("fadeout"));
        table(doc.as_table_mut(), "sys")?.insert("mem_limit", value("128"));
    }
    let sys_files = table(table(doc.as_table_mut(), "sys")?, "files")?;
    for (key, path) in files {
        sys_files.insert(key, value(path.as_str()));
    }
    Ok(doc.to_string())
}

fn set_retroarch_cfg_values(cfg: &str, values: &[(&str, &str)]) -> String {
    let mut lines: Vec<String> = cfg.lines().map(str::to_string).collect();
    for (key, value) in values {
        let line = format!("{} = \"{}\"", key, value);
        let existing = lines
            .iter_mut()
            .find(|l| l.split_once('=').map(|(k, _)| k.trim() == *key).unwrap_or(false));
        match existing {
            Some(l) => *l = line,
            None => lines.push(line),
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

#[tauri::command]
async fn launch_emulator(
    app_handle: tauri::AppHandle,
    emulator_id: String,
    rom_path: Option<String>,
    rom_name: Option<String>,
    rom_console: Option<String>,
    entry_slot: Option<u32>,
) -> Result<String, String> {
    push_log("INFO", &format!("Lancement émulateur: {} (ROM: {:?}, jeu: {:?}, console: {:?}, slot: {:?})", emulator_id, rom_path, rom_name, rom_console, entry_slot));
    let catalog = emulators::get_catalog();
    let emu = catalog.iter().find(|e| e.id == emulator_id).ok_or_else(|| "Emulator not found".to_string())?.clone();
    let config = get_config();

    // Check if we should redirect to RetroArch for RA support
    let ra_config = retroachievements::load_config();
    let ra_active = !ra_config.token.is_empty() && !ra_config.username.is_empty();
    let ra_core_file = retroachievements::retroarch_core_for_emulator(&emu.id).map(emulators::core_file);
    let ra_core = ra_core_file.as_deref();
    let use_retroarch = ra_active && ra_core.is_some() && rom_path.is_some();

    let (install_dir, exe_path, effective_id) = if use_retroarch {
        let ra_dir = PathBuf::from(&config.emulators_directory).join("retroarch");
        let ra_exe = find_executable(&ra_dir, emulators::RETROARCH_EXE);
        if let Some(exe) = ra_exe {
            println!("[Launch] RA active — redirecting {} to RetroArch", emu.id);
            let effective_ra_dir = emulators::retroarch_data_dir(&exe);
            // Auto-download missing RA core if needed
            if let Some(core_name) = ra_core {
                let cores_dir = effective_ra_dir.join("cores");
                fs::create_dir_all(&cores_dir).ok();
                if !cores_dir.join(core_name).exists() {
                    println!("[Launch] Core '{}' missing — downloading...", core_name);
                    let correct_url = emulators::core_url(core_name);
                    if let Ok(dl_client) = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build() {
                        if let Ok(resp) = dl_client.get(&correct_url).send().await {
                            if resp.status().is_success() {
                                if let Ok(data) = resp.bytes().await {
                                    let tmp = effective_ra_dir.join("_core_tmp.zip");
                                    if fs::write(&tmp, &data).is_ok() {
                                        let _ = extract_zip(&tmp, &cores_dir);
                                        fs::remove_file(&tmp).ok();
                                        println!("[Launch] Core '{}' installed", core_name);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // Inject RA credentials into retroarch.cfg next to the exe
            let cfg_path = effective_ra_dir.join("retroarch.cfg");
            let cfg_content = fs::read_to_string(&cfg_path).unwrap_or_default();
            let new_cfg = retroachievements::inject_retroarch_cheevos_pub(
                &cfg_content, &ra_config.username, &ra_config.token
            );
            let _ = fs::write(&cfg_path, new_cfg);
            (effective_ra_dir, exe, "retroarch".to_string())
        } else {
            // RetroArch not installed, fall back to standalone
            println!("[Launch] RA active but RetroArch not installed — using standalone");
            let dir = PathBuf::from(&config.emulators_directory).join(&emu.id);
            let exe = find_executable(&dir, &emu.executable_name)
                .ok_or_else(|| format!("Executable '{}' not found.", emu.executable_name))?;
            (dir, exe, emu.id.clone())
        }
    } else {
        // For retroarch-* emulators, use the shared retroarch/ folder
        let dir = if emu.id.starts_with("retroarch-") {
            let shared_dir = PathBuf::from(&config.emulators_directory).join("retroarch");
            if let Some(ra_exe) = find_executable(&shared_dir, &emu.executable_name) {
                // Auto-download missing core for retroarch-* emulators (even without RA linked)
                if let Some(core_name) = &emu.core_name {
                    let cores_dir = emulators::retroarch_data_dir(&ra_exe).join("cores");
                    fs::create_dir_all(&cores_dir).ok();
                    if !cores_dir.join(core_name).exists() {
                        println!("[Launch] Core '{}' missing for {} — downloading...", core_name, emu.id);
                        push_log("INFO", &format!("Téléchargement du core {} en cours...", core_name));
                        let core_url = emulators::core_url(core_name);
                        if let Ok(dl_client) = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build() {
                            if let Ok(resp) = dl_client.get(&core_url).send().await {
                                if resp.status().is_success() {
                                    if let Ok(data) = resp.bytes().await {
                                        let tmp = cores_dir.join("_core_tmp.zip");
                                        if fs::write(&tmp, &data).is_ok() {
                                            let _ = extract_zip(&tmp, &cores_dir);
                                            fs::remove_file(&tmp).ok();
                                            println!("[Launch] Core '{}' installed for {}", core_name, emu.id);
                                            push_log("INFO", &format!("Core {} installé", core_name));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                shared_dir
            } else {
                PathBuf::from(&config.emulators_directory).join(&emu.id)
            }
        } else {
            PathBuf::from(&config.emulators_directory).join(&emu.id)
        };
        let exe = find_executable(&dir, &emu.executable_name)
            .ok_or_else(|| format!("Executable '{}' not found.", emu.executable_name))?;
        (dir, exe, emu.id.clone())
    };

    // KytyPS5 ships two programs: kyty_emulator.exe runs a game and only
    // prints its usage without one, so "open the emulator" starts its launcher.
    let exe_path = if effective_id == "kytyps5" && rom_path.is_none() {
        find_executable(&install_dir, emulators::kyty_launcher_name()).unwrap_or(exe_path)
    } else {
        exe_path
    };
    let mut cmd = Command::new(&exe_path);
    cmd.current_dir(exe_path.parent().unwrap_or(&install_dir));
    if let Some(rom) = rom_path.clone() {
        let mut final_path = launch_path(&rom, std::env::consts::OS);

        // CD-i: auto-convert .cue to .chd if needed (SAME CDi core only supports CHD)
        if emu.id == "retroarch-cdi" && final_path.to_lowercase().ends_with(".cue") {
            let chd_path = format!("{}.chd", &final_path[..final_path.len() - 4]);
            if !PathBuf::from(&chd_path).exists() {
                println!("[Launch] Converting CUE to CHD for CD-i: {}", final_path);
                push_log("INFO", "Conversion CUE → CHD en cours...");
                let chdman = chdman_path();
                if let Some(chdman_path) = chdman {
                    if chdman_path.exists() {
                        let mut conv_cmd = Command::new(&chdman_path);
                        conv_cmd.args(&["createcd", "-i", &final_path, "-o", &chd_path]);
                        #[cfg(target_os = "windows")]
                        {
                            use std::os::windows::process::CommandExt;
                            conv_cmd.creation_flags(0x08000000);
                        }
                        match conv_cmd.output() {
                            Ok(out) if out.status.success() => {
                                push_log("INFO", "Conversion CUE → CHD terminée");
                                final_path = chd_path;
                            }
                            Ok(out) => {
                                let stderr = String::from_utf8_lossy(&out.stderr);
                                push_log("ERROR", &format!("Conversion CUE → CHD échouée ({}): {}", out.status, head_bytes(stderr.trim(), 500)));
                            }
                            Err(e) => push_log("ERROR", &format!("chdman ne démarre pas: {}", e)),
                        }
                    } else {
                        push_log("WARN", &format!("chdman introuvable ({}): le CD-i est lancé avec le .cue", chdman_path.display()));
                    }
                } else {
                    push_log("WARN", "chdman introuvable: le CD-i est lancé avec le .cue");
                }
            } else {
                final_path = chd_path;
            }
        }
        println!("[Launch] Running: {:?} with Arg: {:?}", exe_path, final_path);
        push_log("INFO", &format!("Lancement: {} via {}", std::path::Path::new(&final_path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| final_path.clone()), effective_id));

        // Handle RetroArch cores — either from RA redirect or from retroarch-* emulators
        if use_retroarch {
            if let Some(core_name) = ra_core {
                let cores_dir = install_dir.join("cores");
                let core_path = cores_dir.join(core_name);
                if core_path.exists() {
                    println!("[Launch] Using RA core: {:?}", core_path);
                    cmd.arg("-L");
                    cmd.arg(&core_path);
                } else {
                    println!("[Launch] WARNING: Core '{}' not found in cores/, launching without -L", core_name);
                }
            }
        } else if effective_id.starts_with("retroarch") {
            if let Some(core) = &emu.core_name {
                let data_dir = emulators::retroarch_data_dir(&exe_path);
                let core_search_path = if data_dir.join("cores").exists() { data_dir } else { install_dir.clone() };
                if let Some(core_path) = find_executable(&core_search_path, core) {
                    println!("[Launch] Detected RetroArch core: {:?}", core_path);
                    cmd.arg("-L");
                    cmd.arg(core_path);
                } else {
                    println!("[Launch] WARNING: Core '{}' not found in {}", core, core_search_path.display());
                }
            }
        }

        // Resume from a save state (save states manager): RetroArch only.
        if let Some(slot) = entry_slot {
            if effective_id.starts_with("retroarch") {
                push_log("INFO", &format!("RetroArch: reprise depuis le slot {}", slot));
                cmd.arg("--entryslot").arg(slot.to_string());
            } else {
                push_log("WARN", &format!("Slot {} ignoré: {} n'est pas lancé via RetroArch", slot, effective_id));
            }
        }

        // Cemu, shadPS4 and KytyPS5 take the game behind a flag.
        if let Some(flag) = game_path_flag(&emu.id) {
            cmd.arg(flag);
        }

        cmd.arg(&final_path);
    }

    // Force borderless windowed fullscreen for RetroArch (no --fullscreen CLI flag,
    // as that triggers exclusive fullscreen which minimizes on focus loss)
    if effective_id == "retroarch" || effective_id.starts_with("retroarch-") {
        let cfg_path = emulators::retroarch_data_dir(&exe_path).join("retroarch.cfg");
        let cfg = fs::read_to_string(&cfg_path).unwrap_or_default();
        let settings = retroarch_launch_settings(config.retroarch_rewind, config.fps_counter);
        if let Some(rewind) = config.retroarch_rewind {
            push_log("INFO", &format!("RetroArch: rewind {} dans {}", if rewind { "activé" } else { "désactivé" }, cfg_path.display()));
        }
        if let Some(shown) = config.fps_counter {
            push_log("INFO", &format!("RetroArch: compteur de FPS {} dans {}", if shown { "activé" } else { "désactivé" }, cfg_path.display()));
        }
        if let Err(e) = fs::write(&cfg_path, set_retroarch_cfg_values(&cfg, &settings)) {
            push_log("WARN", &format!("RetroArch: impossible d'écrire {}: {}", cfg_path.display(), e));
        }
        // No --fullscreen arg: config handles it via borderless windowed mode
    } else {
        if let Some(on) = config.fps_counter {
            fps_counter::apply(&effective_id, &exe_path, on);
        }
        match effective_id.as_str() {
            "dolphin" => { if rom_path.is_some() { cmd.arg("-b"); } },
            "cemu" => { if rom_path.is_some() { cmd.arg("-f"); } },
            "ppsspp" => { cmd.arg("--fullscreen"); },
            "duckstation" => { cmd.arg("-fullscreen"); },
            "pcsx2" => { cmd.arg("-fullscreen"); },
            "mgba" => { cmd.arg("-f"); },
            "rpcs3" => { if rom_path.is_some() { cmd.arg("--no-gui"); cmd.arg("--fullscreen"); } },
            "shadps4" => { if rom_path.is_some() { cmd.arg("--fullscreen"); cmd.arg("true"); } },
            "kytyps5" => { if rom_path.is_some() { cmd.arg("--fullscreen"); } },
            "ryubing" => { cmd.arg("--fullscreen"); },
            "lichii" => { if rom_path.is_some() { cmd.arg("-f"); } },
            "azahar" => { /* no fullscreen flag — azahar doesn't support CLI fullscreen */ },
            "melonds" => { cmd.arg("--fullscreen"); },
            "project64" => { cmd.arg("--fullscreen"); },
            "xemu" => { cmd.arg("-full-screen"); },
            "xenia" => { cmd.arg("--fullscreen"); },
            "flycast" => { cmd.arg("--config"); cmd.arg("window:fullscreen=yes"); },
            _ => {}
        }
    }

    // xemu: copy BIOS files to %APPDATA%/xemu/xemu/ and configure xemu.toml with dvd_path
    if effective_id == "xemu" {
        if let Some(appdata) = dirs::config_dir() {
            let xemu_dir = appdata.join("xemu").join("xemu");
            fs::create_dir_all(&xemu_dir).ok();
            let exe_dir = exe_path.parent().unwrap_or(&install_dir);
            for file in &["mcpx_1.0.bin", "Complex_4627v1.03.bin", "xbox_hdd.qcow2"] {
                let src = exe_dir.join(file);
                let dst = xemu_dir.join(file);
                if src.exists() && !dst.exists() {
                    fs::copy(&src, &dst).ok();
                }
            }
            let toml_path = xemu_dir.join("xemu.toml");
            let path_of = |file: &str| xemu_dir.join(file).to_string_lossy().to_string();
            let dvd = rom_path.clone().unwrap_or_default();
            let files = [
                ("bootrom_path", path_of("mcpx_1.0.bin")),
                ("flashrom_path", path_of("Complex_4627v1.03.bin")),
                ("hdd_path", path_of("xbox_hdd.qcow2")),
                ("eeprom_path", path_of("eeprom.bin")),
                ("dvd_path", dvd),
            ];
            let existing = fs::read_to_string(&toml_path).unwrap_or_default();
            match xemu_toml(&existing, &files) {
                Ok(content) => {
                    if let Err(e) = atomic_file::write(&toml_path, content.as_bytes()) {
                        push_log("ERROR", &format!("xemu: impossible d'écrire {}: {}", toml_path.display(), e));
                    }
                }
                Err(e) => push_log("ERROR", &format!("xemu: {} illisible, laissé tel quel: {}", toml_path.display(), e)),
            }
        }
        // xemu reads the game from xemu.toml, remove the rom arg from cmd
        // Rebuild cmd without the rom path argument
        cmd = Command::new(&exe_path);
        cmd.current_dir(exe_path.parent().unwrap_or(&install_dir));
        cmd.arg("-full-screen");
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            println!("[Launch] ERROR spawning process: {}", e);
            push_log("ERROR", &format!("Échec lancement émulateur: {}", e));
            return Err(format!("Could not start emulator: {}", e));
        }
    };

    println!("[Launch] Success!");
    push_log("INFO", &format!("Émulateur {} démarré avec succès", emu.name));
    let launched_name = emu.name.clone();

    // Track playtime only when we have a ROM context (launching the bare emulator doesn't count as a game session).
    if let (Some(name), Some(console)) = (rom_name.clone(), rom_console.clone()) {
        let emulator_id_for_task = emu.id.clone();
        let exe_name = emu.executable_name.clone();
        // The overlay's Perfs strip measures this process (or its successor).
        // Named after the program really spawned: retroarch.exe when the
        // RetroAchievements redirect replaced the emulator.
        let child_pid = child.id();
        let spawned_file = exe_path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| exe_name.clone());
        perf::track(child_pid, &spawned_file);

        // Save current session to disk for crash recovery
        let session_file = emuworld_base_dir().join("current_session.json");
        let start_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let session_json = {
            let (n, c, e) = (name.clone(), console.clone(), emulator_id_for_task.clone());
            move |last_seen: u64| serde_json::json!({
                "game": n, "console": c, "emulator": e,
                "start_epoch": start_epoch, "last_seen_epoch": last_seen
            }).to_string()
        };
        let _ = fs::write(&session_file, session_json(start_epoch));

        // Heartbeat: refresh `last_seen_epoch` every 30 s while the game runs.
        // Crash recovery used to count from the game start until the *next*
        // EmuWorld launch — PC shut down mid-game, app reopened the next
        // morning, and 14 h of playtime were recorded. It now stops at the
        // last heartbeat. The mutex makes sure no heartbeat can rewrite the
        // file after the normal exit path below has removed it.
        let session_alive = std::sync::Arc::new(Mutex::new(true));
        {
            let alive = session_alive.clone();
            let file = session_file.clone();
            let contents_for = session_json;
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(30));
                let Ok(guard) = alive.lock() else { break };
                if !*guard { break; }
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                let _ = fs::write(&file, contents_for(now));
            });
        }

        // Wait for the child to exit on a blocking thread, then record the session.
        tauri::async_runtime::spawn_blocking(move || {
            use tauri::Emitter;
            let start = std::time::Instant::now();
            match child.wait() {
                Ok(status) => println!("[Launch] Child exited ({:?}) for {}", status, name),
                Err(e) => println!("[Launch] wait() failed: {}", e),
            }
            perf::launched_exited(child_pid);

            // If the process exited very quickly (<120s), check if a successor process
            // with the same exe name is still running (handles RPCS3 process re-launch)
            if start.elapsed().as_secs() < 120 {
                let poll_interval = std::time::Duration::from_secs(5);
                let max_wait = std::time::Duration::from_secs(28800); // 8h max
                let deadline = std::time::Instant::now() + max_wait;
                std::thread::sleep(std::time::Duration::from_secs(2)); // brief grace period
                while std::time::Instant::now() < deadline {
                    if process_running(&exe_name) != Some(true) {
                        break; // process gone (or no way to tell)
                    }
                    std::thread::sleep(poll_interval);
                }
            }

            let elapsed = start.elapsed().as_secs();
            // Stop the heartbeat and remove the recovery file *before*
            // recording, so a crash in between can't count the session twice.
            if let Ok(mut alive) = session_alive.lock() {
                *alive = false;
                let _ = fs::remove_file(emuworld_base_dir().join("current_session.json"));
            }
            // Ignore sessions < 3s (likely the emulator crashed or the user mis-clicked).
            if elapsed >= 3 {
                if let Err(e) = playtime::record_session(&console, &name, elapsed, &emulator_id_for_task) {
                    push_log("ERROR", &format!("Enregistrement de session échoué pour {}: {}", name, e));
                }
                // The journal the challenges are computed from.
                sessions::record(&console, &name, elapsed, &emulator_id_for_task);
            }
            perf::untrack(child_pid);
            let _ = app_handle.emit("game-closed", serde_json::json!({
                "console": console,
                "name": name,
                "seconds": elapsed,
            }));
        });
    } else {
        // No ROM context: just drop the child into its own thread so we don't leak a zombie.
        tauri::async_runtime::spawn_blocking(move || {
            let _ = child.wait();
        });
    }

    Ok(format!("Launched {}", launched_name))
}

/// Playtime to credit for a session left behind by a crash: from the game
/// start to the last heartbeat (not to "now", which may be days later).
/// Files written before heartbeats existed have no `last_seen_epoch`; their
/// real duration is unknown, so nothing is credited rather than a guess.
fn orphan_session_seconds(session: &serde_json::Value) -> u64 {
    let start = session["start_epoch"].as_u64().unwrap_or(0);
    let last_seen = session["last_seen_epoch"].as_u64().unwrap_or(0);
    if start == 0 || last_seen <= start {
        return 0;
    }
    // Same 24 h sanity cap as before: anything longer is a clock problem.
    (last_seen - start).min(86_400)
}

/// Whether a Wikipedia article can be the game's: at least half of the title's
/// meaningful words are in the article's name. Wikipedia's search always
/// answers something — "Mario Tennis Fever ROM" got the picture of "History of
/// video games" as its cover.
fn wiki_article_is_about(game_title: &str, article: &str) -> bool {
    const FILLER: [&str; 12] = ["the", "and", "les", "des", "une", "for", "video", "game", "games", "version", "edition", "rom"];
    let words = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .map(iidb::normalize_title)
            .filter(|w| w.len() >= 3 && !FILLER.contains(&w.as_str()))
            .collect()
    };
    let wanted = words(game_title);
    if wanted.is_empty() {
        return true;
    }
    let found = words(article);
    let shared = wanted.iter().filter(|w| found.contains(w)).count();
    shared * 2 >= wanted.len()
}

/// Flag some emulators want before the game's path.
fn game_path_flag(emulator_id: &str) -> Option<&'static str> {
    match emulator_id {
        "cemu" | "shadps4" | "lichii" => Some("-g"),
        "kytyps5" => Some("--game"),
        _ => None,
    }
}

/// Whether a GitHub release asset is the Windows 64-bit build of an emulator
/// ("…-win_x64.zip", "…-windows-x86_64.zip", "shadps4-win64-sdl-…zip").
fn is_windows_x64_asset(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("win")
        && (name.contains("x64") || name.contains("x86_64") || name.contains("win64"))
        && !name.contains("pdb")
        && !name.contains("dbg")
}

fn find_executable(dir: &PathBuf, name: &str) -> Option<PathBuf> {
    let target_name = name.to_lowercase();
    
    // 1. Direct match (try original and lowercase)
    let direct = dir.join(name);
    if direct.exists() { return Some(direct); }
    let direct_lower = dir.join(&target_name);
    if direct_lower.exists() { return Some(direct_lower); }

    // 2. Recursive search
    for entry in walkdir::WalkDir::new(dir).max_depth(5) {
        if let Ok(e) = entry {
            if e.file_type().is_file() {
                let file_name = e.file_name().to_string_lossy().to_lowercase();
                if file_name == target_name {
                    return Some(e.path().to_path_buf());
                }
            }
        }
    }

    // 3. Fallback: the first program that isn't an uninstaller
    for entry in walkdir::WalkDir::new(dir).max_depth(5) {
        if let Ok(e) = entry {
            if e.file_type().is_file() {
                let file_name = e.file_name().to_string_lossy().to_lowercase();
                if is_fallback_program(&file_name, has_executable_bit(e.path()), std::env::consts::OS) {
                    return Some(e.path().to_path_buf());
                }
            }
        }
    }
    None
}

/// A file `find_executable` may fall back to: an `.exe` on Windows; on Linux
/// an AppImage or an executable file without extension (not a `.so` library
/// or a `.sh` script). Never an uninstaller, a setup or (Linux) an updater.
fn is_fallback_program(file_name_lower: &str, executable_bit: bool, os: &str) -> bool {
    if file_name_lower.contains("uninstall") || file_name_lower.contains("setup") {
        return false;
    }
    if os == "windows" {
        file_name_lower.ends_with(".exe")
    } else {
        !file_name_lower.contains("updater")
            && (file_name_lower.ends_with(".appimage") || (executable_bit && !file_name_lower.contains('.')))
    }
}

#[cfg(unix)]
fn has_executable_bit(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).map(|m| m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

#[cfg(not(unix))]
fn has_executable_bit(_path: &std::path::Path) -> bool {
    false
}

static SCAN_CANCELLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
fn cancel_scan() {
    push_log("INFO", "Scan ROMs annulé par l'utilisateur");
    SCAN_CANCELLED.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[tauri::command]
fn scan_roms(directory: String) -> Vec<RomFile> {
    SCAN_CANCELLED.store(false, std::sync::atomic::Ordering::Relaxed);
    push_log("INFO", &format!("Scan ROMs démarré dans: {}", directory));
    let catalog = emulators::get_catalog();
    let mut roms = vec![];
    let dir = PathBuf::from(&directory);
    if !dir.exists() {
        push_log("WARN", &format!("Dossier ROMs inexistant: {}", directory));
        return roms;
    }

    // PS3 folder-based game detection: look for directories containing PS3_DISC.SFB.
    // Accept every folder alias ("PS3", "ps3"…) like the rest of the scan does,
    // not only a folder literally named "PlayStation 3".
    let ps3_dirs: Vec<PathBuf> = fs::read_dir(&dir)
        .map(|rd| rd.flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && p.file_name()
                .map(|n| normalize_console_folder(&n.to_string_lossy()) == "PlayStation 3")
                .unwrap_or(false))
            .collect())
        .unwrap_or_default();
    for ps3_dir in &ps3_dirs {
        if let Ok(entries) = fs::read_dir(ps3_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() && path.join("PS3_DISC.SFB").exists() {
                    let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    let eboot = path.join("PS3_GAME").join("USRDIR").join("EBOOT.BIN");
                    let launch_path = if eboot.exists() { eboot } else { path.clone() };
                    roms.push(RomFile {
                        name,
                        path: launch_path.to_string_lossy().to_string(),
                        console: "PlayStation 3".to_string(),
                        emulator_id: "rpcs3".to_string(),
                        extension: "bin".to_string(),
                    });
                }
            }
        }
    }

    // PS4 / PS5 games are folders too (ps_games.rs). Everything under those
    // console folders is theirs: their eboot.bin and data files must not be
    // picked up below as ROMs of another console.
    let mut folder_console_dirs: Vec<PathBuf> = vec![];
    if let Ok(entries) = fs::read_dir(&dir) {
        for console_dir in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            let console = console_dir.file_name()
                .map(|n| normalize_console_folder(&n.to_string_lossy()))
                .unwrap_or_default();
            let Some(emulator_id) = ps_games::emulator_for(&console) else { continue };
            for game in ps_games::scan_console_dir(&console_dir, &console) {
                roms.push(RomFile {
                    name: game.name,
                    path: game.launch_path.to_string_lossy().to_string(),
                    console: console.clone(),
                    emulator_id: emulator_id.to_string(),
                    extension: "bin".to_string(),
                });
            }
            folder_console_dirs.push(console_dir);
        }
    }

    for entry in walkdir::WalkDir::new(&dir).max_depth(5) {
        if SCAN_CANCELLED.load(std::sync::atomic::Ordering::Relaxed) { break; }
        if let Ok(e) = entry {
            if e.file_type().is_file() {
                if folder_console_dirs.iter().any(|d| e.path().starts_with(d)) {
                    continue;
                }
                if let Some(ext) = e.path().extension() {
                    let ext_str = ext.to_string_lossy().to_lowercase();

                    // Skip EBOOT.BIN files inside PS3 game folders (handled above)
                    let path_str = e.path().to_string_lossy().to_lowercase();
                    if ext_str == "bin" && (path_str.contains("ps3_game") || path_str.contains("usrdir")) {
                        continue;
                    }

                    // Skip .bin/.raw track files when a .cue or .gdi exists in the same folder
                    // (CD-based games: Dreamcast, Saturn, Sega CD, PS1)
                    if ext_str == "bin" || ext_str == "raw" {
                        if let Some(parent) = e.path().parent() {
                            let has_cue_or_gdi = parent.read_dir().map(|rd| {
                                rd.flatten().any(|f| {
                                    let fe = f.path().extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                                    fe == "cue" || fe == "gdi"
                                })
                            }).unwrap_or(false);
                            if has_cue_or_gdi {
                                continue;
                            }
                        }
                    }

                    // Skip .cue when a .gdi exists in the same folder (prefer .gdi for Dreamcast)
                    if ext_str == "cue" {
                        if let Some(parent) = e.path().parent() {
                            let has_gdi = parent.read_dir().map(|rd| {
                                rd.flatten().any(|f| {
                                    f.path().extension().map(|x| x.to_string_lossy().to_lowercase() == "gdi").unwrap_or(false)
                                })
                            }).unwrap_or(false);
                            if has_gdi {
                                continue;
                            }
                        }
                    }

                    // Skip junk files found in ROM folders (don't delete — just ignore)
                    let file_name_lower = e.path().file_name()
                        .map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default();
                    if file_name_lower == "vimm's lair.txt" || file_name_lower == "vimm.txt" {
                        continue;
                    }

                    // Skip .md files (markdown) — NOT Mega Drive ROMs
                    if ext_str == "md" {
                        let in_megadrive_folder = e.path().strip_prefix(&dir).ok()
                            .and_then(|rel| rel.components().next())
                            .map(|c| {
                                let f = c.as_os_str().to_string_lossy().to_lowercase();
                                f.contains("mega") || f.contains("genesis") || f == "md"
                            }).unwrap_or(false);
                        if !in_megadrive_folder {
                            continue;
                        }
                    }

                    // Try to infer console from parent folder name (matches target_console from Vimm or user-created folders)
                    let folder_console = e.path().strip_prefix(&dir).ok()
                        .and_then(|rel| rel.components().next())
                        .and_then(|c| {
                            let folder = c.as_os_str().to_string_lossy().to_string();
                            let normalized = normalize_console_folder(&folder);
                            catalog.iter().find(|emu| {
                                (emu.console.eq_ignore_ascii_case(&folder) || emu.console.eq_ignore_ascii_case(&normalized))
                                && emu.supported_extensions.contains(&ext_str)
                            }).map(|emu| (emu.console.clone(), emu.id.clone()))
                        });

                    // For .zip/.7z files, match by folder name alone (most emulators read zipped ROMs)
                    let folder_archive = if folder_console.is_none() && (ext_str == "zip" || ext_str == "7z") {
                        e.path().strip_prefix(&dir).ok()
                            .and_then(|rel| rel.components().next())
                            .and_then(|c| {
                                let folder = c.as_os_str().to_string_lossy().to_string();
                                let normalized = normalize_console_folder(&folder);
                                catalog.iter().find(|emu| {
                                    emu.console.eq_ignore_ascii_case(&folder) || emu.console.eq_ignore_ascii_case(&normalized)
                                }).map(|emu| (emu.console.clone(), emu.id.clone()))
                            })
                    } else { None };

                    let matched = folder_console.or(folder_archive).or_else(|| match_extension(&ext_str, &catalog));

                    if let Some((console, emu_id)) = matched {
                        let name = e.path().file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();

                        // Filter out updates and DLCs. A .nup holds the base game with
                        // its updates in one file: its "[v131072]" is not an update.
                        if ext_str != "nup" && is_update_or_dlc(&name, &ext_str) {
                            continue;
                        }

                        // Switch 2 games also come as .nsp / .xci, the Switch formats:
                        // their title id (04…) or their folder tells them apart.
                        let top_folder = e.path().strip_prefix(&dir).ok()
                            .and_then(|rel| rel.components().next())
                            .map(|c| c.as_os_str().to_string_lossy().to_string())
                            .unwrap_or_default();
                        let (console, emu_id) = if console == "Nintendo Switch" && is_switch2_game(&name, &top_folder) {
                            ("Nintendo Switch 2".to_string(), "lichii".to_string())
                        } else {
                            (console, emu_id)
                        };

                        roms.push(RomFile {
                            name,
                            path: e.path().to_string_lossy().to_string(),
                            console,
                            emulator_id: emu_id,
                            extension: ext_str,
                        });
                    }
                }
            }
        }
    }
    push_log("INFO", &format!("Scan ROMs terminé: {} jeux trouvés dans {}", roms.len(), directory));
    roms
}

/// Icon of a PS4 / PS5 folder game (`sce_sys/icon0.png`), looked up in the
/// library's console folders ("PS4", "PlayStation 4"…). None for other consoles.
fn folder_game_icon(roms_dir: &std::path::Path, console: &str, game_name: &str) -> Option<PathBuf> {
    ps_games::emulator_for(console)?;
    fs::read_dir(roms_dir).ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .filter(|p| p.file_name().map(|n| normalize_console_folder(&n.to_string_lossy()) == console).unwrap_or(false))
        .find_map(|dir| ps_games::icon_of(&dir, console, game_name))
}

fn normalize_console_folder(folder: &str) -> String {
    match folder.to_lowercase().as_str() {
        "psp" | "playstation portable" => "PlayStation Portable".to_string(),
        "ps1" | "psx" | "playstation" | "playstation 1" => "PlayStation 1".to_string(),
        "ps2" | "playstation 2" => "PlayStation 2".to_string(),
        "ps3" | "playstation 3" => "PlayStation 3".to_string(),
        "ps4" | "playstation 4" => "PlayStation 4".to_string(),
        "ps5" | "playstation 5" => "PlayStation 5".to_string(),
        "n64" | "nintendo 64" => "Nintendo 64".to_string(),
        "nds" | "ds" | "nintendo ds" => "Nintendo DS".to_string(),
        "3ds" | "nintendo 3ds" => "Nintendo 3DS".to_string(),
        "gc" | "gamecube" | "ngc" => "GameCube / Wii".to_string(),
        "wii" => "GameCube / Wii".to_string(),
        "wiiu" | "wii u" => "Wii U".to_string(),
        "nes" | "famicom" => "NES".to_string(),
        // Must be catalog console names: "SNES", "Game Boy" and "Game Boy
        // Color" exist nowhere in the catalog, so zipped ROMs in those folders
        // fell through to the extension match and were filed as Neo-Geo.
        // Game Boy / Color games are handled by the Game Boy Advance emulators.
        "snes" | "super nintendo" | "super famicom" | "sfc" => "Super Nintendo".to_string(),
        "gba" | "game boy advance" => "Game Boy Advance".to_string(),
        "gb" | "game boy" | "gbc" | "game boy color" => "Game Boy Advance".to_string(),
        "arcade" | "mame" | "fbneo" | "fba" => "Arcade".to_string(),
        "neo geo" | "neogeo" | "neo-geo" => "Neo-Geo".to_string(),
        "atari 2600" | "atari2600" | "a2600" => "Atari 2600".to_string(),
        "wonderswan" | "wonderswan color" | "ws" | "wsc" => "WonderSwan".to_string(),
        "switch" | "nintendo switch" => "Nintendo Switch".to_string(),
        "switch 2" | "switch2" | "ns2" | "nintendo switch 2" => "Nintendo Switch 2".to_string(),
        "md" | "megadrive" | "mega drive" | "genesis" => "Mega Drive".to_string(),
        "dc" | "dreamcast" => "Dreamcast".to_string(),
        "vb" | "virtual boy" => "Virtual Boy".to_string(),
        "sega cd" | "mega cd" | "segacd" | "megacd" => "Sega CD".to_string(),
        "32x" | "sega 32x" => "Sega 32X".to_string(),
        "xbox" => "Xbox".to_string(),
        "xbox 360" | "xbox360" | "x360" => "Xbox 360".to_string(),
        "atari 5200" | "atari5200" => "Atari 5200".to_string(),
        "atari 7800" | "atari7800" => "Atari 7800".to_string(),
        "jaguar" | "atari jaguar" => "Jaguar".to_string(),
        "lynx" | "atari lynx" => "Lynx".to_string(),
        "turbografx-16" | "turbografx16" | "tg16" | "pc engine" | "pce" => "TurboGrafx-16".to_string(),
        "turbografx-cd" | "tgcd" | "pc engine cd" | "pcecd" => "TurboGrafx-CD".to_string(),
        "cd-i" | "cdi" | "philips cd-i" => "CD-i".to_string(),
        "saturn" | "sega saturn" => "Saturn".to_string(),
        "game gear" | "gg" | "gamegear" => "Game Gear".to_string(),
        "sms" | "master system" | "sega master system" => "Master System".to_string(),
        _ => folder.to_string(),
    }
}

/// Detect if a ROM file is a game update or DLC (should be hidden from the library)
/// A Switch-format file (.nsp / .xci) that is a Switch 2 game: Switch 2 title
/// ids start with 04 (Switch: 01), or the file sits in a "Switch 2" folder
/// ("jeux switch 2", "NS2", "Nintendo Switch2"…).
fn is_switch2_game(name: &str, top_folder: &str) -> bool {
    if let Some(id) = title_id_in(name) {
        return id.starts_with("04");
    }
    let folder: String = top_folder.to_lowercase().split_whitespace().collect();
    folder.contains("switch2") || folder == "ns2"
}

/// The 16-digit title id written in brackets in a file name, wherever the
/// brackets are ("[Game] Pokopia (v2.0.1)[0400A3A01EE4C000]").
fn title_id_in(name: &str) -> Option<String> {
    name.split('[')
        .skip(1)
        .filter_map(|part| part.split(']').next())
        .find(|inner| inner.len() == 16 && inner.chars().all(|c| c.is_ascii_hexdigit()))
        .map(|id| id.to_uppercase())
}

fn is_update_or_dlc(name: &str, _ext: &str) -> bool {
    let lower = name.to_lowercase();

    // "Incl. DLC" / "+ DLC" / "with DLC" patterns mean base game bundled with DLC — keep it
    let has_bundled_dlc = lower.contains("incl") && lower.contains("dlc")
        || lower.contains("+ dlc")
        || lower.contains("+dlc")
        || lower.contains("with dlc")
        || lower.contains("all dlc")
        || lower.contains("dlcs");

    // Switch Title ID detection: Extract hex IDs from brackets
    // Base game IDs MUST end in 000.
    // Updates end in 800, DLCs end in 001-7FF.
    if let Some(id) = extract_title_id(name) {
        // Same layout on Switch 2, whose ids start with 04.
        if (id.starts_with("010") || id.starts_with("040")) && !id.ends_with("000") {
            return true;
        }
        // Wii U check: Base=00050000, Update=0005000E, DLC=0005000C
        if id.starts_with("0005000E") || id.starts_with("0005000C") {
            return true;
        }
    }

    // Keyword-based detection — but skip if bundled DLC pattern detected.
    // Match whole words only: a substring test hid real games from the
    // library ("Dispatch", "Patchwork Heroes" contain "patch").
    if !has_bundled_dlc {
        let is_marker = |w: &str| matches!(w, "dlc" | "update" | "patch" | "upd");
        if lower.split(|c: char| !c.is_alphanumeric()).any(is_marker) {
            return true;
        }
    }

    // Additional Switch specific: Check for version strings in brackets like [v65536]
    // Base games are usually [v0].
    if lower.contains("[v0]") {
        // Base game, don't filter
    } else if lower.contains("[v") {
        // likely an update like [v65536]
        return true;
    }

    false
}

#[allow(dead_code)]
/// Strip version tags like "(v1.01)" or "(Rev 1)" from a name
fn regex_strip_version(name: &str) -> String {
    let mut result = name.to_string();
    // Remove (vX.XX) patterns
    while let Some(start) = result.find("(v") {
        if let Some(end) = result[start..].find(')') {
            result = format!("{}{}", &result[..start], &result[start + end + 1..]);
        } else {
            break;
        }
    }
    // Remove (Rev X) patterns
    while let Some(start) = result.find("(Rev ") {
        if let Some(end) = result[start..].find(')') {
            result = format!("{}{}", &result[..start], &result[start + end + 1..]);
        } else {
            break;
        }
    }
    result.trim().to_string()
}

/// Strip language/scene tags but keep region tags
fn regex_strip_tags(name: &str) -> String {
    let mut result = name.to_string();
    let regions = ["Europe", "USA", "World", "Japan", "France", "Germany", "Italy", "Spain", "Netherlands", "Sweden", "Australia", "Brazil", "Korea", "China"];
    
    let mut changed = true;
    while changed {
        changed = false;
        if let Some(start) = result.rfind('(') {
            if let Some(end_offset) = result[start..].find(')') {
                let end = start + end_offset;
                let content = &result[start + 1..end];
                
                // If it's NOT a known region, strip it
                let is_region = regions.iter().any(|&r| content.contains(r));
                if !is_region {
                    result = format!("{}{}", &result[..start], &result[end + 1..]);
                    changed = true;
                    continue;
                }
            }
        }
        if let Some(start) = result.rfind('[') {
            if let Some(end_offset) = result[start..].find(']') {
                let end = start + end_offset;
                result = format!("{}{}", &result[..start], &result[end + 1..]);
                changed = true;
            }
        }
    }
    result.replace("  ", " ").trim().to_string()
}

#[allow(dead_code)]
/// Strip ALL parenthetical content to get the base game name
fn regex_strip_all_parens(name: &str) -> String {
    let mut result = name.to_string();
    loop {
        if let Some(start) = result.find('(') {
            if let Some(end) = result[start..].find(')') {
                result = format!("{}{}", &result[..start], &result[start + end + 1..]);
            } else {
                break;
            }
        } else {
            break;
        }
    }
    // Also strip brackets
    loop {
        if let Some(start) = result.find('[') {
            if let Some(end) = result[start..].find(']') {
                result = format!("{}{}", &result[..start], &result[start + end + 1..]);
            } else {
                break;
            }
        } else {
            break;
        }
    }
    result.trim().to_string()
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RomFile {
    pub name: String,
    pub path: String,
    pub console: String,
    pub emulator_id: String,
    pub extension: String,
}

/// A ROM may only be deleted when it really lies in the library folder.
/// Refused when either path can't be resolved (it used to delete anyway).
fn rom_inside_library(file: &std::path::Path, roms_root: &std::path::Path) -> bool {
    match (file.canonicalize(), roms_root.canonicalize()) {
        (Ok(f), Ok(root)) => f.starts_with(&root) && f.is_file(),
        _ => false,
    }
}

#[tauri::command]
fn delete_rom(path: String) -> Result<String, String> {
    push_log("INFO", &format!("Suppression ROM demandée: {}", path));
    let p = PathBuf::from(&path);
    if !p.exists() {
        push_log("WARN", &format!("Suppression impossible — fichier introuvable: {}", path));
        return Err("File not found".to_string());
    }

    // PS3 / PS4 / PS5 games are whole folders: deleting the one file the
    // library points at would leave the rest of the game on disk.
    if ps_games::is_folder_game_path(&p) {
        push_log("WARN", &format!("Suppression refusée (jeu en dossier): {}", path));
        return Err("Ce jeu est un dossier complet : supprime son dossier depuis l'explorateur".to_string());
    }

    let config = get_config();
    if !rom_inside_library(&p, &PathBuf::from(&config.roms_directory)) {
        push_log("WARN", &format!("Suppression refusée (hors du dossier ROMs ou chemin illisible): {}", path));
        return Err("Accès refusé : fichier hors du dossier ROMs".to_string());
    }

    // Delete the ROM file
    fs::remove_file(&p).map_err(|e| format!("Failed to delete ROM: {}", e))?;
    
    // Attempt to delete cached cover if any
    let config = get_config();
    let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let console_dir = p.parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    
    for ext in &["webp", "png"] {
        let cover_path = PathBuf::from(&config.covers_directory)
            .join(&console_dir)
            .join(format!("{}.{}", name, ext));
        if cover_path.exists() {
            let _ = fs::remove_file(&cover_path);
        }
    }
    
    Ok(format!("Deleted {}", name))
}

fn match_extension(ext: &str, catalog: &[emulators::EmulatorInfo]) -> Option<(String, String)> {
    // 1. Prefer emulators that ONLY support this extension (more specific)
    for emu in catalog {
        if emu.supported_extensions.len() == 1 && emu.supported_extensions[0] == ext {
            return Some((emu.console.clone(), emu.id.clone()));
        }
    }
    
    // 2. Prefer non-generic emulators (not Arcade/Multi-System) for common extensions
    for emu in catalog {
        if emu.id != "retroarch-arcade" && emu.id != "retroarch" {
            for supported_ext in &emu.supported_extensions {
                if supported_ext == ext {
                    return Some((emu.console.clone(), emu.id.clone()));
                }
            }
        }
    }

    // 3. Fallback to any match (including generic ones)
    for emu in catalog {
        for supported_ext in &emu.supported_extensions {
            if supported_ext == ext {
                return Some((emu.console.clone(), emu.id.clone()));
            }
        }
    }
    None
}

fn save_cover_as_webp(png_bytes: &[u8], dest_dir: &PathBuf, safe_name: &str) -> Option<String> {
    let _ = fs::create_dir_all(dest_dir);
    let img = ImageReader::new(Cursor::new(png_bytes))
        .with_guessed_format().ok()?
        .decode().ok()?;
    // iiDB art is 1024×1024+ (≈550 KB PNG): cards never show covers that
    // large, so cap the cached copy at 800 px to keep the cache small.
    const MAX_COVER_PX: u32 = 800;
    let img = if img.width() > MAX_COVER_PX || img.height() > MAX_COVER_PX {
        img.resize(MAX_COVER_PX, MAX_COVER_PX, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let encoder = webp::Encoder::from_image(&img).ok()?;
    let webp_data = encoder.encode(85.0);
    let webp_path = dest_dir.join(format!("{}.webp", safe_name));
    fs::write(&webp_path, &*webp_data).ok()?;
    Some(format!("data:image/webp;base64,{}", base64::engine::general_purpose::STANDARD.encode(&*webp_data)))
}

/// Cover lookups that may hit the network at the same time. Every card of
/// the library asks for its cover when it appears: after "Clear cover cache"
/// that was ~700 lookups at once, and iiDB answered 429 while connections to
/// every source failed ("error sending request"), so many well-known games
/// ended up without a cover. Cached covers never wait for a slot.
const COVER_FETCH_CONCURRENCY: usize = 6;

fn cover_fetch_slots() -> &'static tokio::sync::Semaphore {
    static SLOTS: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
    SLOTS.get_or_init(|| tokio::sync::Semaphore::new(COVER_FETCH_CONCURRENCY))
}

/// One HTTP client (one connection pool) for all cover lookups, instead of a
/// new client, pool and TLS handshake per game.
fn cover_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
            .pool_max_idle_per_host(COVER_FETCH_CONCURRENCY)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// nlib.cc icon (official eShop art, 512×512) of a Switch title ID.
fn nlib_icon_url(title_id: &str) -> Option<String> {
    let valid = title_id.len() == 16 && title_id.chars().all(|c| c.is_ascii_hexdigit());
    valid.then(|| format!("https://api.nlib.cc/nx/{}/icon/512/512", title_id.to_ascii_uppercase()))
}

fn cover_requests() -> &'static cover_dedup::Coalescer<Result<String, String>> {
    static C: OnceLock<cover_dedup::Coalescer<Result<String, String>>> = OnceLock::new();
    C.get_or_init(cover_dedup::Coalescer::new)
}

/// Games no source had, not searched again for 10 minutes (see cover_dedup.rs).
fn cover_misses() -> &'static cover_dedup::MissMemo {
    static M: OnceLock<cover_dedup::MissMemo> = OnceLock::new();
    M.get_or_init(|| cover_dedup::MissMemo::new(std::time::Duration::from_secs(600)))
}

fn cover_key(game_name: &str, console: &str) -> String {
    format!("{}|{}", console, game_name)
}

/// Cached cover file name for a game (as `fetch_boxart` names it).
fn cover_safe_name(game_name: &str) -> String {
    game_name.chars().map(|c| if ['*', '/', '<', '>', '?', '\\', '|', '"', ':'].contains(&c) { '_' } else { c }).collect()
}

/// Replaces a game's cached cover with `image`: removes the files the cache
/// lookup would match exactly (any extension), then saves the WebP.
fn replace_cached_cover(dir: &PathBuf, game_name: &str, image: &[u8]) -> Option<String> {
    let norm = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let target = norm(game_name);
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if let Some((stem, ext)) = name.rsplit_once('.') {
                if ["png", "jpg", "jpeg", "webp"].contains(&ext) && norm(stem) == target {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }
    save_cover_as_webp(image, dir, &cover_safe_name(game_name))
}

/// "Choisir la cover": downloads the box art the user picked (iiDB's or
/// SteamGridDB's image hosts only) and makes it the game's cached cover.
#[tauri::command]
async fn set_cover_from_url(game_name: String, console: String, url: String, parent_id: Option<i64>) -> Result<String, String> {
    push_log("INFO", &format!("Cover choisie pour '{}' ({})", game_name, console));
    // iiDB's asset host or SteamGridDB's, nothing else.
    if !url.starts_with(iidb_api::ASSET_HOST) && !steamgriddb::is_image_url(&url) {
        push_log("WARN", &format!("Cover refusée (hôte inattendu) pour '{}'", game_name));
        return Err("Adresse d'image inattendue".into());
    }
    let resp = cover_http_client().get(&url).send().await.map_err(|e| {
        push_log("ERROR", &format!("Téléchargement de la cover choisie échoué: {}", e));
        e.to_string()
    })?;
    if !resp.status().is_success() {
        push_log("ERROR", &format!("Cover choisie: HTTP {}", resp.status()));
        return Err(format!("HTTP {}", resp.status()));
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    let dir = PathBuf::from(&get_config().covers_directory).join(console.replace('/', "-"));
    let data_url = replace_cached_cover(&dir, &game_name, &bytes).ok_or_else(|| {
        push_log("ERROR", &format!("Cover choisie illisible pour '{}'", game_name));
        "Image illisible".to_string()
    })?;
    push_log("INFO", &format!("Cover remplacée pour '{}' ({})", game_name, console));
    // The iiDB game picked here is the one to use for this ROM from now on.
    if let Some(id) = parent_id {
        iidb_api::remember_parent(&game_name, &console, id);
    }
    Ok(data_url)
}

/// Largest image accepted as a cover from the user's files.
const MAX_COVER_FILE_BYTES: u64 = 25 * 1024 * 1024;

/// Reads an image the user picked for a cover: image extension, sane size.
fn read_cover_file(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if !["png", "jpg", "jpeg", "webp", "gif", "bmp"].contains(&ext.as_str()) {
        return Err("Format non pris en charge (PNG, JPG, WebP, GIF ou BMP)".into());
    }
    let size = fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_COVER_FILE_BYTES {
        return Err("Image trop lourde (25 Mo maximum)".into());
    }
    fs::read(path).map_err(|e| e.to_string())
}

/// "Choisir la cover" → "Depuis un fichier…": makes an image from the
/// user's disk the game's cached cover (converted to WebP like the others).
#[tauri::command]
fn set_cover_from_file(game_name: String, console: String, path: String) -> Result<String, String> {
    push_log("INFO", &format!("Cover depuis un fichier pour '{}' ({})", game_name, console));
    let bytes = read_cover_file(std::path::Path::new(&path)).map_err(|e| {
        push_log("WARN", &format!("Cover depuis un fichier refusée pour '{}': {}", game_name, e));
        e
    })?;
    let dir = PathBuf::from(&get_config().covers_directory).join(console.replace('/', "-"));
    let data_url = replace_cached_cover(&dir, &game_name, &bytes).ok_or_else(|| {
        push_log("ERROR", &format!("Image illisible pour la cover de '{}'", game_name));
        "Image illisible".to_string()
    })?;
    push_log("INFO", &format!("Cover remplacée depuis un fichier pour '{}' ({})", game_name, console));
    Ok(data_url)
}

/// One cover search per game at a time: a request for a game already being
/// searched waits for that search (StrictMode, several views mounting it).
#[tauri::command]
async fn fetch_boxart(app_handle: tauri::AppHandle, game_name: String, console: String, force_refresh: Option<bool>) -> Result<String, String> {
    let key = format!("{}|{}", cover_key(&game_name, &console), force_refresh.unwrap_or(false));
    let found = cover_requests().run(key, fetch_boxart_once(app_handle.clone(), game_name.clone(), console.clone(), force_refresh)).await;
    if found.is_ok() {
        return found;
    }
    // "Super Mario Bros. Wonder – Nintendo Switch 2 Edition" is the Switch game
    // with an upgrade: no source lists it under that name, its Switch box is the game's.
    if let Some(switch_title) = switch2_edition_base(&game_name, &console) {
        push_log("INFO", &format!("Cover: '{}' cherchée comme le jeu Switch '{}'", game_name, switch_title));
        let switch = "Nintendo Switch".to_string();
        let key = format!("{}|{}", cover_key(&switch_title, &switch), force_refresh.unwrap_or(false));
        if let Ok(cover) = cover_requests().run(key, fetch_boxart_once(app_handle, switch_title, switch, force_refresh)).await {
            return Ok(cover);
        }
    }
    found
}

/// For a "… Nintendo Switch 2 Edition" game of the Switch 2 library: the title
/// of the Switch game it upgrades.
fn switch2_edition_base(game_name: &str, console: &str) -> Option<String> {
    if console != "Nintendo Switch 2" {
        return None;
    }
    let title = iidb::title_from_rom_name(game_name);
    let re = Regex::new(r"(?i)^(.+?)[\s\-–:+]*\b(?:nintendo\s+)?switch\s*2\s+edition\b").ok()?;
    let base = re.captures(&title)?.get(1)?.as_str().trim().to_string();
    (base.chars().count() >= 2).then_some(base)
}

async fn fetch_boxart_once(app_handle: tauri::AppHandle, game_name: String, console: String, force_refresh: Option<bool>) -> Result<String, String> {
    let force_refresh = force_refresh.unwrap_or(false);
    let config = get_config();
    let covers_dir = PathBuf::from(&config.covers_directory);

    // Helper to log to frontend via events
    let log_event = {
        let app_handle = app_handle.clone();
        let game_name = game_name.clone();
        move |url: &str, status: &str, err: Option<String>| {
            use tauri::Emitter;
            let _ = app_handle.emit("boxart-log", serde_json::json!({
                "game": game_name,
                "url": url,
                "status": status,
                "error": err
            }));
        }
    };

    let libretro_systems = match console.as_ref() {
        "NES" | "Famicom" => vec!["Nintendo - Nintendo Entertainment System"],
        "SNES" | "Super Famicom" | "Super Nintendo" => vec!["Nintendo - Super Nintendo Entertainment System"],
        "Nintendo 64" | "N64" => vec!["Nintendo - Nintendo 64"],
        "Game Boy" => vec!["Nintendo - Game Boy", "Nintendo - Game Boy Color"],
        "Game Boy Color" | "GBC" => vec!["Nintendo - Game Boy Color", "Nintendo - Game Boy"],
        "Game Boy Advance" | "GBA" => vec!["Nintendo - Game Boy Advance", "Nintendo - Game Boy Color", "Nintendo - Game Boy"],
        "Nintendo DS" => vec!["Nintendo - Nintendo DS"],
        "Nintendo 3DS" | "3DS" => vec!["Nintendo - Nintendo 3DS"],
        "GameCube" => vec!["Nintendo - GameCube", "Nintendo - Wii"],
        "GameCube / Wii" | "GameCube - Wii" => vec!["Nintendo - Wii", "Nintendo - GameCube"],
        "Wii" => vec!["Nintendo - Wii", "Nintendo - GameCube"],
        "Wii U" => vec!["Nintendo - Wii U", "Nintendo - Wii"],
        "Nintendo Switch" => vec!["Nintendo - Nintendo Switch"],
        "Virtual Boy" => vec!["Nintendo - Virtual Boy"],
        "PlayStation 1" | "PS1" => vec!["Sony - PlayStation"],
        "PlayStation 2" | "PS2" => vec!["Sony - PlayStation 2"],
        "PlayStation Portable" | "PSP" => vec!["Sony - PlayStation Portable"],
        "Mega Drive" | "Genesis" => vec!["Sega - Mega Drive - Genesis"],
        "Dreamcast" => vec!["Sega - Dreamcast"],
        "Master System" => vec!["Sega - Master System - Mark III"],
        "Game Gear" => vec!["Sega - Game Gear"],
        "Saturn" => vec!["Sega - Saturn"],
        "Sega CD" => vec!["Sega - Mega-CD - Sega CD"],
        "Sega 32X" => vec!["Sega - 32X"],
        "Xbox" => vec!["Microsoft - Xbox"],
        "Xbox 360" => vec!["Microsoft - Xbox 360"],
        "PlayStation 3" | "PS3" => vec!["Sony - PlayStation 3"],
        "Atari 2600" => vec!["Atari - 2600"],
        "Atari 5200" => vec!["Atari - 5200"],
        "Atari 7800" => vec!["Atari - 7800"],
        "Jaguar" => vec!["Atari - Jaguar"],
        "Lynx" => vec!["Atari - Lynx"],
        "TurboGrafx-16" => vec!["NEC - PC Engine - TurboGrafx 16"],
        "TurboGrafx-CD" => vec!["NEC - PC Engine CD - TurboGrafx-CD"],
        "CD-i" => vec!["Philips - CDi"],
        _ => vec![],
    };

    let candidates = generate_search_candidates(&game_name, &console);
    let safe_name = cover_safe_name(&game_name);

    let norm_target = game_name.to_lowercase().chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>();

    // Console-specific size thresholds to block junk/icons but keep small retro covers
    let min_size: usize = match console.as_str() {
        "Nintendo Switch" | "Wii U" => 10000,
        "NES" | "SNES" | "Super Nintendo" | "Game Boy" | "Game Boy Color" | "Game Boy Advance" => 3000,
        "Wii" | "GameCube" | "GameCube / Wii" | "PlayStation 2" => 5000,
        _ => 5000,
    };

    // Sanitize console name for filesystem ("GameCube / Wii" -> "GameCube - Wii")
    let safe_console: String = console.replace("/", "-");
    let console_covers_dir = covers_dir.join(&safe_console);
    let synonym_groups = vec![
        vec!["rouge", "red"], vec!["bleu", "blue"], vec!["jaune", "yellow"],
        vec!["argent", "silver"], vec!["or", "gold"], vec!["cristal", "crystal"],
        vec!["rubis", "ruby"], vec!["saphir", "sapphire"], vec!["emeraude", "emerald"],
        vec!["platine", "platinum"], vec!["perle", "pearl"], vec!["diamant", "diamond"],
        vec!["noir", "black"], vec!["blanc", "white"],
        vec!["soleil", "sun"], vec!["lune", "moon"],
        vec!["epee", "sword"], vec!["bouclier", "shield"],
        vec!["violet", "violet"], vec!["ecarlate", "scarlet"],
        vec!["vert", "green"]
    ];

    let check_mismatch = |target: &str, candidate: &str| -> Option<String> {
        let t_low = target.to_lowercase();
        let c_low = candidate.to_lowercase();
        
        for group in &synonym_groups {
            // Check for entire words using word boundaries to avoid "Bros" matching "Or"
            let target_has_group = group.iter().any(|syn| {
                let re = regex::Regex::new(&format!(r"(?i)\b{}\b", syn)).ok();
                re.map(|r| r.is_match(&t_low)).unwrap_or(false)
            });
            let candidate_has_group = group.iter().any(|syn| {
                let re = regex::Regex::new(&format!(r"(?i)\b{}\b", syn)).ok();
                re.map(|r| r.is_match(&c_low)).unwrap_or(false)
            });
            
            if target_has_group != candidate_has_group {
                return Some(format!("Mismatch on group {:?} (Target: {}, Candidate: {})", group, target_has_group, candidate_has_group));
            }
        }
        None
    };

    // Fast path, taken for almost every card of a library that already has its
    // covers: the file saved under this game's name. No log line, no event to
    // the UI and no folder listing — with hundreds of cards, those were what
    // kept the CPU and the disk busy while a console was opening.
    if !force_refresh {
        if let Some((data, mime)) = exact_cached_cover(&console_covers_dir, &safe_name, min_size) {
            return Ok(format!("data:{};base64,{}", mime, base64::engine::general_purpose::STANDARD.encode(&data)));
        }
    }

    push_log("INFO", &format!("Fetch cover: '{}' ({}) [force={}]", game_name, console, force_refresh));
    write_to_boxart_log(&format!("=== FETCH START: {} ({}) {} ===", game_name, console, if force_refresh { "[force]" } else { "" }));

    // If the user hit Retry, remove any stale cache entry so we can't fall back to it.
    if force_refresh {
        let target_png = console_covers_dir.join(format!("{}.png", &safe_name));
        let target_webp = console_covers_dir.join(format!("{}.webp", &safe_name));
        let _ = std::fs::remove_file(&target_png);
        let _ = std::fs::remove_file(&target_webp);
    }

    // 1. First check local covers directory (skipped when force_refresh is set)
    if !force_refresh {
    if let Ok(entries) = std::fs::read_dir(&console_covers_dir) {
        let mut best_local = None;
        for entry in entries.flatten() {
            if let Some(file_name) = entry.file_name().to_str() {
                let lower = file_name.to_lowercase();
                if lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg") || lower.ends_with(".webp") {
                    let name_no_ext = lower.rsplit_once('.').map(|(n,_)| n).unwrap_or(&lower);
                    let norm_file = name_no_ext.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
                    
                    if norm_file == norm_target {
                        best_local = Some(entry.path());
                        break;
                    }
                    
                    if best_local.is_none() && (norm_target.contains(&norm_file) || norm_file.contains(&norm_target)) {
                        if let Some(reason) = check_mismatch(&game_name, &lower) {
                            write_to_boxart_log(&format!("Local Reject: {} - Reason: {}", lower, reason));
                            continue;
                        }
                        if norm_file.len() > 3 {
                            best_local = Some(entry.path());
                        }
                    }
                }
            }
        }
        
        if let Some(path) = best_local {
            if let Ok(data) = std::fs::read(&path) {
                if data.len() >= min_size {
                    log_event("Local Cache", "Match Found", None);
                    write_to_boxart_log("Result: Local Cache Success");
                    // Don't store URLs from cache — only real fetches (sections 2-4) store correct URLs
                    let b64 = base64::engine::general_purpose::STANDARD.encode(&data);
                    let mime = if path.extension().and_then(|e| e.to_str()) == Some("webp") { "image/webp" } else { "image/png" };
                    return Ok(format!("data:{};base64,{}", mime, b64));
                }
            }
        }
    }
    }

    // PS4 / PS5: the game's own icon in its folder, before any web search.
    if let Some(icon) = folder_game_icon(std::path::Path::new(&config.roms_directory), &console, &game_name) {
        match std::fs::read(&icon) {
            Ok(bytes) => {
                if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                    push_log("INFO", &format!("Cover {}: icône du jeu '{}' ({})", console, game_name, icon.display()));
                    log_event("sce_sys/icon0.png", "Local Success", None);
                    return Ok(data_url);
                }
                push_log("WARN", &format!("Icône illisible pour '{}': {}", game_name, icon.display()));
            }
            Err(e) => push_log("WARN", &format!("Icône de '{}' non lue: {}", game_name, e)),
        }
    }

    // Searched a moment ago and found nowhere: don't run every source again.
    if !force_refresh && cover_misses().recently_missed(&cover_key(&game_name, &console), std::time::Instant::now()) {
        return Err("No boxart found".to_string());
    }

    // iiDB first, through its official API and only with the user's own key
    // (iidb_api.rs). Lookups are queued and batched by 25, so this runs
    // before taking one of the 6 cover slots.
    if let Some(url) = iidb_api::find_boxart(&game_name, &console).await {
        match cover_http_client().get(&url).send().await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(bytes) = resp.bytes().await {
                    if bytes.len() >= min_size {
                        if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                            push_log("INFO", &format!("Cover iiDB (API officielle) trouvée: '{}' ({})", game_name, console));
                            return Ok(data_url);
                        }
                    }
                }
            }
            Ok(resp) => push_log("WARN", &format!("Cover iiDB HTTP {} pour '{}'", resp.status(), game_name)),
            Err(e) => push_log("WARN", &format!("Téléchargement cover iiDB échoué ('{}'): {}", game_name, e)),
        }
    }

    // Network part: at most COVER_FETCH_CONCURRENCY games at a time.
    let _slot = cover_fetch_slots().acquire().await.map_err(|e| e.to_string())?;
    let client = cover_http_client().clone();

    // min_size already computed above

    // (iiDB is queried above, through its official API only; see iidb_api.rs.)

    // === SWITCH: official eShop icon by title ID ===
    // nlib.cc first: tinfoil.media answers 503 or hangs since November 2026,
    // which left well-known games (Luigi's Mansion 2 HD, Forager…) coverless.
    if console == "Nintendo Switch" {
        if let Some(id) = extract_title_id(&game_name).or_else(|| resolve_title_id(&game_name)) {
            if let Some(url) = nlib_icon_url(&id) {
                write_to_boxart_log(&format!("Trying nlib.cc: {}", url));
                match client.get(&url).send().await {
                    Ok(resp) if resp.status().is_success() => {
                        if let Ok(bytes) = resp.bytes().await {
                            if bytes.len() >= min_size {
                                push_log("INFO", &format!("Cover Switch (nlib) trouvée: '{}' [{}]", game_name, id));
                                store_cover_url(&format!("{}::{}", console, game_name), &url);
                                if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                                    return Ok(data_url);
                                }
                                return Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)));
                            }
                        }
                    }
                    Ok(resp) => write_to_boxart_log(&format!("nlib.cc HTTP {} for {}", resp.status(), id)),
                    Err(e) => push_log("WARN", &format!("nlib.cc indisponible pour '{}': {}", game_name, e)),
                }
            }
            let url = format!("https://tinfoil.media/ti/{}/512/512", id);
            write_to_boxart_log(&format!("Trying Tinfoil.media: {}", url));
            if let Ok(resp) = client.get(&url).send().await {
                if resp.status().is_success() {
                    if let Ok(bytes) = resp.bytes().await {
                        if bytes.len() >= min_size {
                            write_to_boxart_log(&format!("Result: Tinfoil.media Success (ID: {})", id));
                            store_cover_url(&format!("{}::{}", console, game_name), &format!("https://tinfoil.media/ti/{}/800/800", id));
                            if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                                return Ok(data_url);
                            }
                            return Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)));
                        }
                    }
                }
            }
        }
    }

    // === LIBRETRO: Try raw filename first (exact match with region tags) ===
    let raw_libretro_name = game_name.chars().map(|c| if "&*/:<>?\\|".contains(c) { '_' } else { c }).collect::<String>();
    for folder in &libretro_systems {
        let url = format!("https://thumbnails.libretro.com/{}/Named_Boxarts/{}.png", urlencoding::encode(folder), urlencoding::encode(&raw_libretro_name));
        write_to_boxart_log(&format!("Trying Libretro (raw): {}", url));
        if let Ok(resp) = client.get(&url).send().await {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes().await {
                    if bytes.len() >= min_size {
                        write_to_boxart_log(&format!("Result: Libretro Raw Success ({})", raw_libretro_name));
                        store_cover_url(&format!("{}::{}", console, game_name), &url);
                        let _ = std::fs::create_dir_all(&console_covers_dir);
                        if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                            return Ok(data_url);
                        }
                        return Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)));
                    }
                }
            }
        }
    }

    // === LIBRETRO: Try stripped name (remove lang codes + version, keep region) ===
    {
        let stripped = regex_strip_version(&regex_strip_tags(&raw_libretro_name));
        if stripped != raw_libretro_name {
            for folder in &libretro_systems {
                let url = format!("https://thumbnails.libretro.com/{}/Named_Boxarts/{}.png", urlencoding::encode(folder), urlencoding::encode(&stripped));
                write_to_boxart_log(&format!("Trying Libretro (stripped): {}", url));
                if let Ok(resp) = client.get(&url).send().await {
                    if resp.status().is_success() {
                        if let Ok(bytes) = resp.bytes().await {
                            if bytes.len() >= min_size {
                                write_to_boxart_log(&format!("Result: Libretro Stripped Success ({})", stripped));
                                if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                                    return Ok(data_url);
                                }
                                return Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)));
                            }
                        }
                    }
                }
            }
        }
    }

    // 2.9 libretro, tolerant: the ROM's title against libretro's published
    // file list ("Duck Tales" ↔ "DuckTales", "Skate or Die!" ↔ "Skate or Die").
    for folder in &libretro_systems {
        if let Some(file) = libretro_index::find(&client, folder, &game_name).await {
            let url = format!("https://thumbnails.libretro.com/{}/Named_Boxarts/{}.png", urlencoding::encode(folder), urlencoding::encode(&file));
            write_to_boxart_log(&format!("Trying Libretro (approx.): {}", url));
            if let Ok(resp) = client.get(&url).send().await {
                if resp.status().is_success() {
                    if let Ok(bytes) = resp.bytes().await {
                        if bytes.len() >= min_size {
                            push_log("INFO", &format!("Cover libretro (nom approché): '{}' → '{}'", game_name, file));
                            store_cover_url(&format!("{}::{}", console, game_name), &url);
                            if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                                return Ok(data_url);
                            }
                            return Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)));
                        }
                    }
                }
            }
        }
    }

    // 2.95 LaunchBox Games Database: wide coverage, box art of the ROM's
    // region (200 px thumbnails, so after the sources above).
    match launchbox::find_box_url(&client, &game_name, &console).await {
        Ok(Some(url)) => {
            write_to_boxart_log(&format!("Trying LaunchBox: {}", url));
            if let Ok(resp) = client.get(&url).send().await {
                if resp.status().is_success() {
                    if let Ok(bytes) = resp.bytes().await {
                        if bytes.len() >= min_size.min(4096) {
                            push_log("INFO", &format!("Cover LaunchBox trouvée: '{}' ({})", game_name, console));
                            store_cover_url(&format!("{}::{}", console, game_name), &url);
                            if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                                return Ok(data_url);
                            }
                            return Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)));
                        }
                    }
                }
            }
        }
        Ok(None) => write_to_boxart_log("LaunchBox: no confident match"),
        Err(e) => push_log("WARN", &format!("LaunchBox indisponible pour '{}': {}", game_name, e)),
    }

    // 2.97 SteamGridDB, with the user's own key: community 600×900 grids of
    // the game named exactly like the ROM (its search has no console filter),
    // before the looser Wikipedia / GameTDB searches.
    if let Some(url) = steamgriddb::find_cover(&game_name, &console).await {
        write_to_boxart_log(&format!("Trying SteamGridDB: {}", url));
        match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(bytes) = resp.bytes().await {
                    if bytes.len() >= min_size {
                        if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                            push_log("INFO", &format!("Cover SteamGridDB trouvée: '{}' ({})", game_name, console));
                            store_cover_url(&format!("{}::{}", console, game_name), &url);
                            return Ok(data_url);
                        }
                    }
                }
            }
            Ok(resp) => push_log("WARN", &format!("Cover SteamGridDB HTTP {} pour '{}'", resp.status(), game_name)),
            Err(e) => push_log("WARN", &format!("Téléchargement cover SteamGridDB échoué ('{}'): {}", game_name, e)),
        }
    }

    // 3. Try Title Searching FIRST (Libretro / Wikipedia) as requested
    for search_name in &candidates {
        // --- 3.1: Libretro (with region suffix variants) ---
        let libretro_variants = libretro_name_variants(search_name);
        for variant in &libretro_variants {
            for folder in &libretro_systems {
                let url = format!("https://thumbnails.libretro.com/{}/Named_Boxarts/{}.png", urlencoding::encode(folder), urlencoding::encode(variant));
                if let Ok(resp) = client.get(&url).send().await {
                    if resp.status().is_success() {
                        if let Ok(bytes) = resp.bytes().await {
                            if bytes.len() >= min_size {
                                write_to_boxart_log(&format!("Result: Libretro Success ({})", variant));
                                store_cover_url(&format!("{}::{}", console, game_name), &url);
                                if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                                    return Ok(data_url);
                                }
                                return Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)));
                            }
                        }
                    }
                }
            }
        }

        // --- 3.2: Wikipedia ---
        for suffix in &[" video game", " (video game)", ""] {
            let wiki_query = format!("{}{}", search_name, suffix);
            let wiki_url = format!("https://en.wikipedia.org/w/api.php?action=query&list=search&srsearch={}&srlimit=1&format=json", urlencoding::encode(&wiki_query));
            if let Ok(resp) = client.get(&wiki_url).send().await {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    if let Some(search_res) = json["query"]["search"].as_array().and_then(|a| a.get(0)) {
                        let title = search_res["title"].as_str().unwrap_or_default();
                        // Skip Wikipedia series/franchise pages
                        let title_low_w = title.to_lowercase();
                        if title_low_w.contains("series") || title_low_w.contains("franchise") || title_low_w.contains("list of") {
                            write_to_boxart_log(&format!("Wikipedia Skip Series Page: {}", title));
                            continue;
                        }
                        if !wiki_article_is_about(&search_name, title) {
                            write_to_boxart_log(&format!("Wikipedia Skip Unrelated Page: {}", title));
                            continue;
                        }
                        // Get the image
                        let img_query_url = format!("https://en.wikipedia.org/w/api.php?action=query&titles={}&prop=pageimages&format=json&pithumbsize=1000", urlencoding::encode(title));
                        if let Ok(img_resp) = client.get(&img_query_url).send().await {
                            if let Ok(img_json) = img_resp.json::<serde_json::Value>().await {
                                if let Some(pages) = img_json["query"]["pages"].as_object() {
                                    for (_, page) in pages {
                                        if let Some(thumbnail) = page["thumbnail"]["source"].as_str() {
                                            if let Ok(bytes_resp) = client.get(thumbnail).send().await {
                                                if let Ok(bytes) = bytes_resp.bytes().await {
                                                    if bytes.len() >= min_size {
                                                        write_to_boxart_log(&format!("Result: Wikipedia Success ({})", title));
                                                        if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                                                            return Ok(data_url);
                                                        }
                                                        return Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)));
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 3.5 Wikipedia fallback: search article images for "cover"/"box" keywords
    if libretro_systems.is_empty() || console == "Xbox 360" || console == "Xbox" || console == "PlayStation 3" {
        let wiki_search_name = candidates.first().cloned().unwrap_or_else(|| game_name.clone());
        for suffix in &[" (video game)", ""] {
            let wiki_title = format!("{}{}", wiki_search_name, suffix);
            let search_url = format!("https://en.wikipedia.org/w/api.php?action=query&list=search&srsearch={}&srlimit=1&format=json", urlencoding::encode(&wiki_title));
            if let Ok(resp) = client.get(&search_url).send().await {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    if let Some(title) = json["query"]["search"].as_array().and_then(|a| a.get(0)).and_then(|r| r["title"].as_str()) {
                        let images_url = format!("https://en.wikipedia.org/w/api.php?action=query&titles={}&prop=images&format=json", urlencoding::encode(title));
                        if let Ok(img_resp) = client.get(&images_url).send().await {
                            if let Ok(img_json) = img_resp.json::<serde_json::Value>().await {
                                if let Some(pages) = img_json["query"]["pages"].as_object() {
                                    for (_, page) in pages {
                                        if let Some(images) = page["images"].as_array() {
                                            for img in images {
                                                let img_title = img["title"].as_str().unwrap_or_default().to_lowercase();
                                                if img_title.contains("cover") || img_title.contains("box") {
                                                    let file_title = img["title"].as_str().unwrap_or_default();
                                                    let info_url = format!("https://en.wikipedia.org/w/api.php?action=query&titles={}&prop=imageinfo&iiprop=url&format=json", urlencoding::encode(file_title));
                                                    if let Ok(info_resp) = client.get(&info_url).send().await {
                                                        if let Ok(info_json) = info_resp.json::<serde_json::Value>().await {
                                                            if let Some(info_pages) = info_json["query"]["pages"].as_object() {
                                                                for (_, info_page) in info_pages {
                                                                    if let Some(url) = info_page["imageinfo"].as_array().and_then(|a| a.get(0)).and_then(|i| i["url"].as_str()) {
                                                                        if let Ok(img_dl) = client.get(url).send().await {
                                                                            if let Ok(bytes) = img_dl.bytes().await {
                                                                                if bytes.len() >= min_size {
                                                                                    write_to_boxart_log(&format!("Result: Wikipedia Cover Image Success ({})", file_title));
                                                                                    if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                                                                                        return Ok(data_url);
                                                                                    }
                                                                                    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                                                                                    return Ok(format!("data:image/png;base64,{}", b64));
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        break;
                    }
                }
            }
        }
    }

    // 4. Try Title ID Fallback (GameTDB for Wii / Wii U / GameCube; Switch uses Tinfoil above)
    if let Some(id) = extract_title_id(&game_name).or_else(|| resolve_title_id(&game_name)) {
        // Pick the right GameTDB path + file extension per console:
        //   wii       => cover.png            (front face; coverfull is wrap-around, looks off)
        //   wiiu      => coverHQ.jpg          (front face HQ; coverfull is the full jacket)
        //   gamecube  => cover.png
        //   switch    => skipped (Tinfoil already tried above; GameTDB has no Switch)
        let (console_type, path, ext, mime) = if id.starts_with("0100") {
            ("", "", "", "")
        } else if id.len() == 6 || id.len() == 4 {
            // 4-char Wii U disc IDs (WDKE, WDKP) and 6-char Wii/WiiU/GameCube IDs (RSPP01, AMKP01, GLME01).
            match console.as_ref() {
                "GameCube" | "GameCube / Wii" | "GameCube - Wii" if id.starts_with('G') =>
                    ("gamecube", "cover", "png", "image/png"),
                _ if id.starts_with('A') || id.starts_with('B') || id.starts_with('W') =>
                    ("wiiu", "coverHQ", "jpg", "image/jpeg"),
                _ => ("wii", "cover", "png", "image/png"),
            }
        } else if id.starts_with("0005") {
            ("wiiu", "coverHQ", "jpg", "image/jpeg")
        } else {
            ("", "", "", "")
        };

        if !console_type.is_empty() {
            // Region char position: 3 for 6-char disc IDs (RSPP01 → P), 3 for 4-char (WDKE → E).
            let primary_region = match id.chars().nth(3) {
                Some('E') => "US",
                Some('P') => "EN",
                Some('J') => "JA",
                Some('K') => "KO",
                _ => "EN",
            };

            let mut regions = vec![primary_region];
            for r in &["EN", "US", "FR", "DE", "JA", "ES", "IT"] {
                if !regions.contains(r) { regions.push(r); }
            }

            for region in regions {
                let url = format!("https://art.gametdb.com/{}/{}/{}/{}.{}", console_type, path, region, id, ext);
                write_to_boxart_log(&format!("Trying GameTDB: {}", url));
                if let Ok(resp) = client.get(&url).send().await {
                    if resp.status().is_success() {
                        if let Ok(bytes) = resp.bytes().await {
                            if bytes.len() >= min_size {
                                write_to_boxart_log(&format!("Result: GameTDB Success ({}/{})", region, id));
                                store_cover_url(&format!("{}::{}", console, game_name), &url);
                                if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                                    return Ok(data_url);
                                }
                                return Ok(format!("data:{};base64,{}", mime, base64::engine::general_purpose::STANDARD.encode(&bytes)));
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. Libretro Fallback
    for system in &libretro_systems {
        for candidate in &candidates {
            let libretro_name = candidate.chars().map(|c| if "&*/:<>?\\|".contains(c) { '_' } else { c }).collect::<String>();
            if let Some(reason) = check_mismatch(&game_name, &libretro_name) {
                write_to_boxart_log(&format!("Libretro Reject: {} - Reason: {}", libretro_name, reason));
                continue;
            }

            let url = format!("https://thumbnails.libretro.com/{}/Named_Boxarts/{}.png", urlencoding::encode(system), urlencoding::encode(&libretro_name));
            write_to_boxart_log(&format!("Trying Libretro: {}", url));
            if let Ok(resp) = client.get(&url).send().await {
                if resp.status().is_success() {
                    if let Ok(bytes) = resp.bytes().await {
                        if bytes.len() >= min_size {
                            log_event(&url, "SUCCESS", None);
                            write_to_boxart_log("Result: Libretro Success");
                            if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                                return Ok(data_url);
                            }
                            return Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)));
                        } else {
                            write_to_boxart_log(&format!("Libretro Ignored (Too small: {} bytes)", bytes.len()));
                        }
                    }
                }
            }
        }
    }

    // 4. Archive.org Fallback
    let search_name = if !candidates.is_empty() { candidates[0].clone() } else { game_name.clone() };
    let arch_query = format!("title:(\"{}\") AND mediatype:image", search_name);
    let arch_url = format!("https://archive.org/advancedsearch.php?q={}&fl[]=identifier&rows=5&output=json", urlencoding::encode(&arch_query));
    write_to_boxart_log(&format!("Trying Archive.org Search: {}", arch_url));
    if let Ok(resp) = client.get(&arch_url).send().await {
        if let Ok(json) = resp.json::<serde_json::Value>().await {
            if let Some(docs) = json["response"]["docs"].as_array() {
                for doc in docs {
                    if let Some(ia_id) = doc["identifier"].as_str() {
                        let meta_url = format!("https://archive.org/metadata/{}", ia_id);
                        if let Ok(meta_resp) = client.get(&meta_url).send().await {
                            if let Ok(meta_json) = meta_resp.json::<serde_json::Value>().await {
                                if let Some(files) = meta_json["files"].as_array() {
                                    for file in files {
                                        if let Some(fname) = file["name"].as_str() {
                                            let low = fname.to_lowercase();
                                            if (low.ends_with(".png") || low.ends_with(".jpg")) && (low.contains("front") || low.contains("cover") || low.contains("box")) {
                                                if let Some(reason) = check_mismatch(&game_name, &low) {
                                                    write_to_boxart_log(&format!("Archive File Reject: {} - Reason: {}", low, reason));
                                                    continue;
                                                }
                                                if let Some(reason) = check_mismatch(&game_name, &ia_id.to_lowercase()) {
                                                    write_to_boxart_log(&format!("Archive ID Reject: {} - Reason: {}", ia_id, reason));
                                                    continue;
                                                }

                                                let img_url = format!("https://archive.org/download/{}/{}", ia_id, fname);
                                                if let Ok(img_resp) = client.get(&img_url).send().await {
                                                    if let Ok(bytes) = img_resp.bytes().await {
                                                        if bytes.len() >= min_size {
                                                            log_event(&img_url, "SUCCESS", None);
                                                            write_to_boxart_log("Result: Archive.org Success");
                                                            if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                                                                return Ok(data_url);
                                                            }
                                                            return Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)));
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 5. Wikipedia Fallback
    for suffix in &[" video game", " (video game)", ""] {
        let wiki_query = format!("{}{}", search_name, suffix);
        let wiki_url = format!("https://en.wikipedia.org/w/api.php?action=query&list=search&srsearch={}&srlimit=1&format=json", urlencoding::encode(&wiki_query));
        write_to_boxart_log(&format!("Trying Wikipedia Search: {}", wiki_url));
        if let Ok(resp) = client.get(&wiki_url).send().await {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                if let Some(search_res) = json["query"]["search"].as_array().and_then(|a| a.get(0)) {
                    let title = search_res["title"].as_str().unwrap_or_default();
                    // Skip Wikipedia series/franchise pages
                    let title_low_w2 = title.to_lowercase();
                    if title_low_w2.contains("series") || title_low_w2.contains("franchise") || title_low_w2.contains("list of") {
                        write_to_boxart_log(&format!("Wikipedia Skip Series Page: {}", title));
                        continue;
                    }
                    if !wiki_article_is_about(&search_name, title) {
                        write_to_boxart_log(&format!("Wikipedia Skip Unrelated Page: {}", title));
                        continue;
                    }
                    if let Some(reason) = check_mismatch(&game_name, title) {
                        write_to_boxart_log(&format!("Wikipedia Title Reject: {} - Reason: {}", title, reason));
                        continue;
                    }

                    let page_url = format!("https://en.wikipedia.org/w/api.php?action=query&titles={}&prop=pageimages&format=json&pithumbsize=1000", urlencoding::encode(title));
                    if let Ok(page_resp) = client.get(&page_url).send().await {
                        if let Ok(page_json) = page_resp.json::<serde_json::Value>().await {
                            if let Some(pages) = page_json["query"]["pages"].as_object() {
                                for (_, page) in pages {
                                    if let Some(src) = page["thumbnail"]["source"].as_str() {
                                        let low_src = src.to_lowercase();
                                        if low_src.contains("logo") && !low_src.contains("box") {
                                            write_to_boxart_log(&format!("Wikipedia Skip Logo: {}", src));
                                            continue;
                                        }
                                        if let Ok(img_resp) = client.get(src).send().await {
                                            if let Ok(bytes) = img_resp.bytes().await {
                                                if bytes.len() >= min_size {
                                                    log_event(src, "SUCCESS (Wiki)", None);
                                                    write_to_boxart_log("Result: Wikipedia Success");
                                                    if let Some(data_url) = save_cover_as_webp(&bytes, &console_covers_dir, &safe_name) {
                                                        return Ok(data_url);
                                                    }
                                                    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                                                    return Ok(format!("data:image/png;base64,{}", b64));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    write_to_boxart_log("Result: FAILED - All sources exhausted");
    log_event("DONE", "NONE FOUND", None);
    push_log("WARN", &format!("Cover introuvable pour '{}' ({})", game_name, console));
    cover_misses().record(&cover_key(&game_name, &console), std::time::Instant::now());
    Err("No boxart found".to_string())
}

/// Clean a game name for searching (handles scene tags, IDs, etc.)
fn clean_game_name(name: &str) -> String {
    let mut cleaned = name.to_string();
    
    // Remove extensions first
    let extensions = vec![".xiso.iso", ".iso", ".chd", ".rvz", ".wbfs", ".nca", ".nsp", ".nup", ".xci", ".zip", ".7z", ".gz", ".wud", ".wux", ".rpx", ".nes", ".sfc", ".smc", ".gba", ".gbc", ".gb", ".nds", ".n64", ".z64", ".3ds", ".cci", ".cxi", ".cia", ".3dsx", ".app", ".xiso", ".xbe", ".xex"];
    for ext in extensions {
        if cleaned.to_lowercase().ends_with(ext) {
            cleaned = cleaned[..cleaned.len()-ext.len()].to_string();
            break;
        }
    }

    // Use simple replacement to avoid unsupported look-around regex panics
    cleaned = cleaned.replace('.', " ").replace('_', " ");

    // Preserve alphanumeric + spaces, strip brackets/parens content (tags)
    let re_tags = Regex::new(r"\[.*?\]|\(.*?\)").unwrap();
    cleaned = re_tags.replace_all(&cleaned, "").to_string();

    // "Donkey Kong Bananza ROM": the word some dump sites append to the title.
    cleaned = iidb::without_dump_words(&cleaned);

    // Strip catalog number prefix (e.g. "3DS0762 - ", "NDS1234 - ", "0123 - ")
    let re_catalog = Regex::new(r"^[A-Za-z0-9]{2,6}\d{2,5}\s*-\s*").unwrap();
    cleaned = re_catalog.replace(&cleaned, "").to_string();

    // Strip scene group after " - " at the end (e.g. "Pokemon Sword - kaze-nico")
    if let Some(pos) = cleaned.rfind(" - ") {
        let after = &cleaned[pos + 3..];
        if after.split_whitespace().count() <= 3 {
            cleaned = cleaned[..pos].to_string();
        }
    }

    // Strip version patterns like V1.3.2, v1 3 2, V2 0 etc.
    let re_version = Regex::new(r"(?i)\bV\d[\d .]*\d\b|\bV\d+\b").unwrap();
    cleaned = re_version.replace_all(&cleaned, "").to_string();

    // Strip "Incl. N DLCs" / "Incl DLC" / "+ 2 DLC" patterns as a whole before keyword strip
    let re_incl_dlc = Regex::new(r"(?i)\b(incl\.?\s*\d*\s*dlcs?|with\s+\d*\s*dlcs?|\+\s*\d*\s*dlcs?|all\s+dlcs?)\b").unwrap();
    cleaned = re_incl_dlc.replace_all(&cleaned, "").to_string();

    // Strip common scene keywords and region/format tags
    let scene_keywords = vec![
        "PROPER", "REPACK", "NSW", "MULTi", "READNFO", "INTERNAL", "D0WNLOAD",
        "BigBlueBox", "Kaze-Nico", "kaze-nico", "Update", "DLC", "DLCs", "Patch",
        "Collection", "nsw2u", "NKA", "NC", "NT",
        "decrypted", "encrypted", "trimmed", "undub",
        "Eur", "USA", "EUR", "JPN", "World",
        "SuperXCi", "SuperNSP", "XCI", "NSP", "NSZ",
    ];
    for kw in scene_keywords {
        let re = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(kw))).unwrap();
        cleaned = re.replace_all(&cleaned, "").to_string();
    }


    // Final cleanup
    cleaned = cleaned
        .replace('é', "e").replace('è', "e").replace('ê', "e").replace('ë', "e")
        .replace('à', "a").replace('â', "a").replace('ô', "o")
        .replace('û', "u").replace('ï', "i").replace('î', "i").replace('ç', "c");
    
    while cleaned.contains("  ") {
        cleaned = cleaned.replace("  ", " ");
    }
    
    cleaned.trim().to_string()
}

/// Extract a Title ID from a string (e.g. "[01007EF...")
/// Resilient against truncation, spaces, and formatting junk.
pub(crate) fn extract_title_id(name: &str) -> Option<String> {
    // 1. "Dirty" Bracket extraction
    if let Some(start) = name.find('[') {
        let content = if let Some(end) = name[start..].find(']') {
            &name[start + 1..start + end]
        } else {
            &name[start + 1..] // Handle missing closing bracket
        };

        // Strip ALL non-hex characters
        let mut id = content.chars()
            .filter(|c| c.is_ascii_hexdigit())
            .collect::<String>()
            .to_uppercase();

        if id.len() >= 8 {
            // Pad to 16 if it looks like Switch (0100...) or WiiU (0005...)
            if id.starts_with("0100") || id.starts_with("0005") {
                while id.len() < 16 { id.push('0'); }
                if id.len() > 16 { id.truncate(16); }
            }
            return Some(id);
        }
    }

    // 2. Standalone hex search (Fallback)
    let re_id = regex::Regex::new(r"(?i)\b(0100[0-9A-F]{12})\b|\b(00050000[0-9A-F]{8})\b").ok()?;
    if let Some(caps) = re_id.captures(name) {
        if let Some(m) = caps.get(1) { return Some(m.as_str().to_uppercase()); }
        if let Some(m) = caps.get(2) { return Some(m.as_str().to_uppercase()); }
    }

    None
}

/// Resolve a title ID from game name using a hardcoded lookup table
/// for popular games that often lack IDs in their filenames.
pub(crate) fn resolve_title_id(name: &str) -> Option<String> {
    let cleaned = clean_game_name(name).to_lowercase();
    
    // Known Switch title IDs for games commonly missing IDs in filenames
    let known_ids: Vec<(&[&str], &str)> = vec![
        // Zelda
        (&["zelda", "echoes of wisdom"], "01008CF01BAAC000"),
        (&["zelda", "tears of the kingdom"], "0100F2C0115B6000"),
        (&["zelda", "breath of the wild"], "01007EF00011E000"),
        (&["zelda", "links awakening"], "01006BB00C6F0000"),
        // Mario & Luigi
        (&["mario", "luigi", "brothership"], "01006D0017F7A000"),
        // 1-2-Switch
        (&["1-2-switch"], "01000320000CC000"),
        (&["1 2 switch"], "01000320000CC000"),
        (&["12switch"], "01000320000CC000"),
        // Tomodachi Life
        (&["tomodachi", "life"], "010051F0207B2000"),
        // Other popular titles often without IDs
        (&["mario", "odyssey"], "0100000000010000"),
        (&["mario kart 8"], "0100152000022000"),
        (&["splatoon 3"], "0100C2500FC20000"),
        (&["animal crossing", "new horizons"], "01006F8002326000"),
        (&["pokemon", "sword"], "0100ABF008968000"),
        (&["pokemon", "shield"], "01008DB008C2C000"),
        (&["pokemon", "scarlet"], "0100A3D008C5C000"),
        (&["pokemon", "violet"], "01008F6008C5E000"),
        (&["pokemon", "brilliant diamond"], "0100000011D90000"),
        (&["pokemon", "shining pearl"], "010018E011D92000"),
        (&["pokemon", "lets go pikachu"], "010003F003A34000"),
        (&["pokemon", "lets go eevee"], "0100187003A36000"),
        (&["pokemon legends", "arceus"], "01001F5010DFA000"),
        (&["pokemon legends", "za"], "0100F43008C44000"),
        (&["pokemon mystery dungeon"], "01003D200BAA2000"),
        (&["pokemon snap"], "0100F4300BF2C000"),
        (&["super smash bros"], "01006A800016E000"),
        (&["nintendo switch sports"], "0100D2F00D5C0000"),
        (&["mario party jamboree"], "0100965017338000"),
        (&["princess peach", "showtime"], "01007A3009184000"),
        (&["sonic", "shadow generations"], "01005EA01C0FC000"),
        (&["super mario 3d world"], "010028600EBDA000"),
        (&["super mario bros", "wonder"], "010015100B514000"),
        (&["pikmin 4"], "0100B7C00933A000"),
        (&["mario strikers"], "010019401051C000"),
        (&["mario tennis aces"], "0100BDE00862A000"),
        (&["luigi mansion 2"], "010048701995E000"),
        (&["luigi mansion 3"], "0100DCA0064A6000"),
        (&["donkey kong country returns"], "01009D901BC56000"),
        (&["donkey kong country tropical"], "0100C1F0051B6000"),
        (&["lego horizon"], "010073C01AF34000"),
        (&["watermelon game"], "0100800015926000"),
        (&["suika game"], "0100800015926000"),
        (&["celeste"], "01002B30028F6000"),
        (&["forager"], "01001D200BCC4000"),
        (&["dragon quest builders 2"], "010042000A986000"),
        (&["dragon quest builders"], "010008900705C000"),
        (&["tomb raider", "remastered"], "010024601BB16000"),
        (&["super mario rpg"], "0100BC0018138000"),
        (&["mario vs donkey kong"], "0100B99019412000"),
        (&["pixark"], "0100CC700B2B4000"),
        // Switch — extra entries for common filenames
        (&["1.2.switch"], "01000320000CC000"),
        (&["tomodachi life living"], "010051F0207B2000"),
        // Wii U HD remasters — GameTDB disc IDs (4-char or 6-char, not 16-hex Title IDs)
        (&["zelda", "wind waker"], "WDKP"),           // Wind Waker HD (EUR; US = WDKE, JP = WDKJ)
        (&["zelda", "twilight princess"], "BCZP01"),  // Twilight Princess HD (EUR)
        (&["mario kart 8"], "AMKP01"),
        (&["super mario 3d world"], "ARDP01"),
        (&["new super mario bros u"], "ARPP01"),
        (&["super mario maker"], "AMAP01"),           // Wii U Super Mario Maker (was incorrectly mapped to Wind Waker)
        // Wii (Redump/nkit family often lacks bracketed IDs)
        (&["wii sports resort"], "RZTP01"),           // Wii Sports Resort (EUR)
        (&["wii sports"], "RSPP01"),                  // Wii Sports (EUR)
        (&["wii party"], "SUPP01"),
        (&["mario kart wii"], "RMCP01"),
        (&["new super mario bros wii"], "SMNP01"),
        (&["luigi mansion", "gamecube"], "GLME01"),
    ];
    
    for (keywords, id) in &known_ids {
        if keywords.iter().all(|kw| cleaned.contains(kw)) {
            write_to_boxart_log(&format!("Resolved title ID: {} -> {}", name, id));
            return Some(id.to_string());
        }
    }
    
    None
}

fn generate_search_candidates(name: &str, console: &str) -> Vec<String> {
    let cleaned = clean_game_name(name);
    if cleaned.is_empty() { return vec![]; }
    
    let mut candidates = vec![cleaned.clone()];

    // Aggressive cleaning for pure title
    let mut pure = cleaned.clone();
    if let Some(pos) = pure.find('(') { pure = pure[..pos].trim().to_string(); }
    if let Some(pos) = pure.find('[') { pure = pure[..pos].trim().to_string(); }
    if let Some(pos) = pure.find(" - ") { pure = pure[..pos].trim().to_string(); }
    
    if !pure.is_empty() && pure != cleaned {
        candidates.push(pure.clone());
    }

    // Language bridge (French to English mapping for common titles like Pokemon)
    let fr_to_en = vec![
        ("Platine", "Platinum"), ("Rouge", "Red"), ("Bleu", "Blue"), ("Jaune", "Yellow"),
        ("Or", "Gold"), ("Argent", "Silver"), ("Cristal", "Crystal"), ("Rubis", "Ruby"),
        ("Saphir", "Sapphire"), ("Emeraude", "Emerald"), ("Diamant", "Diamond"),
        ("Perle", "Pearl"), ("Noir", "Black"), ("Blanc", "White"), ("Soleil", "Sun"), ("Lune", "Moon"),
        ("Rouge Feu", "FireRed"), ("Vert Feuille", "LeafGreen")
    ];

    // Apply translation to both pure and full cleaned name
    let mut translated = pure.clone();
    let mut translated_full = cleaned.clone();
    let mut matched = false;
    for (fr, en) in &fr_to_en {
        if translated.contains(fr) {
            translated = translated.replace(fr, en);
            matched = true;
        }
        if translated_full.contains(fr) {
            translated_full = translated_full.replace(fr, en);
        }
    }

    // Fix "Pokemon - Version X" → "Pokemon - X Version" (libretro format)
    let version_re = regex::Regex::new(r"(?i)Version (\w+)").unwrap();
    if let Some(caps) = version_re.captures(&translated_full) {
        let color = caps.get(1).unwrap().as_str().to_string();
        let libretro_name = translated_full.replace(&format!("Version {}", color), &format!("{} Version", color));
        candidates.push(libretro_name.clone());
    }

    if matched {
        candidates.push(translated.clone());
        candidates.push(format!("{} (World)", translated));
        candidates.push(format!("{} (USA)", translated));
    }
    if translated_full != cleaned {
        candidates.push(translated_full.clone());
    }

    // Add console name to force the right Wikipedia result
    if !pure.is_empty() {
        candidates.push(format!("{} {}", pure, console));
        if matched {
            candidates.push(format!("{} {}", translated, console));
        }
    }

    // Libretro conversions
    let alt1 = pure.replace(':', " -").replace(" & ", " + ");
    if alt1 != pure { candidates.push(alt1); }

    // Re-add colon if it was missing but might be needed for Wikipedia/Libretro
    if !pure.contains(':') && (pure.contains("Mario") || pure.contains("Zelda") || pure.contains("Metroid")) {
        // Simple heuristic: add colon after the first word or known series names
        let series = ["Mario & Luigi", "The Legend of Zelda", "Super Mario", "Metroid"];
        for s in series {
            if pure.starts_with(s) && pure.len() > s.len() + 1 {
                candidates.push(format!("{}: {}", s, &pure[s.len()..].trim()));
                break;
            }
        }
    }

    // Specific fix for 1.2.Switch
    if pure.contains("1.2.Switch") || pure.contains("1 2 Switch") {
        candidates.push("1-2-Switch".to_string());
        candidates.push("1-2-Switch (video game)".to_string());
    }

    // Exact libretro filenames for games that are hard to match automatically
    let lower_pure = pure.to_lowercase();
    let exact_libretro: Vec<&str> = if lower_pure.contains("zelda") && lower_pure.contains("twilight") {
        vec!["Legend of Zelda, The - Twilight Princess HD (USA) (En,Fr,Es) (Rev 2)"]
    } else if lower_pure.contains("zelda") && lower_pure.contains("wind waker") {
        vec!["Legend of Zelda, The - The Wind Waker HD (USA, Asia) (En,Fr,Es)"]
    } else if lower_pure.contains("zelda") && lower_pure.contains("breath") {
        vec!["Legend of Zelda, The - Breath of the Wild (USA) (En,Fr,Es)"]
    } else if lower_pure.contains("mario kart 8") {
        vec!["Mario Kart 8 (USA) (En,Fr,Es)"]
    } else if lower_pure.contains("splatoon") && !lower_pure.contains("2") {
        vec!["Splatoon (USA) (En,Fr,Es)"]
    } else if lower_pure.contains("super mario 3d world") {
        vec!["Super Mario 3D World (USA) (En,Fr,Es)"]
    } else if lower_pure.contains("smash") && lower_pure.contains("wii u") {
        vec!["Super Smash Bros. for Wii U (USA) (En,Fr,Es)"]
    } else if lower_pure.contains("bayonetta 2") {
        vec!["Bayonetta 2 (USA) (En,Fr,Es)"]
    } else if lower_pure.contains("donkey kong") && lower_pure.contains("tropical") {
        vec!["Donkey Kong Country - Tropical Freeze (USA) (En,Fr,Es)"]
    } else if lower_pure.contains("pikmin 3") {
        vec!["Pikmin 3 (USA) (En,Fr,Es)"]
    } else if lower_pure.contains("xenoblade") && lower_pure.contains("x") {
        vec!["Xenoblade Chronicles X (USA) (En,Fr,Es)"]
    } else if lower_pure.contains("new super mario bros") && console == "Wii U" {
        vec!["New Super Mario Bros. U (USA) (En,Fr,Es)"]
    } else if lower_pure.contains("ducktales") {
        vec!["DuckTales - Remastered (USA)"]
    } else {
        vec![]
    };
    for name in exact_libretro {
        candidates.insert(0, name.to_string());
    }

    // Tomodachi Life (handles truncated "Living th..." filenames)
    if pure.to_lowercase().contains("tomodachi") {
        candidates.push("Tomodachi Life Living the Dream".to_string());
        candidates.push("Tomodachi Life: Living the Dream".to_string());
        candidates.push("Tomodachi Life".to_string());
    }

    // French-to-English full game name mapping (especially 3DS titles)
    let fr_game_map: Vec<(&str, Vec<&str>)> = vec![
        ("pokemon soleil", vec!["Pokemon Sun (Europe) (En,Ja,Fr,De,Es,It,Zh,Ko)", "Pokemon Sun"]),
        ("pokemon lune", vec!["Pokemon Moon (Europe) (En,Ja,Fr,De,Es,It,Zh,Ko)", "Pokemon Moon"]),
        ("pokemon ultra soleil", vec!["Pokemon Ultra Sun (Europe) (En,Ja,Fr,De,Es,It,Zh,Ko)", "Pokemon Ultra Sun"]),
        ("pokemon ultra lune", vec!["Pokemon Ultra Moon (Europe) (En,Ja,Fr,De,Es,It,Zh,Ko)", "Pokemon Ultra Moon"]),
        ("pokemon x", vec!["Pokemon X (Europe) (En,Ja,Fr,De,Es,It,Ko)", "Pokemon X"]),
        ("pokemon y", vec!["Pokemon Y (Europe) (En,Ja,Fr,De,Es,It,Ko)", "Pokemon Y"]),
        ("pokemon saphir alpha", vec!["Pokemon Alpha Sapphire (Europe) (En,Ja,Fr,De,Es,It,Ko)", "Pokemon Alpha Sapphire"]),
        ("pokemon rubis omega", vec!["Pokemon Omega Ruby (Europe) (En,Ja,Fr,De,Es,It,Ko)", "Pokemon Omega Ruby"]),
        ("pokemon donjon mystere", vec!["Pokemon Super Mystery Dungeon (Europe) (En,Fr,De,Es,It)", "Pokemon Super Mystery Dungeon"]),
        ("pokemon super donjon mystere", vec!["Pokemon Super Mystery Dungeon (Europe) (En,Fr,De,Es,It)", "Pokemon Super Mystery Dungeon"]),
        ("yo kai watch 1", vec!["Yo-Kai Watch (Europe) (En,Fr,De,Es,It)", "Yo-Kai Watch", "Yo-kai Watch"]),
        ("yo kai watch 2 bouffis", vec!["Yo-Kai Watch 2 - Fleshy Souls (Europe) (En,Fr,De,Es,It,Nl)", "Yo-Kai Watch 2 - Fleshy Souls"]),
        ("yo kai watch 2 espris", vec!["Yo-Kai Watch 2 - Bony Spirits (Europe) (En,Fr,De,Es,It,Nl)", "Yo-Kai Watch 2 - Bony Spirits"]),
        ("yo kai watch 2 spectres", vec!["Yo-Kai Watch 2 - Psychic Specters (Europe) (En,Fr,De,Es,It,Nl,Ru)", "Yo-Kai Watch 2 - Psychic Specters"]),
        ("zelda link beetween", vec!["Legend of Zelda, The - A Link Between Worlds (USA) (En,Fr,Es)", "The Legend of Zelda - A Link Between Worlds"]),
        ("zelda link between", vec!["Legend of Zelda, The - A Link Between Worlds (USA) (En,Fr,Es)", "The Legend of Zelda - A Link Between Worlds"]),
        ("zelda ocarina", vec!["Legend of Zelda, The - Ocarina of Time 3D (USA) (En,Fr,Es)", "The Legend of Zelda - Ocarina of Time 3D"]),
        ("zelda majora", vec!["Legend of Zelda, The - Majora's Mask 3D (USA) (En,Fr,Es)", "The Legend of Zelda - Majora's Mask 3D"]),
        ("pac man party 3d", vec!["Pac-Man Party 3D (Europe) (En,Fr,De,Es,It)", "Pac-Man Party 3D"]),
        ("pac man et l'aventure des fantomes", vec!["Pac-Man and the Ghostly Adventures (Europe) (En,Fr,De,Es,It)", "Pac-Man and the Ghostly Adventures"]),
        ("pac man et l'aventure de", vec!["Pac-Man and the Ghostly Adventures (Europe) (En,Fr,De,Es,It)", "Pac-Man and the Ghostly Adventures"]),
        ("sonic", vec!["Sonic Generations (Europe) (En,Fr,De,Es,It)", "Sonic Lost World (Europe) (En,Fr,De,Es,It)"]),
        ("mario kart 7", vec!["Mario Kart 7 (Europe) (En,Fr,De,Es,It,Nl,Pt,Ru)", "Mario Kart 7 (USA) (En,Fr,Es)", "Mario Kart 7"]),
    ];
    for (fr_name, en_names) in &fr_game_map {
        if lower_pure.contains(fr_name) || lower_pure == *fr_name {
            for en in en_names {
                candidates.insert(0, en.to_string());
            }
            break;
        }
    }

    // Split composite titles on " & " or " and " (e.g. "Wii Sports & Wii Sports Resort")
    let split_pattern = regex::Regex::new(r"(?i) & | and ").unwrap();
    for chunk in split_pattern.split(&pure) {
        let trimmed = chunk.trim();
        if !trimmed.is_empty() && trimmed.len() > 3 && trimmed != pure {
            candidates.push(trimmed.to_string());
        }
    }

    // Title case fallback for all-lowercase names ("zelda wind waker" -> "Zelda Wind Waker")
    if !pure.is_empty() && pure.chars().all(|c| !c.is_uppercase()) {
        let titled: String = pure.split_whitespace()
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        if titled != pure {
            candidates.push(titled.clone());
            // Add franchise-prefixed variants that Wikipedia/Libretro expect
            if titled.contains("Zelda") && !titled.starts_with("The Legend") {
                candidates.push(format!("The Legend of Zelda - {}", titled.replace("Zelda ", "")));
                // Wii U titles have "HD" suffix in libretro
                if console == "Wii U" {
                    candidates.push(format!("The Legend of Zelda - {} HD", titled.replace("Zelda ", "")));
                    candidates.push(format!("The Legend of Zelda - The {} HD", titled.replace("Zelda ", "")));
                }
            }
        }
    }

    // Wii U: many games have "HD" in libretro name
    if console == "Wii U" {
        let base_for_hd = candidates.clone();
        for c in &base_for_hd {
            if !c.contains("HD") && !c.contains("(") {
                candidates.push(format!("{} HD", c));
            }
        }
    }

    // Deduplicate and return
    let mut seen = std::collections::HashSet::new();
    candidates.retain(|c| seen.insert(c.clone()));
    candidates
}

/// Expand a single candidate into variants with region suffixes for libretro
fn libretro_name_variants(name: &str) -> Vec<String> {
    let regions = ["(USA)", "(USA, Europe)", "(Europe)", "(World)"];
    let mut variants = vec![name.to_string()];

    let has_region = name.contains("(USA") || name.contains("(Europe") || name.contains("(World") || name.contains("(Japan");

    // Add region suffixes if not already present
    if !has_region {
        for region in &regions {
            variants.push(format!("{} {}", name, region));
        }
    }

    // "The X - Y" → "X, The - Y" inversion (libretro convention)
    if name.starts_with("The ") {
        let rest = &name[4..];
        let inverted = if let Some(dash_pos) = rest.find(" - ") {
            format!("{}, The - {}", &rest[..dash_pos], &rest[dash_pos + 3..])
        } else {
            format!("{}, The", rest)
        };
        variants.push(inverted.clone());
        if !has_region {
            for region in &regions {
                variants.push(format!("{} {}", inverted, region));
            }
        }
    }

    variants
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RomStoreEntry {
    pub id: String,
    pub name: String,
    pub console: String,
    pub region: String,
    pub size: String,
    pub file_name: String,
    pub download_url: String,
    pub ia_id: Option<String>,
    pub thumbnail_url: Option<String>,
}

/* ============================
   RetroGameSets.fr Integration
   ============================ */

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RgsConstructeurInfo {
    pub id: String,
    pub nom: String,
    pub icon: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RgsConsoleInfo {
    pub id: String,
    pub nom: String,
    pub image: String,
    pub constructeur_id: String,
    pub nb_liens: u32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RgsLien {
    pub id: String,
    pub url: String,
    pub nb_fichiers: String,
    pub taille: String,
    pub mot_de_passe: Option<String>,
    pub createur: String,
    pub informations: Option<String>,
    pub dossier: Option<String>,
    pub is_signaled: String,
    pub date_creation: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RgsFile {
    pub nom: String,
    pub taille: String,
    pub url: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RgsSearchResult {
    pub id: String,
    #[serde(rename = "titre")]
    pub nom: String,
    #[serde(rename = "type")]
    pub type_result: String,
    pub constructeur_nom: Option<String>,
    pub image: Option<String>,
    pub lien_id: Option<String>,
    pub url: Option<String>,
}

fn sanitize_filename(name: &str) -> String {
    let mut s = name.to_string();
    let invalid_chars = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    for &c in &invalid_chars {
        s = s.replace(c, "");
    }
    s.trim().trim_matches(|c: char| c == '.').to_string()
}

fn get_ia_collection(console: &str) -> Option<&'static str> {
    match console {
        "NES" => Some("nintendo-nes-usa-redump"),
        "Super Nintendo" => Some("nintendo-super-nintendo-usa-redump"),
        "Nintendo 64" => Some("nintendo-n64-usa-redump"),
        "Game Boy Advance" => Some("nintendo-game-boy-advance-usa-redump"),
        "Nintendo DS" => Some("nintendo-ds-usa-redump"),
        "GameCube / Wii" => Some("nintendo-wii-usa-redump"),
        "Wii U" => Some("nintendo-wii-u-usa-redump"),
        "Nintendo Switch" => Some("nintendo-switch-roms-collection-v2"),
        "Virtual Boy" => Some("nintendo-virtual-boy-usa-redump"),
        "PlayStation 1" => Some("sony-playstation-usa-redump"),
        "PlayStation 2" => Some("sony-playstation-2-usa-redump"),
        "PlayStation 3" => Some("sony-playstation-3-psn-r-set-1"),
        "PlayStation Portable" => Some("sony-playstation-portable-usa-redump"),
        "Dreamcast" => Some("sega-dreamcast-usa-redump"),
        "Mega Drive" => Some("sega-mega-drive-genesis-usa-redump"),
        "Master System" => Some("sega-master-system-mark-iii-usa-redump"),
        "Saturn" => Some("sega-saturn-usa-redump"),
        "Game Gear" => Some("sega-game-gear-usa-redump"),
        "Xbox" => Some("microsoft-xbox-usa-redump"),
        "Neo-Geo" => Some("snk-neo-geo-aes-usa-redump"),
        "PC Engine" => Some("nec-pc-engine-turbografx-16-usa-redump"),
        "Atari 2600" => Some("atari-2600-usa-redump"),
        _ => None,
    }
}

#[allow(dead_code)]
fn console_to_folder(console: &str) -> &str {
    match console {
        "NES" => "NES",
        "Super Nintendo" => "SNES",
        "Nintendo 64" => "N64",
        "Game Boy Advance" => "GBA",
        "Nintendo DS" => "NDS",
        "GameCube / Wii" => "GameCube",
        "Wii U" => "WiiU",
        "Nintendo Switch" => "Switch",
        "Virtual Boy" => "VirtualBoy",
        "PlayStation 1" => "PS1",
        "PlayStation 2" => "PS2",
        "PlayStation 3" => "PS3",
        "PlayStation Portable" => "PSP",
        "Dreamcast" => "Dreamcast",
        "Mega Drive" => "MegaDrive",
        "Master System" => "MasterSystem",
        "Saturn" => "Saturn",
        "Game Gear" => "GameGear",
        "Xbox" => "Xbox",
        "Arcade" => "Arcade",
        "Neo-Geo" => "NeoGeo",
        "PC Engine" => "PCEngine",
        "Atari 2600" => "Atari2600",
        "WonderSwan" => "WonderSwan",
        "DOS / Win 3.x" => "DOS",
        _ => "Other",
    }
}

fn get_rom_catalog() -> Vec<RomStoreEntry> {
    vec![
        RomStoreEntry { 
            id: "smb-nes".to_string(), 
            name: "Super Mario Bros.".to_string(), 
            console: "NES".to_string(), 
            region: "USA".to_string(), 
            size: "40 KB".to_string(), 
            file_name: "Super Mario Bros. (USA).nes".to_string(), 
            download_url: "https://archive.org/download/nes-roms-collection/Super%20Mario%20Bros.%20%28USA%29.nes".to_string(), 
            ia_id: None,
            thumbnail_url: None 
        },
        RomStoreEntry { 
            id: "smw-snes".to_string(), 
            name: "Super Mario World".to_string(), 
            console: "Super Nintendo".to_string(), 
            region: "USA".to_string(), 
            size: "512 KB".to_string(), 
            file_name: "Super Mario World (USA).sfc".to_string(), 
            download_url: "https://archive.org/download/snes-roms-collection/Super%20Mario%20World%20%28USA%29.sfc".to_string(), 
            ia_id: None,
            thumbnail_url: None 
        },
    ]
}

#[allow(dead_code)]
fn detect_console_from_title(title: &str) -> Option<String> {
    let t = title.to_lowercase();
    if t.contains("wii u") || t.contains("(wiiu)") || t.contains("wii-u") { return Some("Wii U".to_string()); }
    if t.contains("nintendo switch") || t.contains("(switch)") || t.contains(" nx ") { return Some("Nintendo Switch".to_string()); }
    if t.contains("playstation 3") || t.contains("ps3") { return Some("PlayStation 3".to_string()); }
    if t.contains("playstation 2") || t.contains("ps2") { return Some("PlayStation 2".to_string()); }
    if t.contains("playstation 1") || t.contains(" ps1 ") || t.contains("psx") { return Some("PlayStation 1".to_string()); }
    if t.contains("nintendo 64") || t.contains("n64") || t.ends_with(" 64") || t.contains(" 64 ") { return Some("Nintendo 64".to_string()); }
    if t.contains("nes") || t.contains("nintendo entertainment system") { return Some("NES".to_string()); }
    if t.contains("snes") || t.contains("super nintendo") { return Some("Super Nintendo".to_string()); }
    if t.contains("game boy advance") || t.contains("gba") { return Some("Game Boy Advance".to_string()); }
    if t.contains("game boy color") || t.contains("gbc") { return Some("Game Boy Color".to_string()); }
    if t.contains("game boy") || t.contains(" gb ") && !t.contains("gba") { return Some("Game Boy".to_string()); }
    if t.contains("gamegear") || t.contains("game gear") { return Some("Game Gear".to_string()); }
    if t.contains("nintendo ds") || t.contains("nds") || t.contains(" ds") { return Some("Nintendo DS".to_string()); }
    if t.contains("psp") || t.contains("playstation portable") { return Some("PlayStation Portable".to_string()); }
    if t.contains("dreamcast") || t.contains("dc") { return Some("Dreamcast".to_string()); }
    if t.contains("mega drive") || t.contains("genesis") || t.contains("megadrive") { return Some("Sega Genesis".to_string()); }
    if t.contains("saturn") { return Some("Saturn".to_string()); }
    if t.contains("gamecube") || (t.contains("wii") && !t.contains("wii u")) { return Some("GameCube / Wii".to_string()); }
    None
}

#[tauri::command]
async fn search_rom_store(query: String, console_filter: Option<String>) -> Result<Vec<RomStoreEntry>, String> {
    push_log("INFO", &format!("Store: recherche '{}' (filtre: {:?})", query, console_filter));
    let mut results = Vec::new();
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0")
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;

    let (q, sort_param, final_console) = if let Some(console) = console_filter {
        if let Some(collection) = get_ia_collection(&console) {
            if query.is_empty() {
                (format!("collection:({})", collection), "&sort[]=downloads%20desc", console)
            } else {
                let clean_query = query.replace("&", " ").replace(":", " ").replace("-", " ").replace("+", " ");
                let words: Vec<&str> = clean_query.split_whitespace().collect();
                let title_clause = words.iter().map(|w| format!("title:({})", w)).collect::<Vec<_>>().join(" AND ");
                (format!("collection:({}) AND ({})", collection, title_clause), "", console)
            }
        } else {
            return Err(format!("Unknown console: {}", console));
        }
    } else {
        if query.is_empty() {
            ("mediatype:software AND (subject:rom OR subject:redump OR subject:no-intro) AND (subject:nintendo OR subject:sony OR subject:sega) AND downloads:[1000 TO *] AND NOT title:(part OR bios OR set OR merged OR pack OR collection OR bundle OR \"rom pack\" OR \"rom set\" OR roms OR \"iso set\" OR \"romset\")".to_string(), "&sort[]=downloads%20desc", "Multiple".to_string())
        } else {
            let clean_q = query.replace("&", " ").replace(":", " ").replace("+", " ");
            let words: Vec<&str> = clean_q.split_whitespace().collect();
            let title_clause = words.iter().map(|w| format!("title:({})", w)).collect::<Vec<_>>().join(" AND ");
            (format!("mediatype:software AND {} AND NOT title:(pack OR bundle OR collection OR romset OR roms)", title_clause), "&sort[]=downloads%20desc", "Mixed".to_string())
        }
    };
    
    let url = format!(
        "https://archive.org/advancedsearch.php?q={}&fl[]=identifier,title,description,collection,subject&rows=150{}&output=json",
        urlencoding::encode(&q),
        sort_param
    );
    
    let response = client.get(&url).send().await.map_err(|e| e.to_string())?;
    if !response.status().is_success() { return Err(format!("Archive.org API error: {}", response.status())); }
    
    let json: serde_json::Value = response.json().await.map_err(|e| e.to_string())?;
    
    if let Some(docs) = json["response"]["docs"].as_array() {
        for doc in docs {
            let title = doc["title"].as_str().unwrap_or("Unknown").to_string();
            let entry_console = if final_console == "Mixed" || final_console == "Multiple" {
                let collection_str = doc["collection"].as_array().and_then(|a| a.first()).and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
                let subject_str = doc["subject"].as_array()
                    .map(|a| a.iter().map(|v| v.as_str().unwrap_or("")).collect::<Vec<_>>().join(" "))
                    .unwrap_or_else(|| doc["subject"].as_str().unwrap_or("").to_string())
                    .to_lowercase();
                let combined_meta = format!("{} {}", collection_str, subject_str);
                match combined_meta.as_str() {
                    c if c.contains("nes") && !c.contains("snes") => "NES".to_string(),
                    c if c.contains("snes") || c.contains("super-nintendo") => "Super Nintendo".to_string(),
                    c if c.contains("n64") => "Nintendo 64".to_string(),
                    c if c.contains("game-boy-advance") || c.contains("gba") => "Game Boy Advance".to_string(),
                    c if c.contains("gbc") || c.contains("game-boy-color") => "Game Boy Color".to_string(),
                    c if c.contains("gb") || c.contains("game-boy") => "Game Boy".to_string(),
                    c if c.contains("playstation-2") || c.contains("ps2") => "PlayStation 2".to_string(),
                    c if c.contains("playstation-3") || c.contains("ps3") => "PlayStation 3".to_string(),
                    c if c.contains("portable") || c.contains("psp") => "PlayStation Portable".to_string(),
                    c if c.contains("playstation") && !c.contains("2") && !c.contains("portable") => "PlayStation 1".to_string(),
                    c if c.contains("nintendo-ds") || c.contains("-ds") => "Nintendo DS".to_string(),
                    c if c.contains("wii") && !c.contains("wii-u") => "GameCube / Wii".to_string(),
                    c if (c.contains("megadrive") || c.contains("genesis")) && !c.contains("dreamcast") => "Sega Genesis".to_string(),
                    _ => final_console.clone()
                }
            } else {
                final_console.clone()
            };

            let entry_id = doc["identifier"].as_str().unwrap_or("").to_string();
            let thumb = format!("https://archive.org/services/img/{}?&height=320", entry_id);
            
            results.push(RomStoreEntry {
                id: entry_id.clone(),
                name: title,
                console: entry_console,
                region: "World".to_string(), 
                size: "Varies".to_string(),
                file_name: "".to_string(), 
                download_url: "".to_string(), 
                ia_id: Some(entry_id.clone()),
                thumbnail_url: Some(thumb),
            });
        }
    }
    
    if results.is_empty() && query.is_empty() { results = get_rom_catalog(); }
    Ok(results)
}

#[tauri::command]
fn get_featured_games() -> Vec<RomStoreEntry> {
    vec![
        RomStoreEntry {
            id: "loz-oot".to_string(),
            name: "The Legend of Zelda: Ocarina of Time".to_string(),
            console: "Nintendo 64".to_string(),
            region: "World".to_string(),
            size: "32 MB".to_string(),
            file_name: "".to_string(),
            download_url: "".to_string(),
            ia_id: Some("legend-of-zelda-ocarina-of-time".to_string()),
            thumbnail_url: Some("https://thumbnails.libretro.com/Nintendo%20-%20Nintendo%2064/Named_Boxarts/Legend%20of%20Zelda%2C%20The%20-%20Ocarina%20of%20Time%20(USA).png".to_string()),
        },
        RomStoreEntry {
            id: "sm64".to_string(),
            name: "Super Mario 64".to_string(),
            console: "Nintendo 64".to_string(),
            region: "World".to_string(),
            size: "8 MB".to_string(),
            file_name: "".to_string(),
            download_url: "".to_string(),
            ia_id: Some("super-mario-64-cartridge-rom-z64-file".to_string()),
            thumbnail_url: Some("https://thumbnails.libretro.com/Nintendo%20-%20Nintendo%2064/Named_Boxarts/Super%20Mario%2064%20(USA).png".to_string()),
        },
        RomStoreEntry {
            id: "sonic-adv".to_string(),
            name: "Sonic Adventure".to_string(),
            console: "Dreamcast".to_string(),
            region: "World".to_string(),
            size: "1 GB".to_string(),
            file_name: "".to_string(),
            download_url: "".to_string(),
            ia_id: Some("chd_dc_smpl".to_string()),
            thumbnail_url: Some("https://thumbnails.libretro.com/Sega%20-%20Dreamcast/Named_Boxarts/Sonic%20Adventure%20(USA).png".to_string()),
        },
        RomStoreEntry {
            id: "m-kart-wii".to_string(),
            name: "Mario Kart Wii".to_string(),
            console: "Wii".to_string(),
            region: "World".to_string(),
            size: "4.3 GB".to_string(),
            file_name: "".to_string(),
            download_url: "".to_string(),
            ia_id: Some("mario-kart-wii_20200604".to_string()),
            thumbnail_url: Some("https://thumbnails.libretro.com/Nintendo%20-%20Wii/Named_Boxarts/Mario%20Kart%20Wii%20(USA).png".to_string()),
        },
        RomStoreEntry {
            id: "pkmn-em".to_string(),
            name: "Pokemon Emerald Version".to_string(),
            console: "Game Boy Advance".to_string(),
            region: "World".to_string(),
            size: "16 MB".to_string(),
            file_name: "".to_string(),
            download_url: "".to_string(),
            ia_id: Some("pokemon-emerald-version".to_string()),
            thumbnail_url: Some("https://thumbnails.libretro.com/Nintendo%20-%20Game%20Boy%20Advance/Named_Boxarts/Pokemon%20-%20Emerald%20Version%20(USA%2C%20Europe).png".to_string()),
        },
        RomStoreEntry {
            id: "halo-ce".to_string(),
            name: "Halo: Combat Evolved".to_string(),
            console: "Xbox".to_string(),
            region: "World".to_string(),
            size: "3.5 GB".to_string(),
            file_name: "".to_string(),
            download_url: "".to_string(),
            ia_id: Some("halo-combat-evolved".to_string()),
            thumbnail_url: Some("https://thumbnails.libretro.com/Microsoft%20-%20Xbox/Named_Boxarts/Halo%20-%20Combat%20Evolved%20(USA).png".to_string()),
        },
        RomStoreEntry {
            id: "gta-sa".to_string(),
            name: "Grand Theft Auto: San Andreas".to_string(),
            console: "PlayStation 2".to_string(),
            region: "World".to_string(),
            size: "4 GB".to_string(),
            file_name: "".to_string(),
            download_url: "".to_string(),
            ia_id: Some("grand-theft-auto-san-andreas".to_string()),
            thumbnail_url: Some("https://thumbnails.libretro.com/Sony%20-%20PlayStation%202/Named_Boxarts/Grand%20Theft%20Auto%20-%20San%20Andreas%20(USA)%20(v1.03).png".to_string()),
        },
        RomStoreEntry {
            id: "pkmn-plat".to_string(),
            name: "Pokémon Platinum Version".to_string(),
            console: "Nintendo DS".to_string(),
            region: "USA".to_string(),
            size: "128 MB".to_string(),
            file_name: "".to_string(),
            download_url: "".to_string(),
            ia_id: Some("pokemon-platinum-version".to_string()),
            thumbnail_url: Some("https://thumbnails.libretro.com/Nintendo%20-%20Nintendo%20DS/Named_Boxarts/Pokemon%20-%20Platinum%20Version%20(USA)%20(Rev%201).png".to_string()),
        },
        RomStoreEntry {
            id: "metroid-pr".to_string(),
            name: "Metroid Prime".to_string(),
            console: "GameCube".to_string(),
            region: "World".to_string(),
            size: "1.4 GB".to_string(),
            file_name: "".to_string(),
            download_url: "".to_string(),
            ia_id: Some("metroid-prime-usa".to_string()),
            thumbnail_url: Some("https://thumbnails.libretro.com/Nintendo%20-%20GameCube/Named_Boxarts/Metroid%20Prime%20(USA).png".to_string()),
        },
        RomStoreEntry {
            id: "crash-3".to_string(),
            name: "Crash Bandicoot 3: Warped".to_string(),
            console: "PlayStation 1".to_string(),
            region: "World".to_string(),
            size: "500 MB".to_string(),
            file_name: "".to_string(),
            download_url: "".to_string(),
            ia_id: Some("crash-bandicoot-3-warped".to_string()),
            thumbnail_url: Some("https://thumbnails.libretro.com/Sony%20-%20PlayStation/Named_Boxarts/Crash%20Bandicoot%20-%20Warped%20(USA).png".to_string()),
        },
        RomStoreEntry {
            id: "nsmbw".to_string(),
            name: "New Super Mario Bros. Wii".to_string(),
            console: "Wii".to_string(),
            region: "World".to_string(),
            size: "3.5 GB".to_string(),
            file_name: "".to_string(),
            download_url: "".to_string(),
            ia_id: Some("new-super-mario-bros-wii_202112".to_string()),
            thumbnail_url: Some("https://thumbnails.libretro.com/Nintendo%20-%20Wii/Named_Boxarts/New%20Super%20Mario%20Bros.%20Wii%20(USA).png".to_string()),
        }
    ]
}

#[tauri::command]
async fn download_rom(
    app_handle: tauri::AppHandle,
    download_url_arg: String,
    console: String,
    _rom_name: String,
    file_name_arg: String,
    ia_id: Option<String>,
    store_id: Option<String>,
) -> Result<String, String> {
    push_log("INFO", &format!("Download store: {} ({})", _rom_name, console));
    let rom_name = _rom_name.clone();
    let result = download_rom_inner(app_handle, download_url_arg, console, _rom_name, file_name_arg, ia_id, store_id).await;
    match &result {
        Ok(msg) => push_log("INFO", &format!("Download store terminé: {} — {}", rom_name, msg)),
        Err(e) => push_log("ERROR", &format!("Download store échoué: {} — {}", rom_name, e)),
    }
    result
}

async fn download_rom_inner(
    app_handle: tauri::AppHandle,
    download_url_arg: String,
    console: String,
    _rom_name: String,
    file_name_arg: String,
    ia_id: Option<String>,
    store_id: Option<String>,
) -> Result<String, String> {
    let config = get_config();
    let roms_dir = std::path::PathBuf::from(&config.roms_directory);
    let safe_console = console.replace("..", "").replace('/', "").replace('\\', "");
    let dest_dir = roms_dir.join(&safe_console);
    if !dest_dir.starts_with(&roms_dir) {
        return Err("Invalid console directory".to_string());
    }
    if !dest_dir.exists() {
        fs::create_dir_all(&dest_dir).map_err(|e| format!("Failed to create console directory: {}", e))?;
    }

    let mut final_url = download_url_arg;
    let mut final_file_name = safe_file_name(&file_name_arg).unwrap_or_else(|| "game.bin".to_string());
    let final_store_id = store_id.clone();

    // ROM file extensions we care about
    let rom_extensions = [".zip", ".7z", ".iso", ".bin", ".nds", ".gba", ".rvz", ".wbfs", ".chd", ".cue", ".nes", ".sfc", ".smc", ".n64", ".z64", ".gcm", ".nsp", ".xci"];
    
    if let Some(ref id) = ia_id {
        let meta_url = format!("https://archive.org/metadata/{}", id);
        let client = reqwest::Client::builder().user_agent("Mozilla/5.0").build().map_err(|e| e.to_string())?;
        if let Ok(response) = client.get(&meta_url).send().await {
            if let Ok(json) = response.json::<serde_json::Value>().await {
                if let Some(files) = json["files"].as_array() {
                    let mut best_file = None;
                    let mut max_size = 0u64;
                    for file in files {
                        let name = file["name"].as_str().unwrap_or("");
                        let lower_name = name.to_lowercase();
                        let size = file["size"].as_str().unwrap_or("0").parse::<u64>().unwrap_or(0);
                        if rom_extensions.iter().any(|ext| lower_name.ends_with(ext)) {
                            if size >= max_size {
                                max_size = size;
                                best_file = Some(name.to_string());
                            }
                        }
                    }
                    if let Some(ref f) = best_file {
                        let encoded_f = urlencoding::encode(f);
                        final_url = format!("https://archive.org/download/{}/{}", id, encoded_f);
                        // Use the resolved filename if we didn't have one.
                        // Archive.org names can include sub-folders
                        // ("disc/game.iso"): keep only the file name.
                        if final_file_name == "game.bin" {
                            if let Some(name) = safe_file_name(f) {
                                final_file_name = name;
                            }
                        }
                    }
                }
            }
        }
    }
    
    // Bail out if we still have no URL to download from
    if final_url.is_empty() {
        return Err("Download failed: Could not resolve a download URL. The Archive.org item may be unavailable.".to_string());
    }
    
    println!("[Download] ======= Starting download =======");
    println!("[Download] ROM: {} ({})", _rom_name, console);
    // Byte-slicing at 80 panicked when that byte fell inside a multi-byte
    // character (accented game names in the URL).
    println!("[Download] URL: {}", final_url.chars().take(80).collect::<String>());
    println!("[Download] File: {}", final_file_name);
    println!("[Download] IA ID: {:?}", ia_id);
    
    let dest = dest_dir.join(&final_file_name);
    let client_builder = reqwest::Client::builder().user_agent("Mozilla/5.0");
    let client = client_builder.build().map_err(|e| e.to_string())?;
    
    let mut response = client.get(&final_url).send().await.map_err(|e| {
        println!("[Download] HTTP request failed: {}", e);
        e.to_string()
    })?;
    
    let status = response.status();
    println!("[Download] HTTP Status: {}", status);
    
    // Check HTTP status — abort on any non-success response
    if !status.is_success() {
        println!("[Download] ABORTING: Server returned {}", status);
        return Err(format!("Download failed: Server returned HTTP {} for this ROM. The file may have been removed from Archive.org.", status));
    }
    
    let content_length = response.content_length();
    println!("[Download] Content-Length: {:?}", content_length);
    
    // Anti-Stub Guard: Only trigger when we KNOW the size and it's suspiciously small
    if let Some(cl) = content_length {
        if cl > 0 && cl < 1_000_000 && (console == "Wii" || console == "PlayStation 2" || console == "GameCube" || console == "GameCube / Wii") {
            println!("[Download] BLOCKED by Anti-Stub guard: {} bytes", cl);
            return Err(format!("Download failed: The file is too small ({}). This usually means the file is restricted or corrupted on Archive.org.", format_size(cl)));
        }
    }
    
    let known_size = content_length.unwrap_or(0);
    let mut total_size = known_size;
    if total_size == 0 { total_size = 100 * 1024 * 1024; }

    let partial = PartialDownload::new(&dest);
    let mut file = fs::File::create(partial.path())
        .map_err(|e| format!("Cannot create {}: {}", final_file_name, e))?;
    let mut downloaded_bytes = 0u64;
    let mut last_emit = std::time::Instant::now();
    let start_time = std::time::Instant::now();
    let mut throttle_bytes = 0u64;
    let mut throttle_start = std::time::Instant::now();

    use std::io::Write;
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        let chunk: bytes::Bytes = chunk;
        file.write_all(&chunk).map_err(|e| {
            println!("[Download] Write error: {}", e);
            e.to_string()
        })?;
        downloaded_bytes += chunk.len() as u64;

        // Bandwidth throttling
        let bw_limit = BANDWIDTH_LIMIT_KBPS.load(AtomicOrdering::Relaxed);
        if bw_limit > 0 {
            throttle_bytes += chunk.len() as u64;
            let limit_bps = bw_limit * 1024;
            let elapsed = throttle_start.elapsed().as_secs_f64();
            let expected_time = throttle_bytes as f64 / limit_bps as f64;
            if expected_time > elapsed {
                let sleep_ms = ((expected_time - elapsed) * 1000.0) as u64;
                tokio::time::sleep(std::time::Duration::from_millis(sleep_ms)).await;
            }
            if throttle_start.elapsed().as_secs() >= 2 {
                throttle_bytes = 0;
                throttle_start = std::time::Instant::now();
            }
        }

        if last_emit.elapsed().as_millis() >= 400 {
            // With an unknown size, total_size is a 100 MB guess: cap so the
            // bar never shows 250 % on a 250 MB file.
            let progress = (downloaded_bytes as f64 / total_size as f64 * 100.0).min(99.0) as u32;
            let elapsed_sec = start_time.elapsed().as_secs_f64();
            let speed_bps = if elapsed_sec > 0.0 { downloaded_bytes as f64 / elapsed_sec } else { 0.0 };
            let eta = if speed_bps > 0.0 && total_size > downloaded_bytes {
                ((total_size - downloaded_bytes) as f64 / speed_bps) as u64
            } else { 0 };

            let _ = app_handle.emit("rom-download-progress", serde_json::json!({
                "store_id": final_store_id,
                "status": "downloading",
                "progress": progress,
                "downloaded_bytes": downloaded_bytes,
                "total_bytes": total_size,
                "speed_bps": speed_bps as u64,
                "eta": eta
            }));
            last_emit = std::time::Instant::now();
        }
    }
    
    // Close the file handle before post-processing
    file.flush().map_err(|e| e.to_string())?;
    drop(file);
    if known_size > 0 && downloaded_bytes < known_size {
        return Err(format!(
            "Incomplete download ({} / {})",
            format_size(downloaded_bytes),
            format_size(known_size)
        ));
    }
    partial.commit(&dest)?;
    println!("[Download] Download complete: {} bytes saved to {}", downloaded_bytes, dest.display());

    // === ZIP Auto-Extraction ===
    // Check if the downloaded file is actually a ZIP archive
    let is_zip = final_url.to_lowercase().ends_with(".zip")
        || final_file_name.to_lowercase().ends_with(".zip")
        || is_zip_file(&dest);

    let is_7z = final_file_name.to_lowercase().ends_with(".7z")
        || final_url.to_lowercase().ends_with(".7z");

    if is_zip || is_7z {
        let _ = app_handle.emit("rom-download-progress", serde_json::json!({
            "store_id": final_store_id,
            "status": "extracting",
            "progress": 99,
            "message": "Extracting archive..."
        }));
    }

    if is_zip {
        println!("[Download] Detected ZIP archive, extracting...");
        let (zip_path, out_dir) = (dest.clone(), dest_dir.clone());
        let extraction = tokio::task::spawn_blocking(move || extract_rom_zip(&zip_path, &out_dir))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
        match extraction {
            Ok(extracted_files) => {
                println!("[Download] Extracted {} files: {:?}", extracted_files.len(), extracted_files);
                let _ = fs::remove_file(&dest);
                println!("[Download] Deleted ZIP archive: {}", dest.display());
            }
            Err(e) => {
                push_log("WARN", &format!("Extraction ZIP échouée, archive conservée ({}): {}", final_file_name, e));
            }
        }
    } else if is_7z {
        println!("[Download] Detected 7z archive, extracting...");
        // Awaited (it used to be fire-and-forget): the command reported
        // "done" and the frontend reloaded the library before the game was
        // even extracted, so it only showed up after a manual rescan.
        let (archive, out_dir) = (dest.clone(), dest_dir.clone());
        let extraction = tokio::task::spawn_blocking(move || extract_7z(&archive, &out_dir))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
        match extraction {
            Ok(()) => {
                println!("[Download] Extracted 7z successfully: {}", final_file_name);
                let _ = fs::remove_file(&dest);
                let _ = app_handle.emit("import-extract-done", serde_json::json!({
                    "file": final_file_name,
                    "status": "success"
                }));
            }
            Err(e) => {
                push_log("WARN", &format!("Extraction 7z échouée, archive conservée ({}): {}", final_file_name, e));
                let _ = app_handle.emit("import-extract-done", serde_json::json!({
                    "file": final_file_name,
                    "status": "error",
                    "message": e
                }));
            }
        }
    } else {
        println!("[Download] File is not an archive, keeping as-is");
    }
    
    let _ = app_handle.emit("rom-download-progress", serde_json::json!({
        "store_id": final_store_id,
        "status": "done",
        "progress": 100
    }));
    
    println!("[Download] ======= Download finished =======");
    Ok(format!("Downloaded to {}", dest_dir.display()))
}

#[tauri::command]
async fn finalize_rgs_import(
    app_handle: tauri::AppHandle,
    src_path: String,
    console: String,
) -> Result<String, String> {
    push_log("INFO", &format!("Import RGS: {} → console '{}'", src_path, console));
    let config = get_config();
    let roms_dir = std::path::PathBuf::from(&config.roms_directory);
    let roms_root = roms_dir.canonicalize().unwrap_or_else(|_| roms_dir.clone());
    let normalized = normalize_console_folder(&console);
    let dest_dir = roms_dir.join(&normalized);

    if !dest_dir.exists() {
        fs::create_dir_all(&dest_dir).map_err(|e| format!("Failed to create console directory: {}", e))?;
    }

    // Validate dest_dir is within ROMs root (prevent path traversal via console name)
    let dest_dir_canon = dest_dir.canonicalize().unwrap_or_else(|_| dest_dir.clone());
    if !dest_dir_canon.starts_with(&roms_root) {
        return Err("Invalid console path — directory traversal blocked".to_string());
    }

    let src = std::path::PathBuf::from(&src_path);
    if !src.exists() {
        return Err("Source file not found".to_string());
    }

    let file_name = src.file_name()
        .ok_or_else(|| "Invalid source filename".to_string())?
        .to_string_lossy()
        .to_string();

    // Auto-detect console from extension if console is "Mixed" or generic
    let mut final_console = console.clone();
    let lower_file = file_name.to_lowercase();
    
    if console == "Mixed" || console == "Unknown" {
        let catalog = emulators::get_catalog();
        for emu in catalog {
            if emu.supported_extensions.iter().any(|ext| lower_file.ends_with(&ext.to_lowercase())) {
                final_console = emu.console;
                break;
            }
        }
    }

    let normalized_final = normalize_console_folder(&final_console);
    let dest_dir = roms_dir.join(&normalized_final);
    if !dest_dir.exists() {
        fs::create_dir_all(&dest_dir).map_err(|e| format!("Failed to create console directory: {}", e))?;
    }

    let dest = dest_dir.join(&file_name);

    println!("[Import] Moving {} to {} (Console: {} -> {})", src.display(), dest.display(), final_console, normalized_final);
    
    // Try to move directly (instant if on same drive)
    if let Err(_) = fs::rename(&src, &dest) {
        // Fallback to copy then delete if move fails (cross-device)
        fs::copy(&src, &dest).map_err(|e| format!("Failed to copy file: {}", e))?;
        let _ = fs::remove_file(&src);
    }

    // Archive Auto-Extraction
    let is_zip = lower_file.ends_with(".zip") || is_zip_file(&dest);
    let is_7z = lower_file.ends_with(".7z");

    if is_zip {
        println!("[Import] Detected ZIP archive, extracting...");
        match extract_rom_zip(&dest, &dest_dir) {
            Ok(extracted_files) => {
                println!("[Import] Extracted {} files", extracted_files.len());
                let _ = fs::remove_file(&dest);
            }
            Err(e) => {
                println!("[Import] ZIP extraction failed: {} — keeping raw file", e);
            }
        }
    } else if is_7z {
        let size_mb = fs::metadata(&dest).map(|m| m.len() / 1_048_576).unwrap_or(0);
        println!("[Import] Detected 7z archive ({} MB), extracting in background...", size_mb);
        let dest_clone = dest.clone();
        let dest_dir_clone = dest_dir.clone();
        let handle = app_handle.clone();
        let file_name_clone = file_name.clone();
        // Fire-and-forget: extract in background, notify frontend when done
        tokio::task::spawn_blocking(move || {
            use tauri::Emitter;
            let result = extract_7z(&dest_clone, &dest_dir_clone);
            match result {
                Ok(()) => {
                    println!("[Import] Extracted 7z successfully: {}", file_name_clone);
                    let _ = fs::remove_file(&dest_clone);
                    let _ = handle.emit("import-extract-done", serde_json::json!({
                        "file": file_name_clone,
                        "status": "success"
                    }));
                }
                Err(e) => {
                    println!("[Import] 7z extraction failed: {} — keeping raw file", e);
                    let _ = handle.emit("import-extract-done", serde_json::json!({
                        "file": file_name_clone,
                        "status": "error",
                        "message": e
                    }));
                }
            }
        });
        return Ok(format!("Extracting {} ({} MB) in background — you'll be notified when done", file_name, size_mb));
    }

    push_log("INFO", &format!("Import RGS terminé: {} → dossier {}", file_name, final_console));
    Ok(format!("Imported successfully to {} folder", final_console))
}

/// Check the file's magic bytes to see if it's a ZIP
fn is_zip_file(path: &std::path::Path) -> bool {
    if let Ok(mut f) = fs::File::open(path) {
        let mut buf = [0u8; 4];
        use std::io::Read;
        if f.read_exact(&mut buf).is_ok() {
            return &buf == b"PK\x03\x04";
        }
    }
    false
}

/// Extract a ZIP archive, returning the list of extracted file names
fn extract_rom_zip(zip_path: &std::path::Path, dest_dir: &std::path::Path) -> Result<Vec<String>, String> {
    let file = fs::File::open(zip_path).map_err(|e| format!("Cannot open zip: {}", e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Invalid zip: {}", e))?;
    
    let mut extracted = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;

        // Use enclosed_name() to prevent path traversal (Zip Slip)
        let safe_path = match entry.enclosed_name() {
            Some(p) => p.to_path_buf(),
            None => continue,
        };
        let name = safe_path.to_string_lossy().to_string();

        // Skip directories and macOS resource forks
        if entry.is_dir() || name.starts_with("__MACOSX") || name.starts_with(".") {
            continue;
        }

        // Extract to the destination directory (flatten — no subdirectories)
        let file_name = safe_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| name.clone());
        
        let out_path = dest_dir.join(&file_name);
        println!("[Extract] {} -> {}", name, out_path.display());
        
        let mut out_file = fs::File::create(&out_path).map_err(|e| format!("Cannot create {}: {}", file_name, e))?;
        std::io::copy(&mut entry, &mut out_file).map_err(|e| format!("Extract failed for {}: {}", file_name, e))?;
        extracted.push(file_name);
    }
    
    Ok(extracted)
}

fn format_size(bytes: u64) -> String {
    if bytes == 0 { return "0 B".to_string(); }
    let k = 1024u64;
    let sizes = ["B", "KB", "MB", "GB", "TB"];
    let i = (bytes as f64).log(k as f64).floor() as usize;
    if i >= sizes.len() { return format!("{} bytes", bytes); }
    format!("{:.2} {}", bytes as f64 / k.pow(i as u32) as f64, sizes[i])
}

#[tauri::command]
fn get_store_consoles() -> Vec<String> {
    vec![
        "NES", "Super Nintendo", "Nintendo 64", "Game Boy Advance", "Nintendo DS",
        "GameCube / Wii", "Wii U", "Nintendo Switch", "PlayStation 1", "PlayStation 2",
        "PlayStation 3", "PlayStation Portable", "Dreamcast", "Mega Drive", "Master System",
        "Saturn", "Xbox", "Neo-Geo", "PC Engine", "Atari 2600"
    ].into_iter().map(|s| s.to_string()).collect()
}

// ============================
// RetroGameSets.fr Commands
// ============================

#[tauri::command]
fn get_rgs_constructeurs() -> Vec<RgsConstructeurInfo> {
    vec![
        RgsConstructeurInfo { id: "6".into(), nom: "Nintendo".into(), icon: "🍄".into() },
        RgsConstructeurInfo { id: "9".into(), nom: "Sony".into(), icon: "🎮".into() },
        RgsConstructeurInfo { id: "7".into(), nom: "Sega".into(), icon: "🔵".into() },
        RgsConstructeurInfo { id: "4".into(), nom: "Microsoft".into(), icon: "❎".into() },
        RgsConstructeurInfo { id: "8".into(), nom: "SNK".into(), icon: "🅰️".into() },
        RgsConstructeurInfo { id: "2".into(), nom: "Atari".into(), icon: "🟤".into() },
        RgsConstructeurInfo { id: "5".into(), nom: "NEC".into(), icon: "🔶".into() },
        RgsConstructeurInfo { id: "1".into(), nom: "Arcade".into(), icon: "🕹️".into() },
        RgsConstructeurInfo { id: "12".into(), nom: "Commodore".into(), icon: "💾".into() },
        RgsConstructeurInfo { id: "10".into(), nom: "Panasonic".into(), icon: "📀".into() },
    ]
}

#[tauri::command]
async fn get_rgs_consoles(constructeur_id: String) -> Result<Vec<RgsConsoleInfo>, String> {
    let what = format!("fabricant {}", constructeur_id);
    push_log("INFO", &format!("RetroGameSets: consoles: {}", what));
    let result = get_rgs_consoles_inner(constructeur_id).await;
    match &result {
        Ok(v) => push_log("INFO", &format!("RetroGameSets: consoles: {} → {}", what, format!("{} console(s)", v.len()))),
        Err(e) => push_log("ERROR", &format!("RetroGameSets: consoles: {} → échec: {}", what, e)),
    }
    result
}

async fn get_rgs_consoles_inner(constructeur_id: String) -> Result<Vec<RgsConsoleInfo>, String> {
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0")
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let url = format!("https://www.retrogamesets.fr/get_constructeurs.php?id={}", constructeur_id);
    let response = client.get(&url).send().await.map_err(|e| e.to_string())?;
    
    if !response.status().is_success() {
        return Err(format!("RGS API error: {}", response.status()));
    }
    
    let json: serde_json::Value = response.json().await.map_err(|e| e.to_string())?;
    
    let mut consoles = Vec::new();
    if let Some(console_arr) = json["consoles"].as_array() {
        for c in console_arr {
            let nb = c["nb_liens"].as_u64()
                .or_else(|| c["nb_liens"].as_str().and_then(|s| s.parse::<u64>().ok()))
                .unwrap_or(0) as u32;
            
            // Only include consoles that have at least 1 link
            if nb == 0 { continue; }
            
            consoles.push(RgsConsoleInfo {
                id: c["id"].as_str().unwrap_or("").to_string(),
                nom: c["nom"].as_str().unwrap_or("").to_string(),
                image: c["image"].as_str().unwrap_or("").to_string(),
                constructeur_id: constructeur_id.clone(),
                nb_liens: nb,
            });
        }
    }
    
    Ok(consoles)
}

#[tauri::command]
async fn get_rgs_liens(console_id: String) -> Result<Vec<RgsLien>, String> {
    let what = format!("console {}", console_id);
    push_log("INFO", &format!("RetroGameSets: liens: {}", what));
    let result = get_rgs_liens_inner(console_id).await;
    match &result {
        Ok(v) => push_log("INFO", &format!("RetroGameSets: liens: {} → {}", what, format!("{} lien(s)", v.len()))),
        Err(e) => push_log("ERROR", &format!("RetroGameSets: liens: {} → échec: {}", what, e)),
    }
    result
}

async fn get_rgs_liens_inner(console_id: String) -> Result<Vec<RgsLien>, String> {
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0")
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let url = format!("https://www.retrogamesets.fr/get_liens.php?id={}", console_id);
    let response = client.get(&url).send().await.map_err(|e| e.to_string())?;
    
    if !response.status().is_success() {
        return Err(format!("RGS API error: {}", response.status()));
    }
    
    let json: serde_json::Value = response.json().await.map_err(|e| e.to_string())?;
    
    let mut liens = Vec::new();
    if let Some(arr) = json.as_array() {
        for l in arr {
            let is_signaled = l["is_signaled"].as_str().unwrap_or("0").to_string();
            // Skip reported/dead links
            if is_signaled == "1" { continue; }
            
            let url_str = l["url"].as_str().unwrap_or("").to_string();
            if url_str.is_empty() || !url_str.starts_with("http") { continue; }
            
            liens.push(RgsLien {
                id: l["id"].as_str().unwrap_or("").to_string(),
                url: url_str,
                nb_fichiers: l["nb_fichiers"].as_str().unwrap_or("0").to_string(),
                taille: l["taille"].as_str().unwrap_or("Inconnu").to_string(),
                mot_de_passe: l["mot_de_passe"].as_str().map(|s| s.to_string()),
                createur: l["createur"].as_str().unwrap_or("Anonyme").to_string(),
                informations: l["informations"].as_str().map(|s| s.to_string()),
                dossier: l["dossier"].as_str().map(|s| s.to_string()),
                is_signaled,
                date_creation: l["date_creation"].as_str().map(|s| s.to_string()),
            });
        }
    }
    
    Ok(liens)
}

#[tauri::command]
async fn search_rgs(query: String) -> Result<Vec<RgsSearchResult>, String> {
    push_log("INFO", &format!("Recherche RGS: '{}'", query));
    if query.len() < 2 {
        return Ok(vec![]);
    }
    
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0")
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let url = format!("https://www.retrogamesets.fr/recherche_ajax.php?query={}", urlencoding::encode(&query));
    let response = client.get(&url).send().await.map_err(|e| e.to_string())?;
    
    if !response.status().is_success() {
        return Err(format!("RGS search error: {}", response.status()));
    }
    
    let json: Vec<RgsSearchResult> = response.json().await.map_err(|e| e.to_string())?;
    Ok(json)
}

#[tauri::command]
async fn scrape_1fichier_dir(url: String) -> Result<Vec<RgsFile>, String> {
    push_log("INFO", &format!("Scrape dossier 1fichier: {}", url));
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0")
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;

    // Ensure the AF cookie is set to avoid reloads/redirects
    // AF cookie = 1fichier adult-filter consent flag (not auth/session)
    let response = client.get(&url)
        .header("Cookie", "AF=3186111")
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let html = response.text().await.map_err(|e| e.to_string())?;
    
    use scraper::{Html, Selector};
    let document = Html::parse_document(&html);
    
    // 1fichier folders list filenames in table rows. 
    // Filenames are in <td> with class alg file-obj
    // Size is the next <td>
    let row_selector = Selector::parse("tr").map_err(|_| "Invalid row selector")?;
    let file_cell_selector = Selector::parse("td.file-obj").map_err(|_| "Invalid cell selector")?;
    let size_cell_selector = Selector::parse("td:not(.file-obj)").map_err(|_| "Invalid size selector")?;

    let mut files = Vec::new();
    
    for row in document.select(&row_selector) {
        if let Some(file_cell) = row.select(&file_cell_selector).next() {
            if let Some(link) = file_cell.select(&Selector::parse("a").unwrap()).next() {
                let name = link.text().collect::<Vec<_>>().join("");
                let mut url = link.value().attr("href").unwrap_or("").to_string();
                if url.starts_with("/") {
                    url = format!("https://1fichier.com{}", url);
                }
                
                // Get size (it's the next td)
                let mut size = String::from("Unknown");
                let mut next_cells = row.select(&size_cell_selector);
                if let Some(size_cell) = next_cells.next() {
                    size = size_cell.text().collect::<Vec<_>>().join("").trim().to_string();
                }
                
                if !url.is_empty() && !name.is_empty() {
                    files.push(RgsFile { nom: name, taille: size, url });
                }
            }
        }
    }
    
    Ok(files)
}

#[tauri::command]
async fn resolve_1fichier_names(
    app_handle: tauri::AppHandle,
    urls: Vec<String>,
    collection_name: String,
) -> Result<Vec<(String, String)>, String> {
    push_log("INFO", &format!("Résolution des noms 1fichier: {} URLs (collection: {})", urls.len(), collection_name));
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("Client error: {}", e))?;

    let mut results: Vec<(String, String)> = Vec::new();
    let total = urls.len();
    let batch_size = 5;

    for chunk_start in (0..total).step_by(batch_size) {
        let chunk_end = (chunk_start + batch_size).min(total);
        let chunk = &urls[chunk_start..chunk_end];

        let futures: Vec<_> = chunk.iter().map(|url| {
            let c = client.clone();
            let u = url.clone();
            async move {
                let name = match c.get(&u)
                    .header("Cookie", "AF=3186111")
                    .send()
                    .await
                {
                    Ok(resp) => {
                        if let Ok(html) = resp.text().await {
                            extract_1fichier_filename(&html)
                                .unwrap_or_else(|| u.split('?').last().unwrap_or("unknown").to_string())
                        } else {
                            u.split('?').last().unwrap_or("unknown").to_string()
                        }
                    }
                    Err(e) => {
                        push_log("WARN", &format!("Échec résolution nom pour {}: {}", u, e));
                        u.split('?').last().unwrap_or("unknown").to_string()
                    }
                };
                (u, name)
            }
        }).collect();

        let batch_results = futures::future::join_all(futures).await;
        results.extend(batch_results.clone());

        let _ = app_handle.emit("resolve-names-batch", serde_json::json!({
            "collection": collection_name,
            "batch": batch_results.iter().map(|(u, n)| serde_json::json!({"url": u, "name": n})).collect::<Vec<_>>(),
            "done": chunk_end,
            "total": total
        }));

        if chunk_end < total {
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        }
    }

    push_log("INFO", &format!("Résolution terminée: {}/{} noms récupérés", results.iter().filter(|(_, n)| n.contains('.')).count(), total));
    Ok(results)
}

fn extract_1fichier_filename(html: &str) -> Option<String> {
    use scraper::{Html, Selector};
    let doc = Html::parse_document(html);

    // Method 1: filename in the page title or header
    // 1fichier shows filename in various places
    if let Ok(sel) = Selector::parse("td.normal") {
        for el in doc.select(&sel) {
            let text = el.text().collect::<Vec<_>>().join("");
            let text = text.trim().to_string();
            if text.contains('.') && text.len() > 3 && !text.contains("http") {
                return Some(text);
            }
        }
    }

    // Method 2: the filename appears in a specific div
    if let Ok(sel) = Selector::parse(".dlname, .name, #filename") {
        for el in doc.select(&sel) {
            let text = el.text().collect::<Vec<_>>().join("").trim().to_string();
            if !text.is_empty() && text.contains('.') {
                return Some(text);
            }
        }
    }

    // Method 3: look in the page content for file-like patterns
    let re = regex::Regex::new(r"(?i)([A-Za-z0-9\[\]\(\)\s\-_.!&']+\.(zip|7z|rar|iso|nsp|xci|wux|wud|rpx|wbfs|rvz|chd|nds|gba|nes|sfc|n64|z64|bin|cue|pbp|cso))").unwrap();
    if let Some(m) = re.find(html) {
        let name = m.as_str().trim().to_string();
        if name.len() > 3 && name.len() < 200 {
            return Some(name);
        }
    }

    None
}

#[tauri::command]
async fn download_1fichier(
    app_handle: tauri::AppHandle,
    url: String,
    console: String,
    password: Option<String>,
    queue_id: String,
) -> Result<String, String> {
    use std::io::Write;

    push_log("INFO", &format!("Download 1fichier: {} (console: {}, pwd: {}, queue: {})", url, console, password.is_some(), queue_id));
    let config = get_config();
    let roms_dir = std::path::PathBuf::from(&config.roms_directory);
    let console_folder = normalize_console_folder(&console).replace("..", "").replace('/', "").replace('\\', "");
    let dest_dir = roms_dir.join(&console_folder);
    if !dest_dir.starts_with(&roms_dir) {
        return Err("Invalid console directory".to_string());
    }
    if !dest_dir.exists() {
        fs::create_dir_all(&dest_dir).map_err(|e| format!("Failed to create directory: {}", e))?;
    }

    let emit_progress = |status: &str, progress: u32, msg: &str| {
        let _ = app_handle.emit("1fichier-progress", serde_json::json!({
            "queue_id": queue_id,
            "status": status,
            "progress": progress,
            "message": msg
        }));
    };

    emit_progress("resolving", 0, "Fetching download page...");

    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
        .redirect(reqwest::redirect::Policy::limited(10))
        .connect_timeout(std::time::Duration::from_secs(30))
        .read_timeout(std::time::Duration::from_secs(300))
        .cookie_store(true)
        .build()
        .map_err(|e| format!("Client build error: {}", e))?;

    // Step 1: GET the file page to extract tokens/form data
    let page_resp = client.get(&url)
        .send()
        .await
        .map_err(|e| format!("Failed to load page: {}", e))?;

    if !page_resp.status().is_success() {
        return Err(format!("1fichier returned HTTP {}", page_resp.status()));
    }

    let page_html = page_resp.text().await.map_err(|e| e.to_string())?;

    // Check for errors (file removed, etc.)
    if page_html.contains("not found") || page_html.contains("has been removed") || page_html.contains("fichier n'existe pas") {
        push_log("ERROR", &format!("1fichier: fichier supprimé — {}", url));
        return Err("File has been removed from 1fichier.".to_string());
    }

    // Check for rate-limit on GET page (no countdown = truly blocked)
    let has_countdown = page_html.contains("var ct");
    if !has_countdown {
        if page_html.contains("temporairement limit") || page_html.contains("forte affluence") {
            push_log("WARN", &format!("1fichier: rate limit on GET (no countdown) — browser fallback for {}", url));
            return Err("OPEN_BROWSER".to_string());
        }
    }

    push_log("INFO", &format!("1fichier: GET OK — has_countdown={}, page_len={}", has_countdown, page_html.len()));

    // Extract countdown timer
    let wait_seconds = {
        let re = regex::Regex::new(r"var\s+ct\s*=\s*(\d+)").unwrap();
        re.captures(&page_html)
            .and_then(|c| c[1].parse::<u64>().ok())
            .unwrap_or(0)
    };

    push_log("INFO", &format!("1fichier: countdown = {}s", wait_seconds));

    let form_params: Vec<(String, String)> = {
        let mut params = Vec::new();
        params.push(("dl_no_ssl".to_string(), "on".to_string()));
        if let Some(ref pw) = password {
            params.push(("pass".to_string(), pw.clone()));
        }
        params
    };

    // Quick probe: POST immediately to detect IP rate-limit without wasting 60s
    // - If rate-limited: returns "temporairement limité" → open browser right away
    // - If NOT rate-limited but too early: returns countdown page → wait then POST for real
    if wait_seconds > 0 {
        emit_progress("resolving", 0, "Checking...");
        let probe_resp = client.post(&url)
            .header("Referer", &url)
            .header("Origin", "https://1fichier.com")
            .form(&form_params)
            .send()
            .await
            .map_err(|e| format!("Probe POST failed: {}", e))?;
        let probe_html = probe_resp.text().await.map_err(|e| e.to_string())?;

        if probe_html.contains("temporairement limit") || probe_html.contains("forte affluence") {
            push_log("WARN", &format!("1fichier: IP rate-limited (detected via probe) — opening browser for {}", url));
            return Err("OPEN_BROWSER".to_string());
        }
        push_log("INFO", "1fichier: probe OK — not rate-limited, starting countdown");

        // Fresh GET to reset session timer (probe consumed it)
        let fresh = client.get(&url).send().await.map_err(|e| format!("Fresh GET failed: {}", e))?;
        let _ = fresh.text().await;
    }

    // Wait the countdown with progress bar
    if wait_seconds > 0 {
        emit_progress("resolving", 0, &format!("Waiting {}s...", wait_seconds));
        push_log("INFO", &format!("1fichier: starting {}s countdown", wait_seconds));
        for elapsed in 0..wait_seconds {
            if cancelled_downloads().lock().map(|s| s.contains(&queue_id)).unwrap_or(false) {
                cancelled_downloads().lock().map(|mut s| s.remove(&queue_id)).ok();
                push_log("INFO", &format!("Download cancelled during countdown (queue: {})", queue_id));
                emit_progress("cancelled", 0, "Download cancelled");
                return Err("Download cancelled by user".to_string());
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            let pct = ((elapsed + 1) as f64 / wait_seconds as f64 * 100.0) as u32;
            let remaining = wait_seconds - elapsed - 1;
            emit_progress("resolving", pct, &format!("Waiting {}s...", remaining));
        }
        push_log("INFO", "1fichier: countdown finished, sending POST");
    }

    emit_progress("resolving", 100, "Requesting download link...");

    // Step 2: POST to get download link after countdown
    let post_resp = client.post(&url)
        .header("Referer", &url)
        .header("Origin", "https://1fichier.com")
        .form(&form_params)
        .send()
        .await
        .map_err(|e| format!("POST failed: {}", e))?;

    let post_status = post_resp.status();
    let post_final_url = post_resp.url().to_string();
    push_log("INFO", &format!("1fichier: POST response status={}, final_url={}", post_status, post_final_url));

    // Check if we were redirected directly to a CDN URL
    let final_url = post_resp.url().to_string();
    let redirected_to_cdn = final_url.contains(".1fichier.com/") && final_url != url && !final_url.contains("img.1fichier.com");

    let download_link = if redirected_to_cdn {
        push_log("INFO", &format!("1fichier: redirected directly to CDN: {}", final_url));
        final_url
    } else {

    let post_html = post_resp.text().await.map_err(|e| e.to_string())?;
    push_log("INFO", &format!("1fichier: POST HTML len={}", post_html.len()));

    // Extract direct download link from response
    {
        use scraper::{Html, Selector};
        let doc = Html::parse_document(&post_html);

        // Try: <a class="ok btn-general btn-general-lg" href="...">
        let link_sel = Selector::parse("a.ok").unwrap_or_else(|_| Selector::parse("a").unwrap());
        let mut found_link = None;
        for el in doc.select(&link_sel) {
            if let Some(href) = el.value().attr("href") {
                if href.contains("1fichier.com") && !href.contains("/dir/") && href.starts_with("http") {
                    found_link = Some(href.to_string());
                    break;
                }
            }
        }

        // Fallback: regex for any CDN link
        if found_link.is_none() {
            let re = regex::Regex::new(r#"(https?://[a-z0-9\-]+\.1fichier\.com/[^\s"<>]+)"#).unwrap();
            for m in re.find_iter(&post_html) {
                let candidate = m.as_str();
                if !candidate.contains("img.1fichier.com")
                    && !candidate.ends_with(".css")
                    && !candidate.ends_with(".js")
                    && !candidate.ends_with(".ico")
                    && !candidate.ends_with(".png")
                {
                    found_link = Some(candidate.to_string());
                    break;
                }
            }
        }

        // Fallback 2: detect various failure modes
        if found_link.is_none() {
            // POST returned the countdown page again = server rejected (didn't wait long enough or session issue)
            if post_html.contains("var ct") {
                push_log("WARN", &format!("1fichier: POST returned countdown page again — opening browser for {}", url));
                return Err("OPEN_BROWSER".to_string());
            }
            if post_html.contains("must wait") || post_html.contains("Veuillez patienter") || post_html.contains("You must wait") || post_html.contains("attendre entre chaque") {
                push_log("WARN", "1fichier: must wait between downloads");
                return Err("OPEN_BROWSER".to_string());
            }
            if post_html.contains("temporairement limit") || post_html.contains("forte affluence") {
                push_log("WARN", &format!("1fichier: rate limit après POST — ouverture navigateur pour {}", url));
                return Err("OPEN_BROWSER".to_string());
            }
            // Log the full POST response for debugging
            push_log("ERROR", &format!("1fichier: impossible d'extraire le lien pour {} — HTML len={}, first 300: {}", url, post_html.len(), head_bytes(&post_html, 300)));
            return Err("OPEN_BROWSER".to_string());
        }

        let link = found_link.unwrap();
        push_log("INFO", &format!("1fichier: download link extracted: {}", link));
        link
    }
    };

    emit_progress("downloading", 0, "Starting download...");
    push_log("INFO", &format!("1fichier: starting download from: {}", download_link));

    // Step 3: Download the file
    let dl_resp = client.get(&download_link)
        .send()
        .await
        .map_err(|e| format!("Download request failed: {}", e))?;

    if !dl_resp.status().is_success() {
        return Err(format!("Download failed: HTTP {}", dl_resp.status()));
    }

    // Extract filename from Content-Disposition or URL
    // Header names are untrusted: reduce them to one safe path component.
    let file_name = dl_resp.headers()
        .get("content-disposition")
        .and_then(|h| h.to_str().ok())
        .and_then(filename_from_content_disposition)
        .or_else(|| {
            download_link.split('?').next().unwrap_or("").rsplit('/').next()
                .map(|s| urlencoding::decode(s).map(|d| d.into_owned()).unwrap_or_else(|_| s.to_string()))
                .filter(|s| s.contains('.'))
                .and_then(|s| safe_file_name(&s))
        })
        .unwrap_or_else(|| {
            let short: String = queue_id.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect();
            format!("1fichier_download_{}.bin", short)
        });

    let total_size = dl_resp.content_length().unwrap_or(0);
    let dest_path = dest_dir.join(&file_name);
    let partial = PartialDownload::new(&dest_path);

    let mut file = fs::File::create(partial.path())
        .map_err(|e| format!("Failed to create file: {}", e))?;

    let mut downloaded: u64 = 0;
    let mut last_emit_time = std::time::Instant::now();
    let start_time = std::time::Instant::now();
    let mut stream = dl_resp;

    while let Some(chunk) = stream.chunk().await.map_err(|e| {
        push_log("ERROR", &format!("1fichier: connexion interrompue ({}): {}", file_name, e));
        e.to_string()
    })? {
        // Check for cancellation (the .part file is removed when `partial` drops)
        if cancelled_downloads().lock().map(|s| s.contains(&queue_id)).unwrap_or(false) {
            drop(file);
            cancelled_downloads().lock().map(|mut s| s.remove(&queue_id)).ok();
            push_log("INFO", &format!("Download annulé: {} (queue: {})", file_name, queue_id));
            emit_progress("cancelled", 0, "Download cancelled");
            return Err(DOWNLOAD_CANCELLED.to_string());
        }

        file.write_all(&chunk).map_err(|e| {
            push_log("ERROR", &format!("1fichier: écriture disque impossible ({}): {}", file_name, e));
            e.to_string()
        })?;
        downloaded += chunk.len() as u64;

        // Bandwidth throttling
        let bw_limit = BANDWIDTH_LIMIT_KBPS.load(AtomicOrdering::Relaxed);
        if bw_limit > 0 {
            let elapsed = start_time.elapsed().as_secs_f64();
            let expected = downloaded as f64 / (bw_limit as f64 * 1024.0);
            if expected > elapsed {
                tokio::time::sleep(std::time::Duration::from_millis(((expected - elapsed) * 1000.0) as u64)).await;
            }
        }

        if last_emit_time.elapsed().as_millis() >= 400 {
            let progress = if total_size > 0 {
                (downloaded as f64 / total_size as f64 * 100.0) as u32
            } else {
                50
            };
            let speed = if start_time.elapsed().as_secs_f64() > 0.0 {
                downloaded as f64 / start_time.elapsed().as_secs_f64()
            } else { 0.0 };
            let eta = if speed > 0.0 && total_size > downloaded {
                ((total_size - downloaded) as f64 / speed) as u64
            } else { 0 };

            let _ = app_handle.emit("1fichier-progress", serde_json::json!({
                "queue_id": queue_id,
                "status": "downloading",
                "progress": progress,
                "downloaded_bytes": downloaded,
                "total_bytes": total_size,
                "speed_bps": speed as u64,
                "eta": eta,
                "file_name": file_name,
                "message": format!("{} / {}", format_size(downloaded), if total_size > 0 { format_size(total_size) } else { "?".to_string() })
            }));
            last_emit_time = std::time::Instant::now();
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);
    cancelled_downloads().lock().map(|mut s| s.remove(&queue_id)).ok();

    if total_size > 0 && downloaded < total_size {
        push_log("ERROR", &format!("1fichier: téléchargement incomplet {} ({} / {})", file_name, format_size(downloaded), format_size(total_size)));
        return Err(format!("Incomplete download ({} / {})", format_size(downloaded), format_size(total_size)));
    }
    partial.commit(&dest_path).map_err(|e| {
        push_log("ERROR", &format!("1fichier: {}", e));
        e
    })?;

    // Auto-extract if ZIP/7z
    let lower = file_name.to_lowercase();
    if lower.ends_with(".zip") || lower.ends_with(".7z") {
        emit_progress("extracting", 95, &format!("Extracting: {}", file_name));

        let (archive_path, out_dir, is_zip) = (dest_path.clone(), dest_dir.clone(), lower.ends_with(".zip"));
        let extraction = tokio::task::spawn_blocking(move || -> Result<(), String> {
            if is_zip {
                let zip_file = fs::File::open(&archive_path).map_err(|e| e.to_string())?;
                let mut archive = zip::ZipArchive::new(zip_file).map_err(|e| e.to_string())?;
                for i in 0..archive.len() {
                    let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
                    let Some(safe_name) = entry.enclosed_name() else { continue };
                    let out_path = out_dir.join(safe_name);
                    if entry.is_dir() {
                        fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
                    } else {
                        if let Some(p) = out_path.parent() {
                            fs::create_dir_all(p).map_err(|e| e.to_string())?;
                        }
                        let mut outfile = fs::File::create(&out_path).map_err(|e| e.to_string())?;
                        std::io::copy(&mut entry, &mut outfile).map_err(|e| e.to_string())?;
                    }
                }
                Ok(())
            } else {
                decompress_7z_safely(&archive_path, &out_dir)
            }
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);

        // Only delete the archive once everything was written: previously a
        // failed write (e.g. disk full) was ignored and the archive deleted
        // anyway, losing the game.
        match extraction {
            Ok(()) => { let _ = fs::remove_file(&dest_path); }
            Err(e) => push_log("WARN", &format!("1fichier: extraction échouée, archive conservée ({}): {}", file_name, e)),
        }
    }

    emit_progress("complete", 100, &format!("Done: {}", file_name));
    push_log("INFO", &format!("1fichier download terminé: {} → {} (queue: {})", file_name, dest_dir.display(), queue_id));

    Ok(file_name)
}

#[tauri::command]
fn cancel_download(download_id: String) -> Result<(), String> {
    push_log("INFO", &format!("Annulation demandée pour: {}", download_id));
    cancelled_downloads().lock()
        .map(|mut s| { s.insert(download_id); })
        .map_err(|e| e.to_string())
}

// ============================================================
// ============================================================
// VIMM'S LAIR — individual ROM downloads from vimm.net
// Classic vault, one ROM per game, box art for each entry.
// Downloads happen in the system browser (anti-bot on direct POST).
// ============================================================

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct VimmConsole {
    pub id: String,            // Vimm vault slug (e.g. "NES", "SNES", "GBA")
    pub name: String,          // display name
    pub image: String,         // box/icon URL (vimm's system icon)
    pub manufacturer: String,
    pub target_console: String, // console key used under ROMs/
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct VimmGame {
    pub id: String,            // vault numeric id (e.g. "75294")
    pub name: String,          // game title
    pub region: String,        // "Europe", "USA", "Japan", "World", "-" or multi
    pub version: String,       // "1.0", "1.01"
    pub languages: String,     // language codes joined by space
    pub rating: String,        // "8.5" or "none"
    pub size: String,          // file size e.g. "1.2 GB"
    pub console_name: String,  // console display name from Vimm
    pub box_url: String,       // cover image URL
    pub page_url: String,      // page to open in system browser
}

fn vimm_consoles_catalog() -> Vec<VimmConsole> {
    // (vault_slug, display_name, manufacturer, target_console)
    let entries: &[(&str, &str, &str, &str)] = &[
        ("NES", "NES", "Nintendo", "NES"),
        ("SNES", "Super Nintendo", "Nintendo", "Super Nintendo"),
        ("N64", "Nintendo 64", "Nintendo", "Nintendo 64"),
        ("GB", "Game Boy", "Nintendo", "Game Boy"),
        ("GBC", "Game Boy Color", "Nintendo", "Game Boy Color"),
        ("GBA", "Game Boy Adv", "Nintendo", "Game Boy Advance"),
        ("VB", "Virtual Boy", "Nintendo", "Virtual Boy"),
        ("DS", "Nintendo DS", "Nintendo", "Nintendo DS"),
        ("3DS", "Nintendo 3DS", "Nintendo", "Nintendo 3DS"),
        ("GameCube", "GameCube", "Nintendo", "GameCube"),
        ("Wii", "Wii", "Nintendo", "Wii"),
        ("WiiWare", "WiiWare", "Nintendo", "Wii"),
        ("PS1", "PlayStation", "Sony", "PlayStation 1"),
        ("PS2", "PlayStation 2", "Sony", "PlayStation 2"),
        ("PS3", "PlayStation 3", "Sony", "PlayStation 3"),
        ("PSP", "PSP", "Sony", "PSP"),
        ("Genesis", "Genesis", "Sega", "Mega Drive"),
        ("SegaCD", "Sega CD", "Sega", "Sega CD"),
        ("32X", "Sega 32X", "Sega", "Sega 32X"),
        ("Saturn", "Saturn", "Sega", "Saturn"),
        ("Dreamcast", "Dreamcast", "Sega", "Dreamcast"),
        ("SMS", "Master System", "Sega", "Master System"),
        ("GG", "Game Gear", "Sega", "Game Gear"),
        ("Xbox", "Xbox", "Microsoft", "Xbox"),
        ("Xbox360", "Xbox 360", "Microsoft", "Xbox 360"),
        ("Atari2600", "Atari 2600", "Atari", "Atari 2600"),
        ("Atari5200", "Atari 5200", "Atari", "Atari 5200"),
        ("Atari7800", "Atari 7800", "Atari", "Atari 7800"),
        ("Jaguar", "Jaguar", "Atari", "Jaguar"),
        ("Lynx", "Lynx", "Atari", "Lynx"),
        ("TG16", "TurboGrafx-16", "NEC", "TurboGrafx-16"),
        ("TGCD", "TurboGrafx-CD", "NEC", "TurboGrafx-CD"),
        ("CDi", "CD-i", "Panasonic", "CD-i"),
    ];
    entries.iter().map(|(slug, name, manuf, target)| VimmConsole {
        id: slug.to_string(),
        name: name.to_string(),
        image: format!("https://vimm.net/images/{}.png", slug.to_lowercase()),
        manufacturer: manuf.to_string(),
        target_console: target.to_string(),
    }).collect()
}

#[tauri::command]
fn get_vimm_consoles() -> Result<Vec<VimmConsole>, String> {
    Ok(vimm_consoles_catalog())
}

#[tauri::command]
async fn browse_vimm(console_slug: String, letter: String) -> Result<Vec<VimmGame>, String> {
    let what = format!("{} — lettre {}", console_slug, letter);
    push_log("INFO", &format!("Liste Vimm: {}", what));
    let result = browse_vimm_inner(console_slug, letter).await;
    match &result {
        Ok(v) => push_log("INFO", &format!("Liste Vimm: {} → {}", what, format!("{} jeu(x)", v.len()))),
        Err(e) => push_log("ERROR", &format!("Liste Vimm: {} → échec: {}", what, e)),
    }
    result
}

async fn browse_vimm_inner(console_slug: String, letter: String) -> Result<Vec<VimmGame>, String> {
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;

    // Letter path. "#" means numeric section — vimm uses ?p=list&system=...&section=number
    let url = if letter == "#" {
        format!("https://vimm.net/vault/?p=list&system={}&section=number", console_slug)
    } else {
        format!("https://vimm.net/vault/{}/{}", console_slug, letter)
    };

    let response = client.get(&url).send().await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("Vimm returned HTTP {}", response.status()));
    }
    let html = response.text().await.map_err(|e| e.to_string())?;

    use scraper::{Html, Selector};
    let document = Html::parse_document(&html);

    // Rows live inside <table class="hoverable rounded"><tr>...</tr></table>. Each row has:
    // td[0] = link to /vault/{id} with game title
    // td[1] = region flags (img alt)
    // td[2] = version
    // td[3] = languages
    // td[4] = rating (inside <a>)
    let row_selector = Selector::parse("table.hovertable tr").map_err(|_| "Invalid row selector")?;
    let link_selector = Selector::parse("a").map_err(|_| "Invalid link selector")?;
    let td_selector = Selector::parse("td").map_err(|_| "Invalid td selector")?;
    let img_selector = Selector::parse("img.flag").map_err(|_| "Invalid img selector")?;

    let id_re = Regex::new(r"/vault/(\d+)").map_err(|e| e.to_string())?;

    let mut games = Vec::new();
    for row in document.select(&row_selector) {
        // Find an <a> whose href matches /vault/<numeric-id> that is NOT 999999 and has text
        let game_link = row.select(&link_selector).find(|a| {
            let href = a.value().attr("href").unwrap_or("");
            if let Some(caps) = id_re.captures(href) {
                let id = &caps[1];
                id != "999999" && !a.text().collect::<String>().trim().is_empty()
            } else {
                false
            }
        });
        let Some(link) = game_link else { continue };
        let href = link.value().attr("href").unwrap_or("");
        let Some(caps) = id_re.captures(href) else { continue };
        let id = caps[1].to_string();

        let name_raw = link.text().collect::<Vec<_>>().join("").trim().to_string();
        if name_raw.is_empty() { continue; }

        let tds: Vec<_> = row.select(&td_selector).collect();
        let region = tds.get(1)
            .and_then(|td| td.select(&img_selector).next())
            .and_then(|img| img.value().attr("title"))
            .unwrap_or("-")
            .to_string();
        let version = tds.get(2).map(|td| td.text().collect::<Vec<_>>().join("").trim().to_string()).unwrap_or_default();
        let languages = tds.get(3).map(|td| td.text().collect::<Vec<_>>().join("").trim().to_string()).unwrap_or_default();
        let rating = tds.get(4).map(|td| td.text().collect::<Vec<_>>().join("").trim().to_string()).unwrap_or_default();

        games.push(VimmGame {
            id: id.clone(),
            name: name_raw,
            region,
            version,
            languages,
            rating,
            size: String::new(),
            console_name: String::new(),
            box_url: format!("https://dl.vimm.net/image.php?type=box&id={}", id),
            page_url: format!("https://vimm.net/vault/{}", id),
        });
    }

    Ok(games)
}

#[tauri::command]
async fn search_vimm(query: String, console_slug: Option<String>) -> Result<Vec<VimmGame>, String> {
    let what = format!("'{}' ({})", query, console_slug.as_deref().unwrap_or("toutes consoles"));
    push_log("INFO", &format!("Recherche Vimm: {}", what));
    let result = search_vimm_inner(query, console_slug).await;
    match &result {
        Ok(v) => push_log("INFO", &format!("Recherche Vimm: {} → {}", what, format!("{} jeu(x)", v.len()))),
        Err(e) => push_log("ERROR", &format!("Recherche Vimm: {} → échec: {}", what, e)),
    }
    result
}

/// Runs `rpcs3 --installfw <PS3UPDAT.PUP>`.
fn install_ps3_firmware(rpcs3_exe: &std::path::Path, fw_path: &std::path::Path) -> Result<(), String> {
    let mut cmd = Command::new(rpcs3_exe);
    cmd.arg("--installfw").arg(fw_path);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let out = cmd.output().map_err(|e| format!("lancement de RPCS3 impossible: {}", e))?;
    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(format!("RPCS3 a quitté avec {}: {}", out.status, stderr.trim()))
    }
}

/// Whether a Vimm search answer has results to read: Vimm answers 404 when
/// nothing matches (or the query is too short), which is no game, not a failure.
fn vimm_search_outcome(status: u16) -> Result<bool, String> {
    match status {
        200..=299 => Ok(true),
        404 => Ok(false),
        other => Err(format!("Vimm search HTTP {}", other)),
    }
}

async fn search_vimm_inner(query: String, console_slug: Option<String>) -> Result<Vec<VimmGame>, String> {
    if query.trim().len() < 2 { return Ok(vec![]); }
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;

    let url = if let Some(slug) = console_slug.as_ref().filter(|s| !s.is_empty()) {
        format!("https://vimm.net/vault/?p=list&system={}&q={}", slug, urlencoding::encode(query.trim()))
    } else {
        format!("https://vimm.net/vault/?p=list&q={}", urlencoding::encode(query.trim()))
    };
    let response = client.get(&url).send().await.map_err(|e| e.to_string())?;
    if !vimm_search_outcome(response.status().as_u16())? {
        return Ok(vec![]);
    }
    let html = response.text().await.map_err(|e| e.to_string())?;

    use scraper::{Html, Selector};
    let document = Html::parse_document(&html);
    let row_selector = Selector::parse("table.hovertable tr").map_err(|_| "Invalid row selector")?;
    let link_selector = Selector::parse("a").map_err(|_| "Invalid link selector")?;
    let td_selector = Selector::parse("td").map_err(|_| "Invalid td selector")?;
    let img_selector = Selector::parse("img").map_err(|_| "Invalid img selector")?;
    let id_re = Regex::new(r"/vault/(\d+)").map_err(|e| e.to_string())?;

    let mut games = Vec::new();
    for row in document.select(&row_selector) {
        let game_link = row.select(&link_selector).find(|a| {
            let href = a.value().attr("href").unwrap_or("");
            if let Some(caps) = id_re.captures(href) {
                let id = &caps[1];
                id != "999999" && !a.text().collect::<String>().trim().is_empty()
            } else {
                false
            }
        });
        let Some(link) = game_link else { continue };
        let href = link.value().attr("href").unwrap_or("");
        let Some(caps) = id_re.captures(href) else { continue };
        let id = caps[1].to_string();
        let name = link.text().collect::<Vec<_>>().join("").trim().to_string();
        if name.is_empty() { continue; }

        let tds: Vec<_> = row.select(&td_selector).collect();

        // Scan all columns (skip first = title) to find region (has <img>) and collect text values
        let mut region = String::new();
        let mut console_name = String::new();
        let mut version = String::new();
        let mut other_texts: Vec<String> = Vec::new();

        for (ci, td) in tds.iter().enumerate().skip(1) {
            // Check for flag image (region indicator)
            if let Some(img) = td.select(&img_selector).next() {
                let r = img.value().attr("title")
                    .or_else(|| img.value().attr("alt"))
                    .unwrap_or("")
                    .to_string();
                if !r.is_empty() && region.is_empty() {
                    region = r;
                    continue;
                }
            }
            let text = td.text().collect::<Vec<_>>().join("").trim().to_string();
            if text.is_empty() { continue; }
            // Heuristic: if it looks like a version number (digits and dots only)
            if text.chars().all(|c| c.is_ascii_digit() || c == '.') && version.is_empty() {
                version = text;
            } else if ci == 1 && console_slug.is_none() {
                // First non-title text col in global search is likely the console name
                console_name = text;
            } else {
                other_texts.push(text);
            }
        }
        // If no flag found but we have other_texts, first one might be region text
        if region.is_empty() {
            if let Some(first) = other_texts.first() {
                region = first.clone();
            }
        }

        games.push(VimmGame {
            id: id.clone(),
            name,
            region,
            version,
            languages: String::new(),
            rating: String::new(),
            size: String::new(),
            console_name,
            box_url: format!("https://dl.vimm.net/image.php?type=box&id={}", id),
            page_url: format!("https://vimm.net/vault/{}", id),
        });
    }
    Ok(games)
}

#[tauri::command]
async fn download_vimm_rom(
    app_handle: tauri::AppHandle,
    game_id: String,
    game_name: String,
    console: String,
) -> Result<String, String> {
    push_log("INFO", &format!("Téléchargement: {} ({})", game_name, console));
    if game_id.is_empty() || !game_id.chars().all(|c| c.is_ascii_alphanumeric()) {
        push_log("WARN", &format!("Download Vimm refusé — game_id invalide: {:?}", game_id));
        return Err("Invalid game_id".to_string());
    }
    let Some(_active) = ActiveDownloadGuard::acquire(&game_id) else {
        push_log("WARN", &format!("Download Vimm ignoré — déjà en cours: {} ({})", game_name, game_id));
        return Err("Download already in progress".to_string());
    };
    // Every failure path below used to return silently: the log showed the
    // download starting and then nothing at all. Log the outcome here once.
    let mut result = download_vimm_rom_inner(&app_handle, &game_id, &game_name, &console).await;
    if matches!(&result, Err(e) if e == VIMM_HUMAN_CHECK) {
        // The user passes Vimm's check themselves in a window of the app; we
        // only catch the file they download there. If that window cannot be
        // opened, VIMM_HUMAN_CHECK goes back to the UI, which opens the page
        // in the user's browser instead.
        result = download_vimm_in_window(&app_handle, &game_id, &game_name, &console).await;
    }
    if let Err(e) = &result {
        if e != DOWNLOAD_CANCELLED {
            push_log("ERROR", &format!("Download Vimm échoué: {} ({}) — {}", game_name, game_id, e));
        }
    }
    result
}

const DOWNLOAD_CANCELLED: &str = "Download cancelled by user";

/// Error code returned when Vimm serves its "Checking if you are human"
/// Cloudflare Turnstile page instead of the game page (since 11/2026 for any
/// automated request). We never try to get around it: the user passes it in
/// the Vimm window (`download_vimm_in_window`), or in their browser if that
/// window cannot open.
const VIMM_HUMAN_CHECK: &str = "VIMM_HUMAN_CHECK";

/// Extracts (mediaId, download host) from a Vimm vault page.
fn parse_vimm_game_page(page_html: &str) -> Result<(String, String), String> {
    use scraper::{Html, Selector};
    let doc = Html::parse_document(page_html);
    let media_sel = Selector::parse(r#"input[name="mediaId"]"#).map_err(|_| "selector error")?;
    let Some(mid) = doc.select(&media_sel).next().and_then(|el| el.value().attr("value")) else {
        let turnstile = Selector::parse(r#"#turnstile-form, .cf-turnstile"#).map_err(|_| "selector error")?;
        if doc.select(&turnstile).next().is_some() {
            return Err(VIMM_HUMAN_CHECK.to_string());
        }
        return Err("Could not find mediaId on Vimm page".to_string());
    };
    // Renamed from dl_form to dl-form in 11/2026.
    let form_sel = Selector::parse(r#"form#dl-form, form#dl_form"#).map_err(|_| "selector error")?;
    let host = doc.select(&form_sel).next()
        .and_then(|el| el.value().attr("action"))
        .unwrap_or("//dl3.vimm.net/")
        .trim_start_matches("//")
        .trim_end_matches('/')
        .to_string();
    Ok((mid.to_string(), host))
}

/// The ROMs sub-folder a Vimm download for `console` goes to (created).
fn vimm_dest_dir(console: &str) -> Result<PathBuf, String> {
    let config = get_config();
    let roms_dir = std::path::PathBuf::from(&config.roms_directory);
    let safe_console = console.replace("..", "").replace('/', "").replace('\\', "");
    let dest_dir = roms_dir.join(&safe_console);
    if !dest_dir.starts_with(&roms_dir) {
        return Err("Invalid console directory".to_string());
    }
    if !dest_dir.exists() {
        fs::create_dir_all(&dest_dir).map_err(|e| format!("Failed to create dir: {}", e))?;
    }
    Ok(dest_dir)
}

/// Pages the Vimm download window may show: Vimm, its download servers and
/// Cloudflare's check. Anything else (ads, other sites) is refused.
/// Linux's WebKitGTK also asks for every frame of the page: Cloudflare's
/// check builds its own in `about:blank` / `about:srcdoc` frames (content
/// written by the page itself), and crashes when one of them is refused.
fn vimm_window_allows(url: &tauri::Url) -> bool {
    if url.as_str() == "about:blank" || url.as_str() == "about:srcdoc" {
        return true;
    }
    if url.scheme() != "https" {
        return false;
    }
    match url.host_str() {
        Some(h) => h == "vimm.net" || h.ends_with(".vimm.net") || h == "challenges.cloudflare.com",
        None => false,
    }
}

/// A URL of the Vimm window as the log shows it: without the query (Vimm's
/// download links carry a token), and `about:` pages as they are (their
/// origin reads "null").
fn vimm_log_url(url: &tauri::Url) -> String {
    if url.scheme() == "about" {
        url.as_str().to_string()
    } else {
        format!("{}{}", url.origin().ascii_serialization(), url.path())
    }
}

/// Vimm's download servers (dl2.vimm.net, dl3.vimm.net…): where the
/// Download button leads, and where the file should come from.
fn is_vimm_download_server(url: &tauri::Url) -> bool {
    url.scheme() == "https"
        && url.host_str().map(|h| h.starts_with("dl") && h.ends_with(".vimm.net")).unwrap_or(false)
}

/// How long after reaching Vimm's download server the file may take to start.
const VIMM_NO_FILE_AFTER: std::time::Duration = std::time::Duration::from_secs(15);

/// No file yet, that long after the window reached the download server:
/// Vimm shows a message instead (maintenance of a vault, daily limit…).
fn vimm_sent_no_file(reached_server: Option<std::time::Instant>, started: bool, now: std::time::Instant) -> bool {
    !started && reached_server.map(|t| now.saturating_duration_since(t) >= VIMM_NO_FILE_AFTER).unwrap_or(false)
}

/// Where a file downloaded in the Vimm window is saved: the console's ROMs
/// folder, under the name the browser suggested made safe — never elsewhere.
fn vimm_window_destination(dest_dir: &std::path::Path, suggested: &std::path::Path, game_name: &str, game_id: &str) -> PathBuf {
    let name = suggested.file_name()
        .and_then(|n| n.to_str())
        .and_then(safe_file_name)
        .or_else(|| {
            let base = game_name.replace(|c: char| !c.is_alphanumeric() && c != ' ', "").trim().replace(' ', "_");
            safe_file_name(&format!("{}.zip", base))
        })
        .unwrap_or_else(|| format!("vimm_{}.zip", game_id));
    dest_dir.join(name)
}

/// Bytes written so far for a browser download to `target`: the file itself
/// or the `.crdownload` file Chromium writes next to it until it is done.
fn browser_download_bytes(target: &std::path::Path) -> u64 {
    let mut total = fs::metadata(target).map(|m| m.len()).unwrap_or(0);
    if total == 0 {
        if let Some(dir) = target.parent() {
            if let Ok(entries) = fs::read_dir(dir) {
                total = entries.flatten()
                    .filter(|e| e.file_name().to_string_lossy().ends_with(".crdownload"))
                    .filter_map(|e| e.metadata().ok())
                    .map(|m| m.len())
                    .sum();
            }
        }
    }
    total
}

/// Run in the Vimm window when the game page has loaded: presses the
/// Download button of `#dl-form` (`#dl_form` before 11/2026) once (sessionStorage survives the reloads of
/// that tab). Does nothing on the "are you human" page, which has no form.
const VIMM_AUTO_DOWNLOAD_JS: &str = r#"(() => {
  const form = document.getElementById('dl-form') || document.getElementById('dl_form');
  if (!form) return;
  try { if (sessionStorage.getItem('emuworld_dl')) return; sessionStorage.setItem('emuworld_dl', '1'); } catch (_) {}
  const button = form.querySelector('button[type=submit], input[type=submit]');
  if (button) button.click(); else form.submit();
})();"#;

enum VimmWindowEvent {
    /// The window reached a download server (after the Download button).
    ReachedServer,
    Started(PathBuf),
    /// A pop-up / new tab to a Vimm page: shown in the same window instead.
    OpenHere(tauri::Url),
    Finished(bool, Option<PathBuf>),
    Closed,
}

/// Vimm shows a Cloudflare "are you human" check to the app. Opens the game
/// page in a window of the app: the user passes the check and clicks Vimm's
/// Download button, and the file they download lands in the ROMs folder, then
/// goes through the usual extraction. Nothing is automated on Vimm's side.
async fn download_vimm_in_window(
    app_handle: &tauri::AppHandle,
    game_id: &str,
    game_name: &str,
    console: &str,
) -> Result<String, String> {
    use tauri::webview::{DownloadEvent, NewWindowResponse};
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

    push_log("INFO", &format!("Fenêtre Vimm ouverte pour la vérification: {} ({})", game_name, game_id));
    let dest_dir = vimm_dest_dir(console)?;
    let label = format!("vimm-dl-{}", game_id);
    if let Some(old) = app_handle.get_webview_window(&label) {
        let _ = old.destroy();
    }
    let page: tauri::Url = format!("https://vimm.net/vault/{}", game_id).parse()
        .map_err(|e| format!("url: {}", e))?;

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<VimmWindowEvent>();
    let dl_tx = tx.clone();
    let popup_tx = tx.clone();
    let nav_tx = tx.clone();
    let page_path = format!("/vault/{}", game_id);
    let (dir, name, id) = (dest_dir.clone(), game_name.to_string(), game_id.to_string());
    let window = WebviewWindowBuilder::new(app_handle, &label, WebviewUrl::External(page))
        .title(format!("Vimm's Lair — {}", game_name))
        .inner_size(1000.0, 780.0)
        .center()
        .focused(true)
        .on_navigation(move |url| {
            let ok = vimm_window_allows(url);
            if ok && is_vimm_download_server(url) {
                let _ = nav_tx.send(VimmWindowEvent::ReachedServer);
            }
            // Without the query: Vimm's download links carry a token.
            push_log(if ok { "INFO" } else { "WARN" }, &format!("Fenêtre Vimm: navigation {} → {}", if ok { "acceptée" } else { "refusée" }, vimm_log_url(url)));
            ok
        })
        .on_page_load(move |win, payload| {
            // Once the user has passed the check, Vimm's game page shows its
            // Download form: press it for them (once per window) — only on
            // the page of the game they asked for.
            if payload.event() == tauri::webview::PageLoadEvent::Finished
                && payload.url().path().trim_end_matches('/') == page_path
            {
                let _ = win.eval(VIMM_AUTO_DOWNLOAD_JS);
            }
        })
        .on_new_window(move |url, _| {
            // Vimm's Download button may open a new tab: show it in this
            // window (where downloads are caught) rather than drop it.
            if vimm_window_allows(&url) && url.as_str() != "about:blank" {
                push_log("INFO", &format!("Fenêtre Vimm: pop-up ouverte dans la même fenêtre → {}", url));
                let _ = popup_tx.send(VimmWindowEvent::OpenHere(url));
            } else {
                push_log("WARN", &format!("Fenêtre Vimm: pop-up refusée → {}", url));
            }
            NewWindowResponse::Deny
        })
        .on_download(move |_webview, event| match event {
            DownloadEvent::Requested { url, destination } => {
                if !vimm_window_allows(&url) {
                    push_log("WARN", &format!("Fenêtre Vimm: téléchargement refusé hors de Vimm: {}", url));
                    return false;
                }
                let target = vimm_window_destination(&dir, destination, &name, &id);
                *destination = target.clone();
                let _ = dl_tx.send(VimmWindowEvent::Started(target));
                true
            }
            DownloadEvent::Finished { path, success, .. } => {
                let _ = dl_tx.send(VimmWindowEvent::Finished(success, path));
                true
            }
            #[allow(unreachable_patterns)]
            _ => true,
        })
        .build();
    let window = match window {
        Ok(w) => w,
        Err(e) => {
            push_log("ERROR", &format!("Fenêtre Vimm impossible à ouvrir: {}", e));
            return Err(VIMM_HUMAN_CHECK.to_string());
        }
    };
    let close_tx = tx.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::Destroyed = event {
            let _ = close_tx.send(VimmWindowEvent::Closed);
        }
    });
    drop(tx);

    let emit = |status: &str, downloaded: u64, speed: u64| {
        let progress = (downloaded as f64 / (downloaded + 10_000_000) as f64 * 100.0).min(99.0) as u32;
        let _ = app_handle.emit("vimm-download-progress", serde_json::json!({
            "game_id": game_id,
            "status": status,
            "progress": if status == "downloading" { progress } else { 0 },
            "downloaded_bytes": downloaded,
            "total_bytes": 0,
            "speed_bps": speed,
            "eta": 0
        }));
    };
    emit("human_check", 0, 0);

    let cancelled = || cancelled_downloads().lock().map(|s| s.contains(game_id)).unwrap_or(false);
    let mut target: Option<(PathBuf, std::time::Instant)> = None;
    let mut reached_server: Option<std::time::Instant> = None;
    let mut told_no_file = false;
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(500));
    let dest = loop {
        tokio::select! {
            event = rx.recv() => match event {
                Some(VimmWindowEvent::ReachedServer) => {
                    reached_server.get_or_insert_with(std::time::Instant::now);
                }
                Some(VimmWindowEvent::OpenHere(url)) => {
                    if let Err(e) = window.navigate(url) {
                        push_log("WARN", &format!("Fenêtre Vimm: navigation impossible: {}", e));
                    }
                }
                Some(VimmWindowEvent::Started(p)) => {
                    push_log("INFO", &format!("Fenêtre Vimm: téléchargement lancé → {}", p.display()));
                    target = Some((p, std::time::Instant::now()));
                    // Nothing left to do in it: progress is shown in the Store.
                    let _ = window.hide();
                    emit("downloading", 0, 0);
                }
                Some(VimmWindowEvent::Finished(true, path)) => {
                    let _ = window.destroy();
                    match path.or_else(|| target.as_ref().map(|(p, _)| p.clone())) {
                        Some(p) if p.exists() => break p,
                        _ => return Err("Fichier téléchargé introuvable".to_string()),
                    }
                }
                Some(VimmWindowEvent::Finished(false, _)) => {
                    let _ = window.destroy();
                    if cancelled() {
                        emit("cancelled", 0, 0);
                        return Err(DOWNLOAD_CANCELLED.to_string());
                    }
                    return Err("Le téléchargement depuis Vimm a échoué".to_string());
                }
                Some(VimmWindowEvent::Closed) | None => {
                    push_log("INFO", &format!("Fenêtre Vimm fermée avant la fin: {} ({})", game_name, game_id));
                    emit("cancelled", 0, 0);
                    return Err(DOWNLOAD_CANCELLED.to_string());
                }
            },
            _ = tick.tick() => {
                if !told_no_file && vimm_sent_no_file(reached_server, target.is_some(), std::time::Instant::now()) {
                    // Vimm answered with a page, not a file: keep its window in
                    // front so its message can be read, and say so in the Store.
                    told_no_file = true;
                    push_log("WARN", &format!("Fenêtre Vimm: aucun fichier reçu {} s après le bouton Download pour {} ({}) — message de Vimm dans la fenêtre (maintenance ?)", VIMM_NO_FILE_AFTER.as_secs(), game_name, game_id));
                    let _ = window.show();
                    let _ = window.set_focus();
                    emit("no_file", 0, 0);
                }
                if cancelled() {
                    push_log("INFO", &format!("Download Vimm annulé: {} ({})", game_name, game_id));
                    let _ = window.destroy();
                    emit("cancelled", 0, 0);
                    return Err(DOWNLOAD_CANCELLED.to_string());
                }
                if let Some((p, started)) = &target {
                    let bytes = browser_download_bytes(p);
                    let secs = started.elapsed().as_secs_f64();
                    emit("downloading", bytes, if secs > 0.0 { (bytes as f64 / secs) as u64 } else { 0 });
                }
            }
        }
    };
    finish_vimm_download(app_handle, game_id, &dest, &dest_dir).await
}

async fn download_vimm_rom_inner(
    app_handle: &tauri::AppHandle,
    game_id: &str,
    game_name: &str,
    console: &str,
) -> Result<String, String> {
    let dest_dir = vimm_dest_dir(console)?;

    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
        .redirect(reqwest::redirect::Policy::limited(10))
        .connect_timeout(std::time::Duration::from_secs(30))
        .read_timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| format!("client build: {}", e))?;

    let _ = app_handle.emit("vimm-download-progress", serde_json::json!({
        "game_id": game_id,
        "status": "resolving",
        "progress": 0
    }));

    let page_url = format!("https://vimm.net/vault/{}", game_id);
    let page_resp = client.get(&page_url).send().await.map_err(|e| format!("page fetch: {}", e))?;
    let set_cookie = page_resp.headers().get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or("").to_string())
        .collect::<Vec<_>>()
        .join("; ");
    let page_html = page_resp.text().await.map_err(|e| format!("page read: {}", e))?;

    let (media_id, dl_host) = match parse_vimm_game_page(&page_html) {
        Ok(v) => v,
        Err(e) => {
            if e == VIMM_HUMAN_CHECK {
                push_log("WARN", &format!("Vimm demande une vérification humaine (Cloudflare Turnstile) pour {} — ouverture de la fenêtre Vimm", game_id));
            }
            return Err(e);
        }
    };

    println!("[Vimm] mediaId={} host={} for game {}", media_id, dl_host, game_name);

    let download_url = format!("https://{}/?mediaId={}", dl_host, media_id);
    let mut req = client.get(&download_url)
        .header("Referer", &page_url)
        .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8")
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Sec-Ch-Ua", r#""Not_A Brand";v="8", "Chromium";v="120", "Google Chrome";v="120""#)
        .header("Sec-Ch-Ua-Mobile", "?0")
        .header("Sec-Ch-Ua-Platform", "\"Windows\"")
        .header("Sec-Fetch-Dest", "document")
        .header("Sec-Fetch-Mode", "navigate")
        .header("Sec-Fetch-Site", "cross-site")
        .header("Sec-Fetch-User", "?1");
    if !set_cookie.is_empty() {
        req = req.header("Cookie", &set_cookie);
    }
    let response = req.send().await.map_err(|e| format!("download request: {}", e))?;

    if !response.status().is_success() {
        return Err(format!("Vimm download HTTP {}", response.status()));
    }

    // The old parser split on "filename=" and kept everything after it, so a
    // header carrying both forms (`filename="x.7z"; filename*=UTF-8''x.7z`)
    // produced a name containing `;` and `*` — illegal on Windows, so file
    // creation failed. It also let `..\` from the header escape the folder.
    let file_name = response.headers().get("content-disposition")
        .and_then(|v| v.to_str().ok())
        .and_then(filename_from_content_disposition)
        .or_else(|| {
            let base = game_name.replace(|c: char| !c.is_alphanumeric() && c != ' ', "").trim().replace(' ', "_");
            safe_file_name(&format!("{}.zip", base))
        })
        .unwrap_or_else(|| format!("vimm_{}.zip", game_id));

    let total_size = response.content_length().unwrap_or(0);
    let dest = dest_dir.join(&file_name);
    let partial = PartialDownload::new(&dest);
    let mut file = fs::File::create(partial.path())
        .map_err(|e| format!("Cannot create {}: {}", file_name, e))?;
    let mut downloaded_bytes = 0u64;
    let mut last_emit = std::time::Instant::now();
    let start_time = std::time::Instant::now();
    let mut throttle_bytes = 0u64;
    let mut throttle_start = std::time::Instant::now();

    use std::io::Write;
    let mut stream = response;
    while let Some(chunk) = stream.chunk().await.map_err(|e| format!("Connexion interrompue: {}", e))? {
        // Check for cancellation (the .part file is removed when `partial` drops)
        if cancelled_downloads().lock().map(|s| s.contains(game_id)).unwrap_or(false) {
            drop(file);
            push_log("INFO", &format!("Download Vimm annulé: {} ({})", game_name, game_id));
            let _ = app_handle.emit("vimm-download-progress", serde_json::json!({
                "game_id": game_id,
                "status": "cancelled",
                "progress": 0
            }));
            return Err(DOWNLOAD_CANCELLED.to_string());
        }

        file.write_all(&chunk).map_err(|e| format!("Écriture disque impossible: {}", e))?;
        downloaded_bytes += chunk.len() as u64;

        let bw_limit = BANDWIDTH_LIMIT_KBPS.load(AtomicOrdering::Relaxed);
        if bw_limit > 0 {
            throttle_bytes += chunk.len() as u64;
            let limit_bps = bw_limit * 1024;
            let elapsed = throttle_start.elapsed().as_secs_f64();
            let expected_time = throttle_bytes as f64 / limit_bps as f64;
            if expected_time > elapsed {
                let sleep_ms = ((expected_time - elapsed) * 1000.0) as u64;
                tokio::time::sleep(std::time::Duration::from_millis(sleep_ms)).await;
            }
            if throttle_start.elapsed().as_secs() >= 2 {
                throttle_bytes = 0;
                throttle_start = std::time::Instant::now();
            }
        }

        if last_emit.elapsed().as_millis() >= 400 {
            let effective_total = if total_size > 0 { total_size } else { downloaded_bytes + 10_000_000 };
            let progress = (downloaded_bytes as f64 / effective_total as f64 * 100.0).min(99.0) as u32;
            let elapsed_sec = start_time.elapsed().as_secs_f64();
            let speed_bps = if elapsed_sec > 0.0 { downloaded_bytes as f64 / elapsed_sec } else { 0.0 };
            let eta = if speed_bps > 0.0 && total_size > downloaded_bytes {
                ((total_size - downloaded_bytes) as f64 / speed_bps) as u64
            } else { 0 };

            let _ = app_handle.emit("vimm-download-progress", serde_json::json!({
                "game_id": game_id,
                "status": "downloading",
                "progress": progress,
                "downloaded_bytes": downloaded_bytes,
                "total_bytes": total_size,
                "speed_bps": speed_bps as u64,
                "eta": eta
            }));
            last_emit = std::time::Instant::now();
        }
    }
    file.flush().map_err(|e| format!("Écriture disque impossible: {}", e))?;
    drop(file);

    // A connection closed cleanly by the server before the announced size
    // ends the stream without error; without this check the truncated
    // archive was kept and reported as a successful download.
    if total_size > 0 && downloaded_bytes < total_size {
        return Err(format!(
            "Téléchargement incomplet ({} / {})",
            format_size(downloaded_bytes),
            format_size(total_size)
        ));
    }
    partial.commit(&dest)?;
    finish_vimm_download(app_handle, game_id, &dest, &dest_dir).await
}

/// The log line that ends a Vimm extraction.
fn vimm_extraction_report(file_name: &str, extraction: &Result<bool, String>, secs: u64) -> (&'static str, String) {
    match extraction {
        Ok(true) => ("INFO", format!("Vimm: extraction terminée en {} s, archive supprimée: {}", secs, file_name)),
        Ok(false) => ("WARN", format!("Vimm: archive vide, conservée telle quelle: {}", file_name)),
        Err(e) => ("ERROR", format!("Vimm: extraction échouée après {} s, archive conservée ({}): {}", secs, file_name, e)),
    }
}

/// After a Vimm download: extracts the archive into the console folder and
/// reports the end to the UI.
async fn finish_vimm_download(
    app_handle: &tauri::AppHandle,
    game_id: &str,
    dest: &std::path::Path,
    dest_dir: &std::path::Path,
) -> Result<String, String> {
    let dest = dest.to_path_buf();
    let dest_dir = dest_dir.to_path_buf();
    let file_name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lower = file_name.to_lowercase();
    if lower.ends_with(".zip") || lower.ends_with(".7z") {
        let _ = app_handle.emit("vimm-download-progress", serde_json::json!({
            "game_id": game_id,
            "status": "extracting",
            "progress": 99
        }));
        let size = fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
        push_log("INFO", &format!("Vimm: extraction de {} ({}) dans {}", file_name, format_size(size), dest_dir.display()));
        let started = std::time::Instant::now();

        // Extraction of a multi-GB disc image takes minutes and is fully
        // synchronous: run it off the async runtime so it doesn't stall the
        // other downloads and commands sharing the worker thread.
        let (archive, out_dir, is_zip) = (dest.clone(), dest_dir.clone(), lower.ends_with(".zip"));
        let extraction = tokio::task::spawn_blocking(move || -> Result<bool, String> {
            if is_zip {
                extract_rom_zip(&archive, &out_dir).map(|files| !files.is_empty())
            } else {
                extract_7z(&archive, &out_dir).map(|()| true)
            }
        })
        .await
        .map_err(|e| format!("extraction task: {}", e))
        .and_then(|r| r);

        let (level, line) = vimm_extraction_report(&file_name, &extraction, started.elapsed().as_secs());
        push_log(level, &line);
        if let Ok(true) = extraction {
            let _ = fs::remove_file(&dest);
        }
    }

    // Clean up Vimm's Lair.txt that gets bundled with downloads
    let vimm_txt = dest_dir.join("Vimm's Lair.txt");
    if vimm_txt.exists() { let _ = fs::remove_file(&vimm_txt); }

    let _ = app_handle.emit("vimm-download-progress", serde_json::json!({
        "game_id": game_id,
        "status": "done",
        "progress": 100
    }));

    push_log("INFO", &format!("Vimm download terminé: {} → {}", file_name, dest_dir.display()));
    Ok(format!("Downloaded {} to {}", file_name, dest_dir.display()))
}

// ============================================================
// RETROACHIEVEMENTS
// ============================================================

#[tauri::command]
fn save_ra_credentials(username: String, api_key: String) -> Result<(), String> {
    push_log("INFO", &format!("Sauvegarde credentials RA: user='{}'", username));
    let mut config = retroachievements::load_config();
    config.username = username.clone();
    config.api_key = api_key;
    retroachievements::save_config(&config)?;
    if !username.is_empty() {
        achievements::unlock_single("ra_connected");
    }
    Ok(())
}

#[tauri::command]
fn get_ra_credentials() -> retroachievements::RAConfig {
    retroachievements::load_config()
}

#[tauri::command]
async fn get_ra_game_progress(game_name: String, console: String) -> Result<retroachievements::RAGameInfo, String> {
    push_log("INFO", &format!("RetroAchievements: progression de '{}' ({})", game_name, console));
    let config = retroachievements::load_config();
    if config.username.is_empty() || config.api_key.is_empty() {
        return Err("RetroAchievements credentials not configured".to_string());
    }

    let game_id = retroachievements::search_game(&game_name, &console, &config.api_key).await?
        .ok_or_else(|| format!("Game '{}' not found on RetroAchievements", game_name))?;

    retroachievements::get_game_progress(game_id, &config.username, &config.api_key).await
}

#[tauri::command]
async fn ra_login(username: String, password: String) -> Result<String, String> {
    push_log("INFO", &format!("Login RetroAchievements: user='{}'", username));
    let token = retroachievements::login_and_get_token(&username, &password).await?;
    // Save token to config
    let mut config = retroachievements::load_config();
    config.username = username;
    config.token = token.clone();
    retroachievements::save_config(&config)?;
    achievements::unlock_single("ra_connected");
    Ok(token)
}

#[tauri::command]
fn configure_ra_emulators() -> Result<Vec<String>, String> {
    push_log("INFO", "Configuration RA dans les émulateurs installés...");
    let config = retroachievements::load_config();
    if config.username.is_empty() || config.token.is_empty() {
        push_log("WARN", "RA: token non configuré, login requis");
        return Err("RetroAchievements token not configured. Use 'Login' first.".to_string());
    }
    let app_config = get_config();
    let configured = retroachievements::inject_ra_config_into_emulators(
        &app_config.emulators_directory,
        &config.username,
        &config.token,
    );
    if configured.is_empty() {
        push_log("WARN", "RA: aucun émulateur compatible trouvé");
        return Err("No compatible emulators found. Install RetroArch, DuckStation, PCSX2, Dolphin, or PPSSPP first.".to_string());
    }
    push_log("INFO", &format!("RA configuré dans: {:?}", configured));
    Ok(configured)
}

#[tauri::command]
async fn download_ra_cores(app_handle: tauri::AppHandle) -> Result<Vec<String>, String> {
    push_log("INFO", "Téléchargement des cores RetroArch...");
    let config = get_config();
    let ra_dir = PathBuf::from(&config.emulators_directory).join("retroarch");

    if !ra_dir.exists() {
        push_log("ERROR", "RetroArch non installé — impossible de télécharger les cores");
        return Err("RetroArch not installed. Please install RetroArch first.".to_string());
    }

    // Find the actual RetroArch exe to determine the real base dir (handles nested folders)
    let effective_ra_dir = find_executable(&ra_dir, emulators::RETROARCH_EXE)
        .map(|exe| emulators::retroarch_data_dir(&exe))
        .unwrap_or_else(|| ra_dir.clone());

    let cores_dir = effective_ra_dir.join("cores");
    fs::create_dir_all(&cores_dir).map_err(|e| e.to_string())?;

    let cores: Vec<(String, &str)> = [
        ("mesen_libretro.dll", "NES"),
        ("mgba_libretro.dll", "GBA/GB/GBC"),
        ("snes9x_libretro.dll", "SNES"),
        ("mupen64plus_next_libretro.dll", "N64"),
        ("melonds_libretro.dll", "DS"),
        ("flycast_libretro.dll", "Dreamcast"),
    ]
    .into_iter()
    .map(|(dll, label)| (emulators::core_file(dll), label))
    .collect();

    let client = reqwest::Client::builder()
        .user_agent("EmuWorld/0.2.0")
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;

    let mut downloaded = Vec::new();

    for (core_file, label) in &cores {
        let dest = cores_dir.join(core_file);
        if dest.exists() {
            downloaded.push(format!("{} (already installed)", label));
            continue;
        }

        let url = emulators::core_url(core_file);
        println!("[RA Cores] Downloading {} from {}", core_file, url);

        use tauri::Emitter;
        let _ = app_handle.emit("ra-core-progress", serde_json::json!({
            "core": label,
            "status": "downloading"
        }));

        match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => {
                match resp.bytes().await {
                    Ok(bytes) => {
                        let reader = std::io::Cursor::new(&bytes);
                        if let Ok(mut archive) = zip::ZipArchive::new(reader) {
                            for i in 0..archive.len() {
                                if let Ok(mut file) = archive.by_index(i) {
                                    // File name only: a core never needs a folder, and a raw
                                    // entry name could point outside the cores folder.
                                    let Some(name) = file.enclosed_name().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string())) else { continue };
                                    if name.ends_with(emulators::core_extension()) {
                                        let out_path = cores_dir.join(&name);
                                        if let Ok(mut out) = fs::File::create(&out_path) {
                                            let _ = std::io::copy(&mut file, &mut out);
                                            downloaded.push(format!("{} ✓", label));
                                            println!("[RA Cores] Installed {}", name);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => println!("[RA Cores] Failed to read {}: {}", core_file, e),
                }
            }
            Ok(resp) => println!("[RA Cores] HTTP {} for {}", resp.status(), core_file),
            Err(e) => println!("[RA Cores] Network error for {}: {}", core_file, e),
        }
    }

    if downloaded.is_empty() {
        return Err("Failed to download any cores.".to_string());
    }
    Ok(downloaded)
}

#[tauri::command]
async fn get_ra_completed_games() -> Result<Vec<retroachievements::RACompletedGame>, String> {
    push_log("INFO", "RetroAchievements: jeux terminés demandés");
    let config = retroachievements::load_config();
    if config.username.is_empty() || config.api_key.is_empty() {
        return Err("RetroAchievements credentials not configured".to_string());
    }
    let games = retroachievements::get_completed_games(&config.username, &config.api_key).await?;
    let completed_count = games.iter()
        .filter(|g| g.num_awarded >= g.max_possible && g.max_possible > 0)
        .count();
    if completed_count >= 1 {
        achievements::unlock_single("ra_first_100");
    }
    if completed_count >= 5 {
        achievements::unlock_single("ra_five_100");
    }
    Ok(games)
}

// ============================================================
// GAME GUIDE — scrape Wikipedia summary + RA achievements
// ============================================================

#[derive(serde::Serialize)]
struct GameGuideData {
    summary: Option<String>,
    achievements: Vec<GuideAchievement>,
}

#[derive(serde::Serialize)]
struct GuideAchievement {
    title: String,
    description: String,
    points: u32,
    badge_url: String,
}

#[tauri::command]
async fn fetch_game_guide_data(game_name: String, console: String) -> Result<GameGuideData, String> {
    push_log("INFO", &format!("Fetch guide: '{}' ({})", game_name, console));
    let client = reqwest::Client::builder()
        .user_agent("EmuWorld/1.0.0")
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;

    // 1. Wikipedia summary
    let clean = {
        let mut s = game_name.clone();
        // Remove file extension
        if let Some(idx) = s.rfind('.') {
            let ext = &s[idx..];
            if ext.len() <= 5 { s = s[..idx].to_string(); }
        }
        // Remove bracketed/parenthesized tags: (Europe), [v1.0], [!], (USA), etc.
        let re_brackets = regex::Regex::new(r"\s*[\[\(][^\]\)]*[\]\)]").unwrap();
        s = re_brackets.replace_all(&s, "").to_string();
        // Remove scene tags: .PROPER, .REPACK, v1.0
        let re_scene = regex::Regex::new(r"(?i)\.(proper|repack|v\d+[\.\d]*)").unwrap();
        s = re_scene.replace_all(&s, "").to_string();
        // Remove leading/trailing non-alphanumeric
        s.trim_matches(|c: char| !c.is_alphanumeric()).trim().to_string()
    };
    let wiki_url = format!(
        "https://en.wikipedia.org/api/rest_v1/page/summary/{}",
        urlencoding::encode(&clean.replace(' ', "_"))
    );
    // Also try with "(video_game)" suffix if first attempt fails
    let wiki_url_vg = format!(
        "https://en.wikipedia.org/api/rest_v1/page/summary/{}_(video_game)",
        urlencoding::encode(&clean.replace(' ', "_"))
    );
    let try_wiki = |url: &str| {
        let c = client.clone();
        let u = url.to_string();
        async move {
            match c.get(&u).send().await {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(json) = resp.json::<serde_json::Value>().await {
                        let extract = json["extract"].as_str().unwrap_or("").to_string();
                        let lower = extract.to_lowercase();
                        if extract.len() > 50 && (
                            lower.contains("video game") || lower.contains("game") ||
                            lower.contains("developed") || lower.contains("published") ||
                            lower.contains("console") || lower.contains("nintendo") ||
                            lower.contains("playstation") || lower.contains("sega") ||
                            lower.contains("capcom") || lower.contains("square") ||
                            lower.contains("player") || lower.contains("release")
                        ) {
                            Some(extract)
                        } else { None }
                    } else { None }
                }
                _ => None,
            }
        }
    };
    let summary = match try_wiki(&wiki_url).await {
        Some(s) => Some(s),
        None => try_wiki(&wiki_url_vg).await,
    };

    // 2. RetroAchievements
    let ra_config = retroachievements::load_config();
    let mut achievements = Vec::new();
    if !ra_config.api_key.is_empty() {
        if let Ok(Some(game_id)) = retroachievements::search_game(&game_name, &console, &ra_config.api_key).await {
            let url = format!(
                "https://retroachievements.org/API/API_GetGameInfoAndUserProgress.php?g={}&u={}&y={}",
                game_id, ra_config.username, ra_config.api_key
            );
            if let Ok(resp) = client.get(&url).send().await {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    if let Some(achs) = json["Achievements"].as_object() {
                        for (_, ach) in achs {
                            let title = ach["Title"].as_str().unwrap_or("").to_string();
                            let description = ach["Description"].as_str().unwrap_or("").to_string();
                            let points = ach["Points"].as_u64().unwrap_or(0) as u32;
                            let badge_id = ach["BadgeName"].as_str().unwrap_or("");
                            let badge_url = if !badge_id.is_empty() {
                                format!("https://media.retroachievements.org/Badge/{}.png", badge_id)
                            } else { String::new() };
                            achievements.push(GuideAchievement { title, description, points, badge_url });
                        }
                    }
                }
            }
        }
    }

    Ok(GameGuideData { summary, achievements })
}

// ============================================================
// CLOUD BACKUP — Backblaze B2 save sync
// ============================================================

#[tauri::command]
fn save_b2_config(key_id: String, app_key: String, bucket_id: String, bucket_name: String) -> Result<(), String> {
    // The bucket name only: the keys never go to the log.
    let what = format!("Sauvegarde cloud B2 configurée (bucket '{}')", bucket_name);
    let r = cloud_backup::save_config(&cloud_backup::B2Config { key_id, app_key, bucket_id, bucket_name });
    log_action(&what, &r, |_| "ok".to_string());
    r
}

#[tauri::command]
fn get_b2_config() -> Result<cloud_backup::B2Config, String> {
    cloud_backup::load_config()
}

#[tauri::command]
fn scan_local_saves() -> Vec<cloud_backup::SaveEntry> {
    let config = get_config();
    cloud_backup::scan_saves(&config.emulators_directory)
}

#[tauri::command]
async fn backup_saves_to_cloud() -> Result<String, String> {
    push_log("INFO", "Cloud backup: démarrage upload saves...");
    let app_config = get_config();
    let b2_config = cloud_backup::load_config()?;
    if b2_config.key_id.is_empty() || b2_config.app_key.is_empty() {
        push_log("WARN", "Cloud backup: B2 non configuré");
        return Err("Backblaze B2 not configured.".to_string());
    }

    // Create zip
    let zip_path = cloud_backup::create_backup_zip(&app_config.emulators_directory)?;
    let zip_data = fs::read(&zip_path).map_err(|e| e.to_string())?;
    let zip_name = zip_path.file_name().unwrap_or_default().to_string_lossy().to_string();

    // Auth + upload
    let (token, api_url) = cloud_backup::b2_authorize(&b2_config.key_id, &b2_config.app_key).await?;
    let b2_file_name = format!("emuworld/{}", zip_name);
    cloud_backup::b2_upload_file(&api_url, &token, &b2_config.bucket_id, &b2_file_name, zip_data).await?;

    // Clean up local zip
    let _ = fs::remove_file(&zip_path);

    Ok(format!("Backup uploaded: {}", b2_file_name))
}

#[tauri::command]
async fn list_cloud_backups() -> Result<Vec<cloud_backup::CloudFile>, String> {
    push_log("INFO", "Liste des sauvegardes cloud");
    let b2_config = cloud_backup::load_config()?;
    if b2_config.key_id.is_empty() || b2_config.app_key.is_empty() {
        return Err("Backblaze B2 not configured.".to_string());
    }

    let (token, api_url) = cloud_backup::b2_authorize(&b2_config.key_id, &b2_config.app_key).await?;
    cloud_backup::b2_list_files(&api_url, &token, &b2_config.bucket_id, "emuworld/").await
}

#[tauri::command]
async fn restore_cloud_backup(file_id: String) -> Result<String, String> {
    push_log("INFO", &format!("Cloud backup: restauration fichier {}", file_id));
    let app_config = get_config();
    let b2_config = cloud_backup::load_config()?;
    if b2_config.key_id.is_empty() || b2_config.app_key.is_empty() {
        return Err("Backblaze B2 not configured.".to_string());
    }

    let (token, api_url) = cloud_backup::b2_authorize(&b2_config.key_id, &b2_config.app_key).await?;
    let data = cloud_backup::b2_download_file(&api_url, &token, &file_id).await?;

    // Write to temp file and restore
    let tmp_dir = emuworld_base_dir().join("backups");
    fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
    let tmp_path = tmp_dir.join("restore_tmp.zip");
    fs::write(&tmp_path, &data).map_err(|e| e.to_string())?;

    let restored = cloud_backup::restore_backup_zip(&tmp_path.to_string_lossy(), &app_config.emulators_directory)?;
    let _ = fs::remove_file(&tmp_path);

    Ok(format!("{} files restored", restored))
}

#[tauri::command]
async fn delete_cloud_backup(file_id: String, file_name: String) -> Result<String, String> {
    push_log("INFO", &format!("Sauvegarde cloud supprimée: {}", file_name));
    let b2_config = cloud_backup::load_config()?;
    if b2_config.key_id.is_empty() || b2_config.app_key.is_empty() {
        return Err("Backblaze B2 not configured.".to_string());
    }

    let (token, api_url) = cloud_backup::b2_authorize(&b2_config.key_id, &b2_config.app_key).await?;
    cloud_backup::b2_delete_file(&api_url, &token, &file_id, &file_name).await?;

    Ok(format!("Deleted: {}", file_name))
}

// ============================================================
// PLAYTIME — per-game session tracking, favorites, aggregate stats.
// Data lives in %APPDATA%/Local/EmuWorld/playtime.json.
// ============================================================

#[tauri::command]
fn get_playtime() -> Result<playtime::PlaytimeStore, String> {
    playtime::load()
}

#[tauri::command]
fn toggle_favorite(console: String, name: String) -> Result<bool, String> {
    let r = playtime::toggle_favorite(&console, &name);
    log_action(&format!("Favori: '{}' ({})", name, console), &r, |fav| if *fav { "ajouté".to_string() } else { "retiré".to_string() });
    r
}

#[tauri::command]
fn set_game_rating(console: String, name: String, rating: u8) -> Result<(), String> {
    let r = playtime::set_rating(&console, &name, rating);
    log_action(&format!("Note: '{}' ({}) → {} étoile(s)", name, console, rating), &r, |_| "ok".to_string());
    r
}

#[tauri::command]
fn set_game_notes(console: String, name: String, notes: String) -> Result<(), String> {
    let r = playtime::set_notes(&console, &name, &notes);
    log_action(&format!("Notes: '{}' ({}) — {} caractère(s)", name, console, notes.chars().count()), &r, |_| "enregistrées".to_string());
    r
}

#[tauri::command]
fn create_collection(name: String) -> Result<Vec<playtime::GameCollection>, String> {
    let r = playtime::create_collection(&name);
    log_action(&format!("Collection créée: '{}'", name), &r, |c| format!("{} collection(s)", c.len()));
    r
}

#[tauri::command]
fn delete_collection(name: String) -> Result<Vec<playtime::GameCollection>, String> {
    let r = playtime::delete_collection(&name);
    log_action(&format!("Collection supprimée: '{}'", name), &r, |c| format!("{} collection(s)", c.len()));
    r
}

#[tauri::command]
fn rename_collection(old_name: String, new_name: String) -> Result<Vec<playtime::GameCollection>, String> {
    let r = playtime::rename_collection(&old_name, &new_name);
    log_action(&format!("Collection renommée: '{}' → '{}'", old_name, new_name), &r, |_| "ok".to_string());
    r
}

#[tauri::command]
fn add_to_collection(collection_name: String, game_key: String) -> Result<(), String> {
    let r = playtime::add_to_collection(&collection_name, &game_key);
    log_action(&format!("Collection '{}': + {}", collection_name, game_key), &r, |_| "ok".to_string());
    r
}

#[tauri::command]
fn remove_from_collection(collection_name: String, game_key: String) -> Result<(), String> {
    let r = playtime::remove_from_collection(&collection_name, &game_key);
    log_action(&format!("Collection '{}': − {}", collection_name, game_key), &r, |_| "ok".to_string());
    r
}

#[tauri::command]
fn get_profile_stats() -> Result<playtime::ProfileStats, String> {
    playtime::compute_stats()
}

/// Wipe the local playtime store. Called on sign-out so the next user
/// who signs in on this machine starts from a blank file instead of
/// inheriting the previous user's history.
#[tauri::command]
fn clear_playtime() -> Result<(), String> {
    // The session journal is the same user's history.
    sessions::clear();
    playtime::clear()
}

/// Replace the local store with data coming from Supabase. Called right
/// after sign-in so the local file matches what the cloud has for this
/// user, before any further sync runs.
#[tauri::command]
fn overwrite_playtime(store: playtime::PlaytimeStore) -> Result<(), String> {
    let what = format!("Temps de jeu remplacé par la copie du cloud: {} jeu(x), {} collection(s)", store.games.len(), store.collections.len());
    let r = playtime::overwrite(store);
    log_action(&what, &r, |_| "ok".to_string());
    r
}

#[tauri::command]
fn clear_cover_cache() -> Result<(), String> {
    push_log("INFO", "Nettoyage du cache des covers...");
    let config = get_config();
    let covers_dir = PathBuf::from(&config.covers_directory);
    if covers_dir.exists() {
        std::fs::remove_dir_all(&covers_dir).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&covers_dir).map_err(|e| e.to_string())?;
    }
    // Every game gets a fresh search, including those no source had.
    cover_misses().clear();
    push_log("INFO", "Cache covers nettoyé");
    Ok(())
}

// ============================================================
// ACHIEVEMENTS — in-app progression badges
// ============================================================

#[tauri::command]
fn get_achievements() -> Vec<achievements::Achievement> {
    achievements::get_all_with_status()
}

#[tauri::command]
fn get_achievement_rank() -> serde_json::Value {
    let count = achievements::unlocked_count();
    serde_json::json!({
        "count": count,
        "total": achievements::all_achievements().len(),
        "rank": achievements::rank_label(count),
        "icon": achievements::rank_icon(count),
    })
}

#[tauri::command]
fn check_achievements(
    library_count: u32,
    emulators_installed: u32,
    has_downloaded: bool,
) -> Result<Vec<achievements::Achievement>, String> {
    let store = playtime::load()?;
    let stats = playtime::compute_stats_from_store(&store);
    let consoles_played = {
        let mut consoles: std::collections::HashSet<String> = std::collections::HashSet::new();
        for entry in store.games.values() {
            if entry.seconds > 0 {
                consoles.insert(entry.console.clone());
            }
        }
        consoles.len() as u32
    };
    Ok(achievements::check_and_unlock(
        library_count,
        stats.total_seconds,
        stats.total_launches,
        consoles_played,
        stats.favorite_count,
        emulators_installed,
        stats.streak_days,
        has_downloaded,
    ))
}

#[tauri::command]
fn unlock_achievement(id: String) -> Option<achievements::Achievement> {
    let unlocked = achievements::unlock_single(&id);
    if unlocked.is_some() {
        push_log("INFO", &format!("Succès débloqué: {}", id));
    }
    unlocked
}

#[tauri::command]
fn clear_achievements() -> Result<(), String> {
    let r = achievements::clear();
    log_action("Succès locaux effacés (déconnexion)", &r, |_| "ok".to_string());
    r
}

#[tauri::command]
fn overwrite_achievements(unlocked: std::collections::HashMap<String, String>) -> Result<(), String> {
    let what = format!("Succès remplacés par la copie du cloud: {} débloqué(s)", unlocked.len());
    let r = achievements::overwrite(unlocked);
    log_action(&what, &r, |_| "ok".to_string());
    r
}

#[derive(Debug, Serialize, Deserialize)]
struct FullExport {
    config: AppConfig,
    playtime: playtime::PlaytimeStore,
}

#[tauri::command]
fn set_current_playing(state: tauri::State<'_, Mutex<CurrentPlayingState>>, game_name: Option<String>, console: Option<String>) {
    let mut s = state.lock().unwrap();
    s.game_name = game_name;
    s.console = console;
}

#[tauri::command]
fn get_current_playing(state: tauri::State<'_, Mutex<CurrentPlayingState>>) -> (Option<String>, Option<String>) {
    let s = state.lock().unwrap();
    (s.game_name.clone(), s.console.clone())
}

#[tauri::command]
fn migrate_covers_to_webp() -> Result<String, String> {
    push_log("INFO", "Conversion des covers en WebP demandée");
    let config = get_config();
    let covers_dir = PathBuf::from(&config.covers_directory);
    if !covers_dir.exists() { return Ok("No covers directory".to_string()); }

    let mut converted = 0u32;
    let mut saved_bytes: u64 = 0;

    for entry in walkdir::WalkDir::new(&covers_dir).max_depth(3) {
        if let Ok(e) = entry {
            if e.file_type().is_file() {
                let path = e.path().to_path_buf();
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                if ext == "png" || ext == "jpg" || ext == "jpeg" {
                    let original_size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    if let Ok(data) = fs::read(&path) {
                        if let Ok(img) = ImageReader::new(Cursor::new(&data)).with_guessed_format().and_then(|r| Ok(r.decode())) {
                            if let Ok(img) = img {
                                if let Ok(encoder) = webp::Encoder::from_image(&img) {
                                    let webp_data = encoder.encode(85.0);
                                    let webp_path = path.with_extension("webp");
                                    if fs::write(&webp_path, &*webp_data).is_ok() {
                                        let new_size = webp_data.len() as u64;
                                        if new_size < original_size {
                                            saved_bytes += original_size - new_size;
                                            let _ = fs::remove_file(&path);
                                            converted += 1;
                                        } else {
                                            let _ = fs::remove_file(&webp_path);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let saved_mb = saved_bytes as f64 / 1024.0 / 1024.0;
    Ok(format!("{} covers converties, {:.1} MB économisés", converted, saved_mb))
}

#[tauri::command]
fn take_screenshot(game_name: String, console: String) -> Result<String, String> {
    push_log("INFO", &format!("Screenshot: '{}' ({})", game_name, console));

    let mut base = emuworld_base_dir();
    base.push("screenshots");
    let safe_console = console.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|', '$', '(', ')', '`', '&', ';', '\''], "_");
    let safe_name = game_name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|', '$', '(', ')', '`', '&', ';', '\''], "_");
    base.push(&safe_console);
    base.push(&safe_name);
    let _ = fs::create_dir_all(&base);

    let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
    let filename = format!("screenshot_{}.png", timestamp);
    let filepath = base.join(&filename);
    let path_str = filepath.to_string_lossy().to_string();

    capture_screen(&filepath, &path_str)?;
    push_log("INFO", &format!("Screenshot enregistré: {}", path_str));
    Ok(filepath.to_string_lossy().to_string())
}

/// The whole screen into `filepath` (PNG).
#[cfg(target_os = "windows")]
fn capture_screen(_filepath: &std::path::Path, path_str: &str) -> Result<(), String> {
    use std::process::Command as Cmd;
    let safe_path = path_str.replace('\\', "/").replace('\'', "").replace('$', "").replace('`', "");
    let ps_script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $bmp = New-Object System.Drawing.Bitmap($b.Width, $b.Height); $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size); $bmp.Save('{}'); $g.Dispose(); $bmp.Dispose()",
        safe_path
    );

    let mut ps_cmd = Cmd::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
    ps_cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps_script]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        ps_cmd.creation_flags(0x08000000);
    }
    let output = ps_cmd.output()
        .map_err(|e| format!("Failed to run screenshot: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Screenshot failed: {}", stderr));
    }
    Ok(())
}

/// Linux: the first screenshot tool found (Wayland's grim, GNOME, KDE, X11).
#[cfg(not(target_os = "windows"))]
fn capture_screen(filepath: &std::path::Path, _path_str: &str) -> Result<(), String> {
    for (program, args) in linux_screenshot_commands(filepath) {
        match std::process::Command::new(program).args(&args).output() {
            Ok(out) if out.status.success() && filepath.exists() => return Ok(()),
            Ok(out) => push_log("WARN", &format!("Screenshot: {} a échoué ({})", program, String::from_utf8_lossy(&out.stderr).trim())),
            Err(_) => {} // not installed: try the next one
        }
    }
    Err("Aucun outil de capture trouvé (grim, gnome-screenshot, spectacle, scrot ou ImageMagick)".to_string())
}

/// Screenshot tools to try on Linux, in order, with their arguments.
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn linux_screenshot_commands(filepath: &std::path::Path) -> Vec<(&'static str, Vec<String>)> {
    let f = filepath.to_string_lossy().to_string();
    vec![
        ("grim", vec![f.clone()]),
        ("gnome-screenshot", vec!["-f".into(), f.clone()]),
        ("spectacle", vec!["-b".into(), "-n".into(), "-f".into(), "-o".into(), f.clone()]),
        ("scrot", vec!["-o".into(), f.clone()]),
        ("import", vec!["-window".into(), "root".into(), f]),
    ]
}

#[derive(Serialize, Clone)]
struct AllScreenshotsGroup {
    game_name: String,
    console: String,
    screenshots: Vec<ScreenshotEntry>,
}

#[tauri::command]
fn get_all_screenshots() -> Vec<AllScreenshotsGroup> {
    let mut base = emuworld_base_dir();
    base.push("screenshots");
    let mut results: Vec<AllScreenshotsGroup> = Vec::new();
    if !base.exists() { return results; }
    if let Ok(consoles) = fs::read_dir(&base) {
        for console_entry in consoles.flatten() {
            if !console_entry.path().is_dir() { continue; }
            let console_name = console_entry.file_name().to_string_lossy().to_string();
            if let Ok(games) = fs::read_dir(console_entry.path()) {
                for game_entry in games.flatten() {
                    if !game_entry.path().is_dir() { continue; }
                    let game_name = game_entry.file_name().to_string_lossy().to_string();
                    let mut screenshots: Vec<ScreenshotEntry> = Vec::new();
                    if let Ok(files) = fs::read_dir(game_entry.path()) {
                        for file in files.flatten() {
                            if file.path().extension().map(|e| e == "png").unwrap_or(false) {
                                if let Ok(bytes) = fs::read(file.path()) {
                                    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                                    screenshots.push(ScreenshotEntry {
                                        path: file.path().to_string_lossy().to_string(),
                                        data_url: format!("data:image/png;base64,{}", b64),
                                    });
                                }
                            }
                        }
                    }
                    if !screenshots.is_empty() {
                        screenshots.sort_by(|a, b| a.path.cmp(&b.path));
                        results.push(AllScreenshotsGroup { game_name, console: console_name.clone(), screenshots });
                    }
                }
            }
        }
    }
    results
}

#[derive(Serialize, Clone)]
struct ScreenshotEntry {
    path: String,
    data_url: String,
}

#[tauri::command]
fn get_screenshots(game_name: String, console: String) -> Vec<ScreenshotEntry> {
    let mut base = emuworld_base_dir();
    base.push("screenshots");
    let safe_console = console.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
    let safe_name = game_name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
    base.push(&safe_console);
    base.push(&safe_name);

    if !base.exists() { return vec![]; }

    let mut files: Vec<_> = fs::read_dir(&base)
        .map(|rd| rd.filter_map(|e| e.ok())
            .filter(|e| e.path().extension().map(|x| x == "png").unwrap_or(false))
            .map(|e| e.path())
            .collect())
        .unwrap_or_default();
    files.sort();
    files.reverse();
    files.iter().filter_map(|p| {
        let bytes = fs::read(p).ok()?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        Some(ScreenshotEntry {
            path: p.to_string_lossy().to_string(),
            data_url: format!("data:image/png;base64,{}", b64),
        })
    }).collect()
}

#[tauri::command]
fn delete_screenshot(path: String) -> Result<(), String> {
    push_log("INFO", &format!("Capture supprimée: {}", path));
    let screenshots_dir = emuworld_base_dir().join("screenshots");
    let canonical = fs::canonicalize(&path).map_err(|e| format!("Invalid path: {}", e))?;
    let canonical_base = fs::canonicalize(&screenshots_dir).unwrap_or(screenshots_dir);
    if !canonical.starts_with(&canonical_base) {
        return Err("Path must be within the screenshots directory".to_string());
    }
    fs::remove_file(&path).map_err(|e| format!("Cannot delete screenshot: {}", e))
}


#[tauri::command]
async fn watch_roms_directory(app: tauri::AppHandle) -> Result<(), String> {
    push_log("INFO", &format!("Surveillance du dossier ROMs: {}", get_config().roms_directory));
    use notify::{Watcher, RecursiveMode, Event, EventKind};
    use std::sync::mpsc;

    let config = get_config();
    let dir = config.roms_directory.clone();
    if dir.is_empty() { return Err("No ROMs directory configured".into()); }
    let path = PathBuf::from(&dir);
    if !path.exists() { return Err("ROMs directory does not exist".into()); }

    let handle = app.clone();
    std::thread::spawn(move || {
        let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
        let mut watcher = match notify::recommended_watcher(tx) {
            Ok(w) => w,
            Err(_) => return,
        };
        if watcher.watch(&path, RecursiveMode::Recursive).is_err() { return; }

        let catalog = emulators::get_catalog();
        let supported_exts: std::collections::HashSet<String> = catalog.iter()
            .flat_map(|e| e.supported_extensions.iter().cloned())
            .collect();

        loop {
            match rx.recv() {
                Ok(Ok(event)) => {
                    if matches!(event.kind, EventKind::Create(_)) {
                        let new_roms: Vec<String> = event.paths.iter()
                            .filter(|p| {
                                p.extension()
                                    .map(|e| supported_exts.contains(&e.to_string_lossy().to_lowercase()))
                                    .unwrap_or(false)
                            })
                            .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
                            .collect();
                        if !new_roms.is_empty() {
                            let _ = handle.emit("roms-detected", &new_roms);
                        }
                    }
                }
                Ok(Err(_)) => {}
                Err(_) => break,
            }
        }
    });
    Ok(())
}



/// A log line sent by the UI: known level only, one line, at most 500 chars.
fn sanitize_ui_log(level: &str, message: &str) -> (&'static str, String) {
    let level = match level {
        "WARN" => "WARN",
        "ERROR" => "ERROR",
        _ => "INFO",
    };
    let message: String = message.chars().map(|c| if c.is_control() { ' ' } else { c }).take(500).collect();
    (level, format!("[UI] {}", message))
}

/// Lets frontend-only flows (Supabase uploads…) write to the daily log file.
#[tauri::command]
fn log_event(level: String, message: String) {
    let (level, message) = sanitize_ui_log(&level, &message);
    push_log(level, &message);
}

/// Whether a process named `exe_name` runs (None: cannot tell).
#[cfg(target_os = "windows")]
fn process_running(exe_name: &str) -> Option<bool> {
    let out = std::process::Command::new("tasklist")
        .args(["/FI", &format!("IMAGENAME eq {}", exe_name), "/FO", "CSV", "/NH"])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).to_lowercase().contains(&exe_name.to_lowercase()))
}

/// Linux: the names in /proc/<pid>/comm (cut at 15 characters by the kernel).
#[cfg(not(target_os = "windows"))]
fn process_running(exe_name: &str) -> Option<bool> {
    let entries = fs::read_dir("/proc").ok()?;
    Some(entries.flatten().any(|e| {
        fs::read_to_string(e.path().join("comm")).map(|comm| comm_matches(&comm, exe_name)).unwrap_or(false)
    }))
}

/// `comm` (the kernel's process name, at most 15 bytes) is the one of `exe_name`.
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn comm_matches(comm: &str, exe_name: &str) -> bool {
    let want: String = exe_name.to_lowercase().chars().take(15).collect();
    let comm = comm.trim().to_lowercase();
    !comm.is_empty() && comm == want
}

/// Logs a user action and how it went: "what → result", or "what → échec: …".
fn log_action<T>(what: &str, result: &Result<T, String>, ok: impl Fn(&T) -> String) {
    match result {
        Ok(v) => push_log("INFO", &format!("{} → {}", what, ok(v))),
        Err(e) => push_log("ERROR", &format!("{} → échec: {}", what, e)),
    }
}

/// Windows version as `ver` prints it ("Microsoft Windows [version 10.0.26200.1234]").
fn system_description() -> String {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let ver = std::process::Command::new("cmd")
            .args(["/C", "ver"])
            .creation_flags(0x08000000)
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty());
        if let Some(ver) = ver {
            return format!("{} ({})", ver, std::env::consts::ARCH);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(name) = fs::read_to_string("/etc/os-release").ok().and_then(|t| os_release_name(&t)) {
            return format!("{} ({})", name, std::env::consts::ARCH);
        }
    }
    format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH)
}

/// PRETTY_NAME of /etc/os-release ("Ubuntu 24.04.1 LTS").
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn os_release_name(text: &str) -> Option<String> {
    text.lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|v| v.trim().trim_matches('"').to_string())
        .filter(|v| !v.is_empty())
}

fn startup_info() -> logging::StartupInfo {
    let config_found = config_path().exists();
    let config = get_config();
    let ra = retroachievements::load_config();
    logging::StartupInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        system: system_description(),
        portable: is_portable_mode(),
        data_dir: emuworld_base_dir().to_string_lossy().to_string(),
        roms_dir: config.roms_directory.clone(),
        emulators_dir: config.emulators_directory.clone(),
        covers_dir: config.covers_directory.clone(),
        config_found,
        installed_emulators: get_installed_emulators(),
        iidb_key: iidb_api::api_key().is_some(),
        sgdb_key: steamgriddb::api_key().is_some(),
        retroachievements: !ra.username.is_empty() && !ra.api_key.is_empty(),
        bandwidth_limit_kbps: config.bandwidth_limit_kbps,
    }
}

/// The header written at each start: version, system, folders, what is set up.
fn log_startup() {
    for line in logging::startup_lines(&startup_info()) {
        push_log("INFO", &line);
    }
}

/// "Copier le rapport de diagnostic" (Settings → Logs): the start-up header
/// and the end of today's log, the user's folder name and secrets hidden.
#[tauri::command]
fn diagnostic_report() -> String {
    push_log("INFO", "Rapport de diagnostic demandé");
    let header = logging::startup_lines(&startup_info());
    let today = fs::read_to_string(log_file_path()).unwrap_or_default();
    let home = std::env::var("USERPROFILE").ok().or_else(|| dirs::home_dir().map(|h| h.to_string_lossy().to_string())); // Linux: $HOME
    logging::diagnostic_report(&header, &logging::tail(&today, 400), home.as_deref())
}

#[tauri::command]
fn get_logs() -> Vec<String> {
    app_logs().lock().map(|l| l.clone()).unwrap_or_default()
}

#[tauri::command]
fn clear_logs() {
    if let Ok(mut logs) = app_logs().lock() { logs.clear(); }
}

#[tauri::command]
fn get_log_file_path() -> String {
    log_file_path().to_string_lossy().to_string()
}

#[tauri::command]
fn get_logs_directory() -> String {
    emuworld_base_dir().join("logs").to_string_lossy().to_string()
}

/// A path `open_path` may show: an existing file or folder inside the
/// EmuWorld folders (data, ROMs, emulators, covers), never a URL, a network
/// share, a `shell:` target or a path climbing out with `..`.
fn open_path_allowed(path: &str, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let lower = path.to_lowercase();
    if lower.starts_with("shell:") || lower.starts_with("\\\\") || lower.starts_with("http") || lower.starts_with("ftp") || lower.contains("..") {
        return Err("Type de chemin non autorisé".to_string());
    }
    let p = PathBuf::from(path);
    if !p.exists() {
        return Err("Ce chemin n'existe pas".to_string());
    }
    let canonical = fs::canonicalize(&p).unwrap_or(p.clone());
    let inside = roots.iter().any(|root| fs::canonicalize(root).map(|r| canonical.starts_with(&r)).unwrap_or(false));
    if !inside {
        return Err("Seuls les dossiers EmuWorld peuvent être ouverts".to_string());
    }
    Ok(p)
}

#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    push_log("INFO", &format!("Ouverture dans l'explorateur: {}", path));
    let config = get_config();
    let roots = [
        emuworld_base_dir(),
        PathBuf::from(&config.roms_directory),
        PathBuf::from(&config.emulators_directory),
        PathBuf::from(&config.covers_directory),
    ];
    let p = open_path_allowed(&path, &roots).map_err(|e| {
        push_log("WARN", &format!("Ouverture refusée ({}): {}", e, path));
        e
    })?;
    #[cfg(target_os = "windows")]
    let opener = "explorer";
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let opener = "xdg-open";
    Command::new(opener).arg(&p).spawn().map_err(|e| {
        push_log("ERROR", &format!("{} impossible à lancer: {}", opener, e));
        e.to_string()
    })?;
    Ok(())
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct RomHealthIssue {
    name: String,
    path: String,
    console: String,
    issue: String,
    size: u64,
    can_delete: bool,
    related_name: Option<String>,
    sha256: Option<String>,
}

fn rom_health_issue(
    rom: &RomFile,
    issue: &str,
    size: u64,
    can_delete: bool,
    related_name: Option<String>,
    sha256: Option<String>,
) -> RomHealthIssue {
    RomHealthIssue {
        name: rom.name.clone(),
        path: rom.path.clone(),
        console: rom.console.clone(),
        issue: issue.to_string(),
        size,
        can_delete,
        related_name,
        sha256,
    }
}

fn sha256_reader<R: std::io::Read>(mut reader: R) -> std::io::Result<String> {
    use sha2::Digest;

    let mut hasher = sha2::Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let bytes_read = reader.read(&mut buffer)?;
        if bytes_read == 0 {
            return Ok(format!("{:x}", hasher.finalize()));
        }
        hasher.update(&buffer[..bytes_read]);
    }
}

#[tauri::command]
fn check_roms_health() -> Result<Vec<RomHealthIssue>, String> {
    push_log("INFO", "Vérification intégrité des ROMs...");
    let config = get_config();
    let root = PathBuf::from(&config.roms_directory);
    if !root.is_dir() {
        let error = format!("Dossier ROMs introuvable: {}", config.roms_directory);
        push_log("ERROR", &error);
        return Err(error);
    }

    let roms = scan_roms(config.roms_directory.clone());
    let mut issues = Vec::new();
    let mut hashes = std::collections::HashMap::<String, Vec<(RomFile, u64)>>::new();

    for rom in &roms {
        let path = PathBuf::from(&rom.path);
        let metadata = match fs::metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) => {
                let issue = if error.kind() == std::io::ErrorKind::NotFound {
                    push_log("WARN", &format!("ROM introuvable pendant le contrôle: {}", path.display()));
                    "notFound"
                } else {
                    push_log("WARN", &format!("Lecture impossible pour {}: {}", path.display(), error));
                    "readError"
                };
                issues.push(rom_health_issue(&rom, issue, 0, false, None, None));
                continue;
            }
        };
        if !metadata.is_file() {
            push_log("WARN", &format!("Le chemin ROM ne pointe pas vers un fichier: {}", path.display()));
            issues.push(rom_health_issue(&rom, "notFile", metadata.len(), false, None, None));
            continue;
        }
        let size = metadata.len();
        if size == 0 {
            issues.push(rom_health_issue(&rom, "empty", size, true, None, None));
            continue;
        }
        if size < 100 && rom.extension != "a26" {
            issues.push(rom_health_issue(&rom, "suspect", size, false, None, None));
        }

        if rom.extension == "zip" {
            let archive_result = (|| -> Result<(), (&str, bool, String)> {
                let file = fs::File::open(&path)
                    .map_err(|error| ("readError", false, error.to_string()))?;
                let mut archive = zip::ZipArchive::new(file)
                    .map_err(|error| ("corrupt", true, error.to_string()))?;
                for index in 0..archive.len() {
                    let mut entry = archive.by_index(index)
                        .map_err(|error| ("corrupt", true, error.to_string()))?;
                    std::io::copy(&mut entry, &mut std::io::sink())
                        .map_err(|error| ("corrupt", false, error.to_string()))?;
                }
                Ok(())
            })();
            if let Err((issue, can_delete, error)) = archive_result {
                push_log("WARN", &format!("Vérification ZIP impossible pour {}: {}", path.display(), error));
                issues.push(rom_health_issue(&rom, issue, size, can_delete, None, None));
            }
        }

        let file = match fs::File::open(&path) {
            Ok(file) => file,
            Err(error) => {
                push_log("WARN", &format!("Impossible de calculer le SHA-256 de {}: {}", path.display(), error));
                issues.push(rom_health_issue(&rom, "readError", size, false, None, None));
                continue;
            }
        };
        let checksum = match sha256_reader(file) {
            Ok(checksum) => checksum,
            Err(error) => {
                push_log("WARN", &format!("Échec du calcul SHA-256 pour {}: {}", path.display(), error));
                issues.push(rom_health_issue(&rom, "readError", size, false, None, None));
                continue;
            }
        };
        hashes.entry(checksum).or_default().push((rom.clone(), size));
    }

    let mut hash_entries = hashes.into_iter().collect::<Vec<_>>();
    hash_entries.sort_by(|a, b| a.0.cmp(&b.0));
    for (checksum, mut matching_roms) in hash_entries {
        if matching_roms.len() < 2 {
            continue;
        }
        matching_roms.sort_by(|a, b| a.0.path.cmp(&b.0.path));
        let original = &matching_roms[0].0;
        for (duplicate, size) in matching_roms.iter().skip(1) {
            issues.push(rom_health_issue(
                duplicate,
                "duplicate",
                *size,
                false,
                Some(original.name.clone()),
                Some(checksum.clone()),
            ));
        }
    }
    push_log("INFO", &format!("ROM health check terminé: {} problème(s) détecté(s) sur {} ROMs", issues.len(), roms.len()));
    Ok(issues)
}

#[tauri::command]
fn delete_unhealthy_roms(paths: Vec<String>) -> Result<usize, String> {
    push_log("INFO", &format!("Suppression demandée de {} ROM(s) invalide(s)", paths.len()));
    let config = get_config();
    let roms_root = PathBuf::from(&config.roms_directory);
    let canonical_root = roms_root.canonicalize().map_err(|error| {
        let message = format!("Impossible de résoudre le dossier ROMs: {}", error);
        push_log("ERROR", &message);
        message
    })?;
    let mut deleted = 0;
    for raw_path in &paths {
        let path = PathBuf::from(raw_path);
        if !path.exists() {
            continue;
        }
        let canonical = path.canonicalize().map_err(|error| {
            let message = format!("Impossible de résoudre {}: {}", path.display(), error);
            push_log("ERROR", &message);
            message
        })?;
        if !canonical.starts_with(&canonical_root) || !canonical.is_file() {
            let message = format!("Suppression refusée pour {}", canonical.display());
            push_log("ERROR", &message);
            return Err(message);
        }
        fs::remove_file(&canonical).map_err(|error| {
            let message = format!("Échec de suppression de {}: {}", canonical.display(), error);
            push_log("ERROR", &message);
            message
        })?;
        deleted += 1;
    }
    push_log("INFO", &format!("Suppression des ROMs invalide(s) terminée: {} fichier(s) supprimé(s)", deleted));
    Ok(deleted)
}

#[cfg(test)]
mod rom_health_tests {
    use super::sha256_reader;
    use std::io::Cursor;

    #[test]
    fn calculates_sha256_fingerprint() {
        let checksum = sha256_reader(Cursor::new(b"abc")).unwrap();
        assert_eq!(
            checksum,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct EmulatorUpdate {
    id: String,
    name: String,
    current_version: String,
    latest_version: String,
    download_url: String,
}

#[tauri::command]
async fn check_emulator_updates() -> Result<Vec<EmulatorUpdate>, String> {
    push_log("INFO", "Vérification des mises à jour émulateurs...");
    let installed = get_installed_emulators();
    let catalog = emulators::get_catalog();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let mut updates = Vec::new();

    for emu in &catalog {
        if !installed.contains(&emu.id) { continue; }
        let source = match emulators::update_info(&emu.id) {
            Some(s) => s,
            None => continue,
        };

        match source {
            emulators::UpdateSource::GitHub(repo, catalog_ver) => {
                let current = get_installed_version(&emu.id).unwrap_or_else(|| catalog_ver.to_string());
                let current = current.as_str();
                let api_url = format!("https://api.github.com/repos/{}/releases/latest", repo);
                if let Ok(resp) = client.get(&api_url).header("User-Agent", "EmuWorld/2.0").send().await {
                    if let Ok(json) = resp.json::<serde_json::Value>().await {
                        if let Some(tag) = json["tag_name"].as_str() {
                            // "v1.2", "release-1.2" and shadPS4's "v.0.21.0" all mean their number.
                            let latest = tag.trim_start_matches('v').trim_start_matches('.').trim_start_matches("release-");
                            if latest != current && !latest.is_empty() {
                                match release_asset_for(&emu.download_url, catalog_ver, latest, &release_assets(&json), std::env::consts::OS) {
                                    Some((dl_url, _)) => updates.push(EmulatorUpdate { id: emu.id.clone(), name: emu.name.clone(), current_version: current.to_string(), latest_version: latest.to_string(), download_url: dl_url }),
                                    None => push_log("WARN", &format!("Mise à jour {} {} ignorée: aucun fichier reconnu pour ce système dans la release", emu.id, latest)),
                                }
                            }
                        }
                    }
                }
            }
            emulators::UpdateSource::Forgejo(api_url, catalog_ver) => {
                let current = get_installed_version(&emu.id).unwrap_or_else(|| catalog_ver.to_string());
                if let Ok(resp) = client.get(api_url).header("User-Agent", "EmuWorld/2.0").send().await {
                    if let Ok(json) = resp.json::<serde_json::Value>().await {
                        let releases = if json.is_array() { json.as_array().cloned().unwrap_or_default() } else { vec![json] };
                        if let Some(release) = releases.first() {
                            if let Some(tag) = release["tag_name"].as_str() {
                                if tag != current {
                                    match release_asset_for(&emu.download_url, catalog_ver, tag, &release_assets(release), std::env::consts::OS) {
                                        Some((dl_url, _)) => updates.push(EmulatorUpdate { id: emu.id.clone(), name: emu.name.clone(), current_version: current.to_string(), latest_version: tag.to_string(), download_url: dl_url }),
                                        None => push_log("WARN", &format!("Mise à jour {} {} ignorée: aucun fichier reconnu pour ce système dans la release", emu.id, tag)),
                                    }
                                }
                            }
                        }
                    }
                }
            }
            emulators::UpdateSource::DolphinEmu(catalog_ver) => {
                let current = get_installed_version(&emu.id).unwrap_or_else(|| catalog_ver.to_string());
                if let Ok(resp) = client.get("https://dolphin-emu.org/download/list/master/1/").header("User-Agent", "EmuWorld/2.0").send().await {
                    if let Ok(text) = resp.text().await {
                        if let Some(cap) = regex::Regex::new(r"Dolphin (\d+)").ok().and_then(|re| re.captures(&text)) {
                            let latest = cap.get(1).map(|m| m.as_str()).unwrap_or("");
                            if !latest.is_empty() && latest != current {
                                let dl_url = emulators::dolphin_download_url(latest, std::env::consts::OS);
                                updates.push(EmulatorUpdate { id: emu.id.clone(), name: emu.name.clone(), current_version: current.to_string(), latest_version: latest.to_string(), download_url: dl_url });
                            }
                        }
                    }
                }
            }
        }
    }
    push_log("INFO", &format!("Update check: {} mise(s) à jour disponible(s)", updates.len()));
    Ok(updates)
}

#[tauri::command]
fn save_emulator_version(emulator_id: String, version: String) -> Result<(), String> {
    push_log("INFO", &format!("Version enregistrée: {} {}", emulator_id, version));
    let path = emuworld_base_dir().join("emulator_versions.json");
    let mut versions: std::collections::HashMap<String, String> = if let Ok(data) = fs::read_to_string(&path) {
        serde_json::from_str(&data).unwrap_or_default()
    } else {
        std::collections::HashMap::new()
    };
    versions.insert(emulator_id, version);
    fs::write(&path, serde_json::to_string(&versions).unwrap_or_default()).map_err(|e| e.to_string())
}

fn get_installed_version(id: &str) -> Option<String> {
    let path = emuworld_base_dir().join("emulator_versions.json");
    let data = fs::read_to_string(&path).ok()?;
    let versions: std::collections::HashMap<String, String> = serde_json::from_str(&data).ok()?;
    versions.get(id).cloned()
}

#[tauri::command]
fn get_cover_url(game_name: String, console: String) -> Option<String> {
    let key = format!("{}::{}", console, game_name);
    let stored = cover_urls().lock().ok().and_then(|map| map.get(&key).cloned());
    // Only return URLs that Discord can display (libretro thumbnails, tinfoil).
    // Not iiDB assets: their terms forbid hotlinking direct asset URLs.
    if let Some(ref url) = stored {
        if url.contains("thumbnails.libretro.com") || url.contains("tinfoil.media") {
            return stored;
        }
    }
    // Fallback: try to construct a libretro URL from the cover filename
    let config = get_config();
    let safe_console = console.replace("/", "-");
    let covers_dir = PathBuf::from(&config.covers_directory).join(&safe_console);
    let norm_target = game_name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    if let Ok(entries) = std::fs::read_dir(&covers_dir) {
        for entry in entries.flatten() {
            if let Some(fname) = entry.file_name().to_str() {
                let lower = fname.to_lowercase();
                if lower.ends_with(".webp") || lower.ends_with(".png") {
                    let name_no_ext = lower.rsplit_once('.').map(|(n,_)| n).unwrap_or(&lower);
                    let norm = name_no_ext.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
                    if norm == norm_target || norm.contains(&norm_target) || norm_target.contains(&norm) {
                        let libretro_name = fname.rsplit_once('.').map(|(n,_)| n).unwrap_or(fname);
                        let systems: &[&str] = match console.as_str() {
                            "Wii U" => &["Nintendo - Wii U"],
                            "GameCube / Wii" | "Wii" => &["Nintendo - Wii"],
                            "Nintendo Switch" => &["Nintendo - Nintendo Switch"],
                            "Nintendo 3DS" => &["Nintendo - Nintendo 3DS"],
                            _ => &[],
                        };
                        if let Some(system) = systems.first() {
                            let url = format!("https://thumbnails.libretro.com/{}/Named_Boxarts/{}.png", urlencoding::encode(system), urlencoding::encode(libretro_name));
                            return Some(url);
                        }
                    }
                }
            }
        }
    }
    stored
}

static OAUTH_PORT: OnceLock<Mutex<u16>> = OnceLock::new();

fn oauth_port() -> &'static Mutex<u16> {
    OAUTH_PORT.get_or_init(|| Mutex::new(0))
}

/// Ports the OAuth loopback server tries, in order. Each one must be listed
/// in Supabase → Authentication → URL Configuration → Redirect URLs as
/// `http://127.0.0.1:<port>/callback`.
const OAUTH_PORTS: [u16; 5] = [17643, 17644, 17645, 17646, 17647];
/// How long the loopback server waits for the browser to come back.
const OAUTH_WAIT_SECS: u64 = 300;

#[derive(Debug, PartialEq)]
enum OAuthCallback {
    /// `?code=…` (PKCE): forwarded to the app as `emuworld://auth-callback?<query>`.
    Code(String),
    /// `?error=…`: the provider or Supabase refused; forwarded the same way so the UI can say why.
    Error(String),
    /// Anything else (favicon, stray request, implicit-flow tokens).
    Ignored,
}

/// Reads the request line of the browser's redirect. Only the PKCE `code` (or
/// an `error`) is accepted: a code is useless without the verifier kept by the
/// app, so a page that calls this port cannot log the user into another
/// account, unlike raw access tokens.
fn parse_oauth_callback(request: &str) -> OAuthCallback {
    let Some(path) = request.lines().next().and_then(|l| {
        let mut parts = l.split_whitespace();
        (parts.next() == Some("GET")).then(|| parts.next()).flatten()
    }) else {
        return OAuthCallback::Ignored;
    };
    let Some(query) = path.strip_prefix("/callback?") else { return OAuthCallback::Ignored };
    let keys: Vec<&str> = query.split('&').filter_map(|kv| kv.split('=').next()).collect();
    let clean = query.chars().all(|c| c.is_ascii_alphanumeric() || "-._~%+=&".contains(c));
    if !clean || query.len() > 2048 {
        OAuthCallback::Ignored
    } else if keys.contains(&"code") {
        OAuthCallback::Code(query.to_string())
    } else if keys.contains(&"error") {
        OAuthCallback::Error(query.to_string())
    } else {
        OAuthCallback::Ignored
    }
}

fn oauth_page(ok: bool) -> String {
    let (color, title, text) = if ok {
        ("#4ade80", "✅ Connecté ! · Signed in!", "Tu peux fermer cet onglet et revenir sur EmuWorld. · You can close this tab.")
    } else {
        ("#f87171", "❌ Connexion refusée · Sign-in failed", "Retourne sur EmuWorld pour voir le détail. · Go back to EmuWorld for details.")
    };
    let body = format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>EmuWorld</title><style>body{{background:#1e1f22;display:grid;place-items:center;min-height:100vh;margin:0;font-family:-apple-system,Segoe UI,sans-serif}}.card{{background:#2b2d31;border:1px solid rgba(255,255,255,.08);border-radius:16px;padding:40px;text-align:center;max-width:420px}}h2{{color:{};margin:0 0 8px}}p{{color:#9a9ca0;font-size:14px;margin:0}}</style></head><body><div class=\"card\"><h2>{}</h2><p>{}</p></div><script>setTimeout(()=>window.close(),1500)</script></body></html>",
        color, title, text
    );
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
}

/// Starts (or reuses) the loopback server that receives the OAuth redirect
/// and returns its port; the UI builds `http://127.0.0.1:<port>/callback`.
#[tauri::command]
async fn start_oauth_server(app_handle: tauri::AppHandle) -> Result<u16, String> {
    use std::net::TcpListener;
    use tauri::Emitter;

    // A previous sign-in attempt is still waiting: reuse it instead of
    // burning the next allowed port.
    {
        let running = *oauth_port().lock().unwrap();
        if running != 0 {
            push_log("INFO", &format!("OAuth: serveur local déjà à l'écoute sur le port {}", running));
            return Ok(running);
        }
    }

    let listener = OAUTH_PORTS
        .iter()
        .find_map(|p| TcpListener::bind(("127.0.0.1", *p)).ok())
        .ok_or_else(|| {
            push_log("ERROR", "OAuth: aucun port local libre (17643-17647)");
            "Aucun port local libre pour la connexion (17643-17647)".to_string()
        })?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    *oauth_port().lock().unwrap() = port;
    push_log("INFO", &format!("OAuth: serveur local à l'écoute sur 127.0.0.1:{}", port));

    let handle = app_handle.clone();
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(OAUTH_WAIT_SECS);
        let mut outcome = "délai dépassé";
        while std::time::Instant::now() < deadline {
            let (mut stream, _) = match listener.accept() {
                Ok(conn) => conn,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                    continue;
                }
                Err(e) => {
                    push_log("ERROR", &format!("OAuth: erreur du serveur local: {}", e));
                    outcome = "erreur";
                    break;
                }
            };
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]).to_string();
            match parse_oauth_callback(&request) {
                OAuthCallback::Code(query) => {
                    let _ = stream.write_all(oauth_page(true).as_bytes());
                    let _ = handle.emit("oauth-callback", format!("emuworld://auth-callback?{}", query));
                    push_log("INFO", "OAuth: code de connexion reçu par le serveur local");
                    outcome = "code reçu";
                    break;
                }
                OAuthCallback::Error(query) => {
                    let _ = stream.write_all(oauth_page(false).as_bytes());
                    let _ = handle.emit("oauth-callback", format!("emuworld://auth-callback?{}", query));
                    push_log("WARN", &format!("OAuth: connexion refusée par le fournisseur ({})", query.chars().take(200).collect::<String>()));
                    outcome = "refus";
                    break;
                }
                OAuthCallback::Ignored => {
                    let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
            }
        }
        *oauth_port().lock().unwrap() = 0;
        push_log("INFO", &format!("OAuth: serveur local du port {} arrêté ({})", port, outcome));
    });

    Ok(port)
}

#[tauri::command]
async fn create_overlay_window(app_handle: tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager;
    use tauri::WebviewWindowBuilder;

    if app_handle.get_webview_window("overlay").is_some() {
        return Ok(());
    }

    let url = tauri::WebviewUrl::App("index.html?overlay=1".into());
    let builder = WebviewWindowBuilder::new(&app_handle, "overlay", url)
        .title("EmuWorld Overlay")
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .fullscreen(true)
        .skip_taskbar(true)
        .focused(true);

    builder.build().map_err(|e| e.to_string())?;
    push_log("INFO", "Overlay window created");
    Ok(())
}

#[tauri::command]
fn close_overlay_window(app_handle: tauri::AppHandle) -> Result<(), String> {
    use tauri::Manager;
    if let Some(win) = app_handle.get_webview_window("overlay") {
        win.close().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn export_config() -> Result<String, String> {
    push_log("INFO", "Export de la configuration complète");
    let export = FullExport {
        config: get_config(),
        playtime: playtime::load()?,
    };
    serde_json::to_string_pretty(&export).map_err(|e| e.to_string())
}

#[tauri::command]
fn read_text_file(path: String) -> Result<String, String> {
    let p = PathBuf::from(&path);
    if p.extension().and_then(|e| e.to_str()) != Some("json") {
        return Err("Only .json files can be read".to_string());
    }
    if path.contains("..") {
        return Err("Path traversal not allowed".to_string());
    }
    std::fs::read_to_string(&path).map_err(|e| format!("Cannot read {}: {}", path, e))
}

#[tauri::command]
fn import_config(json: String) -> Result<(), String> {
    push_log("INFO", "Import de configuration depuis JSON");
    let imported: FullExport = serde_json::from_str(&json).map_err(|e| format!("JSON invalide: {}", e))?;
    save_config(imported.config)?;
    playtime::overwrite(imported.playtime)?;
    push_log("INFO", "Configuration importée avec succès");
    Ok(())
}

pub fn run() {
    // A panic goes to the log file with where it happened, then on as usual.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let message = payload.downcast_ref::<&str>().map(|s| s.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "?".to_string());
        push_log("ERROR", &logging::panic_line(&message, info.location().map(|l| (l.file(), l.line()))));
        default_hook(info);
    }));
    tauri::Builder::default()
        .manage(discord_rpc::RpcState::new())
        .manage(Mutex::new(CurrentPlayingState::default()))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            for mut arg in argv {
                arg = arg.trim_matches('"').to_string();
                if arg.starts_with("emuworld://") {
                    let _ = app.emit("oauth-callback", arg);
                }
            }
        }))
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            log_startup();
            #[cfg(desktop)]
            {
                use tauri_plugin_deep_link::DeepLinkExt;

                // Register `emuworld://` with the OS at runtime. The scheme is
                // declared in tauri.conf.json but on Windows in dev mode the
                // installer step is skipped — without this the browser can't
                // hand the callback back to us after OAuth.
                if let Err(e) = app.deep_link().register_all() {
                    eprintln!("[deep-link] register_all failed: {}", e);
                }

                let handle = app.handle().clone();
                app.deep_link().on_open_url(move |event| {
                    if let Some(url) = event.urls().first() {
                        push_log("INFO", "OAuth: lien emuworld:// reçu");
                        let _ = handle.emit("oauth-callback", url.to_string());
                    }
                });

                // Start gamepad polling thread
                let gamepad_handle = app.handle().clone();
                gamepad::start_gamepad_thread(gamepad_handle);

                // Register global Ctrl+F12 for screenshots (works even when game is focused)
                use tauri_plugin_global_shortcut::GlobalShortcutExt;
                let shortcut_handle = app.handle().clone();
                app.global_shortcut().on_shortcut("ctrl+f12", move |_app, _shortcut, event| {
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        use tauri::Manager;
                        let (game_name, console) = {
                            let state = shortcut_handle.state::<Mutex<CurrentPlayingState>>();
                            let s = state.lock().unwrap();
                            (s.game_name.clone(), s.console.clone())
                        };
                        if let (Some(name), Some(cons)) = (game_name, console) {
                            match take_screenshot(name, cons) {
                                Ok(_) => { let _ = shortcut_handle.emit("screenshot-taken", "ok"); }
                                Err(e) => { let _ = shortcut_handle.emit("screenshot-error", e); }
                            }
                        } else {
                            let _ = shortcut_handle.emit("screenshot-error", "no_game_running");
                        }
                    }
                }).map_err(|e| eprintln!("[global-shortcut] failed: {}", e)).ok();

                // Low-level keyboard hook for Shift+Tab overlay (works even in fullscreen)
                let overlay_handle = app.handle().clone();
                std::thread::spawn(move || {
                    start_keyboard_hook(overlay_handle);
                });

                // Recover orphaned game session (EmuWorld was killed while a game was running)
                let session_file = emuworld_base_dir().join("current_session.json");
                if session_file.exists() {
                    if let Ok(content) = fs::read_to_string(&session_file) {
                        if let Ok(session) = serde_json::from_str::<serde_json::Value>(&content) {
                            let game = session["game"].as_str().unwrap_or_default().to_string();
                            let console = session["console"].as_str().unwrap_or_default().to_string();
                            let emulator = session["emulator"].as_str().unwrap_or_default().to_string();
                            let start_epoch = session["start_epoch"].as_u64().unwrap_or(0);
                            let elapsed = orphan_session_seconds(&session);
                            if start_epoch > 0 && !game.is_empty() {
                                if elapsed >= 3 {
                                    match playtime::record_session(&console, &game, elapsed, &emulator) {
                                        Ok(()) => push_log("INFO", &format!("Session orpheline récupérée : {} — {}s", game, elapsed)),
                                        Err(e) => push_log("ERROR", &format!("Session orpheline non enregistrée ({}): {}", game, e)),
                                    }
                                    sessions::record_started(&console, &game, elapsed, &emulator, start_epoch);
                                } else {
                                    push_log("WARN", &format!("Session orpheline ignorée (durée inconnue) : {}", game));
                                }
                            }
                        }
                    }
                    let _ = fs::remove_file(&session_file);
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            mods::mods_overview,
            mods::mods_link_title,
            mods::mods_search_games,
            mods::mods_list,
            mods::mods_detail,
            mods::mods_install,
            mods::mods_choose_variant,
            mods::mods_cancel_install,
            mods::mods_set_enabled,
            mods::mods_set_cheat,
            mods::mods_uninstall,
            get_config,
            savestates::list_save_states,
            iidb_api::set_iidb_api_key,
            iidb_api::get_iidb_status,
            iidb_api::clear_iidb_api_key,
            iidb_api::iidb_cover_choices,
            steamgriddb::set_sgdb_api_key,
            steamgriddb::get_sgdb_status,
            steamgriddb::clear_sgdb_api_key,
            steamgriddb::sgdb_cover_choices,
            sessions::get_sessions,
            set_cover_from_url,
            set_cover_from_file,
            savestates::rename_save_state,
            savestates::duplicate_save_state,
            savestates::delete_save_state,
            savestates::read_save_state,
            savestates::import_save_state,
            log_event,
            is_portable_mode,
            save_config,
            get_emulator_catalog,
            get_installed_emulators,
            install_emulator,
            uninstall_emulator,
            update_emulator,
            launch_emulator,
            scan_roms,
            cancel_scan,
            fetch_boxart,
            search_rom_store,
            get_store_consoles,
            get_featured_games,
            download_rom,
            delete_rom,
            get_rgs_constructeurs,
            get_rgs_consoles,
            get_rgs_liens,
            search_rgs,
            scrape_1fichier_dir,
            resolve_1fichier_names,
            download_1fichier,
            cancel_download,
            finalize_rgs_import,
            get_vimm_consoles,
            browse_vimm,
            search_vimm,
            download_vimm_rom,
            get_playtime,
            toggle_favorite,
            set_game_rating,
            set_game_notes,
            create_collection,
            delete_collection,
            rename_collection,
            add_to_collection,
            remove_from_collection,
            get_profile_stats,
            clear_playtime,
            overwrite_playtime,
            clear_cover_cache,
            get_achievements,
            get_achievement_rank,
            check_achievements,
            unlock_achievement,
            save_ra_credentials,
            get_ra_credentials,
            get_ra_game_progress,
            get_ra_completed_games,
            ra_login,
            configure_ra_emulators,
            download_ra_cores,
            save_b2_config,
            get_b2_config,
            scan_local_saves,
            backup_saves_to_cloud,
            list_cloud_backups,
            restore_cloud_backup,
            delete_cloud_backup,
            discord_rpc::discord_set_idle,
            discord_rpc::discord_set_playing,
            discord_rpc::discord_clear,
            get_logs,
            diagnostic_report,
            clear_logs,
            get_cover_url,
            check_roms_health,
            delete_unhealthy_roms,
            check_emulator_updates,
            get_log_file_path,
            get_logs_directory,
            save_emulator_version,
            open_path,
            netplay::launch_netplay,
            netplay::find_netplay_session,
            netplay::netplay_emulators,
            speedrun::get_speedrun,
            speedrun::save_speedrun,
            speedrun::open_speedrun_window,
            speedrun::close_speedrun_window,
            start_oauth_server,
            create_overlay_window,
            perf::get_game_perf,
            close_overlay_window,
            export_config,
            import_config,
            read_text_file,
            watch_roms_directory,
            set_current_playing,
            get_current_playing,
            take_screenshot,
            migrate_covers_to_webp,
            get_screenshots,
            get_all_screenshots,
            delete_screenshot,
            clear_achievements,
            overwrite_achievements,
            fetch_game_guide_data,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                use tauri::Emitter;
                let _ = window.emit("app-closing", ());
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
        })
        .build(tauri::generate_context!())
        .expect("error while running EmuWorld")
        .run(|_app, event| {
            if let tauri::RunEvent::Exit = event {
                push_log("INFO", "===== EmuWorld fermé =====");
            }
        });
}

#[cfg(test)]
mod tests {
    fn config_test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("emuworld-config-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_config_field_with_an_odd_value_keeps_the_other_settings() {
        let dir = config_test_dir("field");
        let path = dir.join("config.json");
        fs::write(&path, r#"{"roms_directory":"D:\\Jeux","emulators_directory":"D:\\Emus","covers_directory":"D:\\Covers","bandwidth_limit_kbps":-5,"fps_counter":"oui"}"#).unwrap();
        let config = super::load_config_file(&path);
        fs::remove_dir_all(&dir).ok();
        assert_eq!(config.roms_directory, "D:\\Jeux");
        assert_eq!(config.emulators_directory, "D:\\Emus");
        assert_eq!(config.bandwidth_limit_kbps, 0);
        assert_eq!(config.fps_counter, None);
    }

    #[test]
    fn a_broken_config_is_kept_aside_before_the_defaults_are_used() {
        let dir = config_test_dir("broken");
        let path = dir.join("config.json");
        let broken = br#"{"roms_directory":"D:\Jeux","emulators_dir"#;
        fs::write(&path, broken).unwrap();
        let config = super::load_config_file(&path);
        let kept = fs::read(dir.join("config.json.corrupt"));
        fs::remove_dir_all(&dir).ok();
        assert_eq!(config.roms_directory, AppConfig::default().roms_directory);
        assert_eq!(kept.unwrap(), broken.to_vec());
    }

    #[test]
    fn a_config_with_a_bom_still_loads() {
        let dir = config_test_dir("bom");
        let path = dir.join("config.json");
        fs::write(&path, "\u{feff}{\"roms_directory\":\"R\",\"emulators_directory\":\"E\",\"covers_directory\":\"C\"}").unwrap();
        let config = super::load_config_file(&path);
        fs::remove_dir_all(&dir).ok();
        assert_eq!(config.roms_directory, "R");
    }

    #[test]
    fn xemu_config_survives_an_apostrophe_and_keeps_the_user_settings() {
        let files = [("dvd_path", r"D:\Roms\Xbox\Tony Hawk's Pro Skater 2X.iso".to_string()), ("bootrom_path", r"C:\x\mcpx_1.0.bin".to_string())];
        let existing = "[general]\nshow_welcome = false\n\n[display.window]\nfullscreen_on_startup = true\n\n[sys]\nmem_limit = '64'\n\n[sys.files]\ndvd_path = 'old.iso'\n";
        let out = super::xemu_toml(existing, &files).unwrap();
        let doc: toml_edit::DocumentMut = out.parse().expect("xemu.toml must stay valid TOML");
        assert_eq!(doc["sys"]["files"]["dvd_path"].as_str(), Some(r"D:\Roms\Xbox\Tony Hawk's Pro Skater 2X.iso"));
        assert_eq!(doc["sys"]["files"]["bootrom_path"].as_str(), Some(r"C:\x\mcpx_1.0.bin"));
        assert_eq!(doc["sys"]["mem_limit"].as_str(), Some("64"));
        assert_eq!(doc["display"]["window"]["fullscreen_on_startup"].as_bool(), Some(true));
        // A first config skips the welcome screen; a broken one is left alone.
        let first: toml_edit::DocumentMut = super::xemu_toml("", &files).unwrap().parse().unwrap();
        assert_eq!(first["general"]["show_welcome"].as_bool(), Some(false));
        assert_eq!(first["general"]["ui"]["fit"].as_str(), Some("stretch"));
        assert_eq!(first["sys"]["mem_limit"].as_str(), Some("128"));
        assert!(super::xemu_toml("[sys\nbroken", &files).is_err());
    }

    #[test]
    fn head_bytes_never_cuts_a_character() {
        assert_eq!(super::head_bytes("abc", 10), "abc");
        assert_eq!(super::head_bytes("abcé", 4), "abc");
        assert_eq!(super::head_bytes("abcé", 5), "abcé");
        assert_eq!(super::head_bytes("日本", 4), "日");
        assert_eq!(super::head_bytes("", 3), "");
    }

    #[test]
    fn vimm_page_reports_the_human_check_instead_of_a_missing_media_id() {
        // What vimm.net/vault/<id> returns to automated requests since 11/2026.
        let challenge = r#"<html><body><main>
            <p id="turnstile-message">Checking if you are human.</p>
            <form id="turnstile-form" action="/vault/64460" method="POST">
              <div class="cf-turnstile" data-sitekey="x"></div>
            </form></main></body></html>"#;
        assert_eq!(super::parse_vimm_game_page(challenge), Err(super::VIMM_HUMAN_CHECK.to_string()));

        let normal = r#"<form id="dl_form" action="//dl2.vimm.net/" method="POST">
            <input type="hidden" name="mediaId" value="98765"></form>"#;
        assert_eq!(super::parse_vimm_game_page(normal), Ok(("98765".to_string(), "dl2.vimm.net".to_string())));
        // The form's current name (11/2026).
        let renamed = r#"<form id="dl-form" action="//dl4.vimm.net/" method="POST">
            <input type="hidden" name="mediaId" value="71334"></form>"#;
        assert_eq!(super::parse_vimm_game_page(renamed), Ok(("71334".to_string(), "dl4.vimm.net".to_string())));
        assert!(super::VIMM_AUTO_DOWNLOAD_JS.contains("'dl-form'"));

        assert_eq!(super::parse_vimm_game_page("<html></html>"),
            Err("Could not find mediaId on Vimm page".to_string()));
    }

    #[test]
    fn vimm_window_only_shows_vimm_and_its_check() {
        let ok = |u: &str| super::vimm_window_allows(&u.parse().unwrap());
        assert!(ok("https://vimm.net/vault/64460"));
        assert!(ok("https://dl3.vimm.net/?mediaId=1"));
        assert!(ok("https://challenges.cloudflare.com/cdn-cgi/challenge-platform/x"));
        assert!(ok("about:blank"));
        assert!(ok("about:srcdoc"), "Cloudflare's frames under Linux's WebKitGTK");
        assert!(!ok("about:config"));
        assert!(!ok("http://vimm.net/vault/1"), "plain http");
        assert!(!ok("https://vimm.net.evil.com/"));
        assert!(!ok("https://notvimm.net/"));
        assert!(!ok("https://ads.example.com/"));
        assert!(!ok("file:///C:/Windows/win.ini"));
    }

    #[test]
    fn vimm_window_logs_readable_urls_without_tokens() {
        let log = |u: &str| super::vimm_log_url(&u.parse().unwrap());
        assert_eq!(log("about:srcdoc"), "about:srcdoc");
        assert_eq!(log("https://dl3.vimm.net/download?mediaId=1&token=secret"), "https://dl3.vimm.net/download");
    }

    #[test]
    fn a_vimm_extraction_says_how_it_ended() {
        let (level, line) = super::vimm_extraction_report("Jeu.7z", &Ok(true), 42);
        assert_eq!(level, "INFO");
        assert!(line.contains("terminée en 42 s") && line.contains("Jeu.7z"), "{}", line);
        let (level, line) = super::vimm_extraction_report("Jeu.7z", &Err("disque plein".into()), 3);
        assert_eq!(level, "ERROR");
        assert!(line.contains("disque plein") && line.contains("conservée"), "{}", line);
        assert_eq!(super::vimm_extraction_report("Jeu.zip", &Ok(false), 0).0, "WARN");
    }

    #[test]
    fn an_empty_vimm_search_is_no_result_not_an_error() {
        assert_eq!(super::vimm_search_outcome(404), Ok(false));
        assert_eq!(super::vimm_search_outcome(200), Ok(true));
        assert!(super::vimm_search_outcome(503).is_err());
    }

    #[test]
    fn vimm_window_tells_when_the_server_sends_no_file() {
        let server = |u: &str| super::is_vimm_download_server(&u.parse().unwrap());
        assert!(server("https://dl3.vimm.net/"));
        assert!(server("https://dl2.vimm.net/?mediaId=1"));
        assert!(!server("https://vimm.net/vault/86322"));
        assert!(!server("https://dl3.vimm.net.evil.com/"));
        assert!(!server("http://dl3.vimm.net/"));

        let t0 = std::time::Instant::now();
        let after = |s: u64| t0 + std::time::Duration::from_secs(s);
        assert!(!super::vimm_sent_no_file(None, false, after(60)), "not on the server yet (human check)");
        assert!(!super::vimm_sent_no_file(Some(t0), false, after(10)), "still waiting");
        assert!(super::vimm_sent_no_file(Some(t0), false, after(15)));
        assert!(!super::vimm_sent_no_file(Some(t0), true, after(60)), "the file is coming");
    }

    #[test]
    fn vimm_window_downloads_stay_in_the_console_folder() {
        let dir = std::path::Path::new("C:/ROMs/Wii");
        let dest = |s: &str| super::vimm_window_destination(dir, std::path::Path::new(s), "Super Mario Galaxy", "64460");
        assert_eq!(dest("C:/Users/x/Downloads/Super Mario Galaxy (USA).7z"), dir.join("Super Mario Galaxy (USA).7z"));
        // No usable name: falls back to the game's name.
        assert_eq!(dest(""), dir.join("Super_Mario_Galaxy.zip"));
        assert_eq!(dest("C:/x/a:b*?.zip"), dir.join("ab.zip"));
        assert!(dest("..\\..\\evil.exe").starts_with(dir));
    }

    #[test]
    fn browser_download_bytes_counts_the_unfinished_file() {
        let dir = std::env::temp_dir().join(format!("emuworld_crdl_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("game.7z");
        assert_eq!(super::browser_download_bytes(&target), 0);
        std::fs::write(dir.join("Unconfirmed 123.crdownload"), vec![0u8; 300]).unwrap();
        assert_eq!(super::browser_download_bytes(&target), 300);
        std::fs::write(&target, vec![0u8; 500]).unwrap();
        assert_eq!(super::browser_download_bytes(&target), 500);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_vimm_window_gets_no_ipc_access() {
        // It shows a remote site: no capability may cover its windows.
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let caps: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(entry.path()).unwrap()).unwrap();
            for w in caps["windows"].as_array().unwrap() {
                let w = w.as_str().unwrap();
                assert!(!w.contains('*') && !w.starts_with("vimm"), "{name}: window {w} would cover the Vimm window");
            }
            assert!(caps.get("remote").is_none(), "{name}: no remote URL may get IPC");
        }
    }

    #[test]
    fn never_calls_iidb_outside_its_official_api() {
        // iiDB's terms (section 8): automated access only through the
        // documented API (iidb-api.iisu.network, user API key). The website's
        // internal endpoint and direct asset URLs must not be used.
        for (name, src) in [("lib.rs", include_str!("lib.rs")), ("iidb.rs", include_str!("iidb.rs"))] {
            let forbidden = ["iidb.iisu.network/api/", "parents/search/enriched"];
            for f in forbidden {
                let hits = src.lines().filter(|l| l.contains(f) && !l.contains("forbidden")).count();
                assert_eq!(hits, 0, "{name} still references {f}");
            }
        }
    }

    #[test]
    fn switch_icons_come_from_nlib_by_title_id() {
        assert_eq!(
            super::nlib_icon_url("010048701995e000").as_deref(),
            Some("https://api.nlib.cc/nx/010048701995E000/icon/512/512")
        );
        assert_eq!(super::nlib_icon_url("0100"), None);
        // Names without an id still resolve through the known titles.
        let sword = super::resolve_title_id("Pokemon Sword V1.3.2 Incl. 2 Dlcs Eur SuperXCi - kaze-nico");
        assert_eq!(sword.as_deref(), Some("0100ABF008968000"));
        assert!(super::nlib_icon_url(&sword.unwrap()).is_some());
        assert_eq!(super::nlib_icon_url("010048701995E00/"), None, "only a 16-digit hex id ends up in the URL");
    }

    #[test]
    fn cover_lookups_never_run_more_than_the_limit_at_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap();
        let running = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        rt.block_on(async {
            let tasks: Vec<_> = (0..60)
                .map(|_| {
                    let (running, peak) = (running.clone(), peak.clone());
                    tokio::spawn(async move {
                        let _slot = super::cover_fetch_slots().acquire().await.unwrap();
                        let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(now, Ordering::SeqCst);
                        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                        running.fetch_sub(1, Ordering::SeqCst);
                    })
                })
                .collect();
            for t in tasks {
                t.await.unwrap();
            }
        });
        assert!(peak.load(Ordering::SeqCst) <= super::COVER_FETCH_CONCURRENCY);
        assert!(peak.load(Ordering::SeqCst) > 1, "lookups still run in parallel");
    }

    #[test]
    fn oauth_loopback_only_accepts_a_pkce_code_or_an_error() {
        use super::{parse_oauth_callback, OAuthCallback};
        assert_eq!(
            parse_oauth_callback("GET /callback?code=3f2a-91bc HTTP/1.1\r\nHost: 127.0.0.1:17643\r\n\r\n"),
            OAuthCallback::Code("code=3f2a-91bc".into())
        );
        assert_eq!(
            parse_oauth_callback("GET /callback?error=access_denied&error_description=User+cancelled HTTP/1.1\r\n"),
            OAuthCallback::Error("error=access_denied&error_description=User+cancelled".into())
        );
        // Raw tokens (implicit flow) would let any page log the app into another account.
        assert_eq!(parse_oauth_callback("GET /callback?access_token=x&refresh_token=y HTTP/1.1\r\n"), OAuthCallback::Ignored);
        assert_eq!(parse_oauth_callback("GET /token?access_token=x HTTP/1.1\r\n"), OAuthCallback::Ignored);
        assert_eq!(parse_oauth_callback("GET /favicon.ico HTTP/1.1\r\n"), OAuthCallback::Ignored);
        assert_eq!(parse_oauth_callback("POST /callback?code=1 HTTP/1.1\r\n"), OAuthCallback::Ignored);
        assert_eq!(parse_oauth_callback("GET /callback?code=<script> HTTP/1.1\r\n"), OAuthCallback::Ignored);
        assert_eq!(parse_oauth_callback(""), OAuthCallback::Ignored);
    }

    #[test]
    fn ui_log_lines_cannot_forge_entries() {
        let (level, msg) = super::sanitize_ui_log("ERROR", "upload failed");
        assert_eq!((level, msg.as_str()), ("ERROR", "[UI] upload failed"));
        let (level, msg) = super::sanitize_ui_log("CRITICAL", "a\n[ERROR] fake line");
        assert_eq!(level, "INFO");
        assert!(!msg.contains('\n'));
        assert_eq!(super::sanitize_ui_log("INFO", &"x".repeat(2000)).1.chars().count(), 505);
    }

    #[test]
    fn retroarch_cfg_values_replace_exact_keys_only() {
        let cfg = "video_fullscreen_x = \"1920\"\nvideo_fullscreen = \"false\"\nrewind_enable=\"false\"\ninput_rewind = \"r\"";
        let values = [("video_fullscreen", "true"), ("rewind_enable", "true"), ("pause_nonactive", "false")];
        let out = super::set_retroarch_cfg_values(cfg, &values);
        assert_eq!(
            out,
            "video_fullscreen_x = \"1920\"\nvideo_fullscreen = \"true\"\nrewind_enable = \"true\"\ninput_rewind = \"r\"\npause_nonactive = \"false\"\n"
        );
        // Writing the same values again changes nothing (no duplicated lines).
        assert_eq!(super::set_retroarch_cfg_values(&out, &values), out);
    }

    #[test]
    fn retroarch_rewind_follows_the_setting() {
        let rewind = |s: Option<bool>| {
            super::retroarch_launch_settings(s, None).into_iter().find(|(k, _)| *k == "rewind_enable").map(|(_, v)| v)
        };
        assert_eq!(rewind(None), None, "never touch a rewind setting the user made in RetroArch");
        assert_eq!(rewind(Some(true)), Some("true"));
        assert_eq!(rewind(Some(false)), Some("false"));
    }

    #[test]
    fn retroarch_fps_follows_the_setting() {
        let fps = |s: Option<bool>| super::retroarch_launch_settings(None, s).into_iter().find(|(k, _)| *k == "fps_show").map(|(_, v)| v);
        assert_eq!(fps(None), None);
        assert_eq!(fps(Some(true)), Some("true"));
        assert_eq!(fps(Some(false)), Some("false"));
    }

    #[test]
    fn config_without_fps_field_still_loads() {
        let old = r#"{"roms_directory":"D:\\Roms","emulators_directory":"C:\\Emu","covers_directory":"C:\\Covers"}"#;
        let cfg: super::AppConfig = serde_json::from_str(old).unwrap();
        assert_eq!(cfg.fps_counter, None);
    }

    #[test]
    fn config_without_rewind_field_still_loads() {
        let old = r#"{"roms_directory":"D:\\Roms","emulators_directory":"C:\\Emu","covers_directory":"C:\\Covers"}"#;
        let cfg: super::AppConfig = serde_json::from_str(old).unwrap();
        assert_eq!(cfg.retroarch_rewind, None);
    }

    use super::*;

    #[test]
    fn content_disposition_plain_quoted() {
        assert_eq!(
            filename_from_content_disposition(r#"attachment; filename="Zelda (Europe).7z""#).as_deref(),
            Some("Zelda (Europe).7z")
        );
    }

    #[test]
    fn content_disposition_both_forms_prefers_extended() {
        // The old parser returned `Zelda.7z"; filename*=UTF-8''Zelda.7z` here.
        let h = r#"attachment; filename="Zelda.7z"; filename*=UTF-8''Zelda%20Twilight.7z"#;
        assert_eq!(filename_from_content_disposition(h).as_deref(), Some("Zelda Twilight.7z"));
    }

    #[test]
    fn content_disposition_unquoted_and_case() {
        assert_eq!(
            filename_from_content_disposition("Attachment; FileName=game.iso").as_deref(),
            Some("game.iso")
        );
    }

    #[test]
    fn content_disposition_blocks_traversal() {
        let h = r#"attachment; filename="..\..\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\evil.bat""#;
        assert_eq!(filename_from_content_disposition(h).as_deref(), Some("evil.bat"));
        assert_eq!(filename_from_content_disposition(r#"attachment; filename="..""#), None);
        assert_eq!(filename_from_content_disposition("attachment"), None);
    }

    #[test]
    fn safe_file_name_strips_illegal_chars() {
        assert_eq!(safe_file_name("a:b*c?.iso").as_deref(), Some("abc.iso"));
        assert_eq!(safe_file_name("disc/game.iso").as_deref(), Some("game.iso"));
        assert_eq!(safe_file_name("   "), None);
    }

    #[test]
    fn dlc_filter_matches_whole_words_only() {
        assert!(is_update_or_dlc("Zelda BOTW [Update]", "nsp"));
        assert!(is_update_or_dlc("Mario Kart 8 DLC Pack", "nsp"));
        assert!(is_update_or_dlc("Game (Patch 1.2)", "iso"));
        assert!(!is_update_or_dlc("Dispatch", "nsp"));
        assert!(!is_update_or_dlc("Patchwork Heroes (Europe)", "iso"));
        assert!(!is_update_or_dlc("Pokemon Sword Incl. 2 DLCs", "nsp"));
    }

    #[test]
    fn partial_download_is_removed_unless_committed() {
        let dir = std::env::temp_dir().join(format!("emuworld_partial_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("game.iso");

        let p = PartialDownload::new(&dest);
        fs::write(p.path(), b"half").unwrap();
        let part_path = p.path().to_path_buf();
        drop(p);
        assert!(!part_path.exists(), "a failed download must not leave a .part file");
        assert!(!dest.exists());

        let p = PartialDownload::new(&dest);
        fs::write(p.path(), b"full").unwrap();
        p.commit(&dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"full");

        fs::remove_dir_all(&dir).ok();
    }

    /// Builds a throw-away ROM library on disk and returns its root.
    #[test]
    fn only_roms_inside_the_library_can_be_deleted() {
        let root = fake_library("delete_guard", &["Roms/NES/smb3.nes", "Other/secret.txt"]);
        let roms = root.join("Roms");
        assert!(rom_inside_library(&roms.join("NES").join("smb3.nes"), &roms));
        assert!(!rom_inside_library(&root.join("Other").join("secret.txt"), &roms));
        assert!(!rom_inside_library(&roms.join("NES").join("..").join("..").join("Other").join("secret.txt"), &roms));
        assert!(!rom_inside_library(&roms.join("NES"), &roms), "a folder is not a ROM");
        // A library folder that can't be resolved refuses everything.
        assert!(!rom_inside_library(&root.join("Other").join("secret.txt"), &root.join("missing")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn archive_entries_stay_inside_the_destination() {
        let dest = std::path::Path::new("C:\\Roms\\Switch");
        assert_eq!(archive_entry_path(dest, "game/disc.iso"), Some(dest.join("game").join("disc.iso")));
        assert_eq!(archive_entry_path(dest, ".\\a\\b.bin"), Some(dest.join("a").join("b.bin")));
        for evil in ["../evil.bat", "a/../../evil.bat", "..\\..\\AppData\\Startup\\x.bat", "C:\\Windows\\x.dll", "C:x.dll", "", "./", "/"] {
            assert_eq!(archive_entry_path(dest, evil), None, "{evil:?} must be refused");
        }
        // A leading slash only means "from the archive root".
        assert_eq!(archive_entry_path(dest, "/rom.nes"), Some(dest.join("rom.nes")));
    }

    #[test]
    fn a_crafted_7z_cannot_write_outside_its_folder() {
        use sevenz_rust::{SevenZArchiveEntry, SevenZWriter};
        let root = std::env::temp_dir().join(format!("emuworld_7z_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let out = root.join("out");
        fs::create_dir_all(&out).unwrap();
        let archive = root.join("evil.7z");
        let mut w = SevenZWriter::create(&archive).unwrap();
        for (name, body) in [("../escaped.txt", "pwned"), ("game/rom.nes", "rom"), ("..\\escaped2.txt", "pwned")] {
            let mut entry = SevenZArchiveEntry::new();
            entry.name = name.to_string();
            w.push_archive_entry(entry, Some(Cursor::new(body.as_bytes().to_vec()))).unwrap();
        }
        w.finish().unwrap();

        decompress_7z_safely(&archive, &out).unwrap();
        assert!(!root.join("escaped.txt").exists() && !root.join("escaped2.txt").exists(), "nothing written outside");
        assert_eq!(fs::read_to_string(out.join("game").join("rom.nes")).unwrap(), "rom", "safe entries still extracted");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn commands_that_build_a_window_are_async() {
        // Tauri on Windows: a synchronous command creating a window
        // deadlocks the main thread; the whole UI then stops answering.
        for (file, src) in [("lib.rs", include_str!("lib.rs")), ("speedrun.rs", include_str!("speedrun.rs"))] {
            for chunk in src.split("#[tauri::command]").skip(1) {
                let body = chunk.split("
}
").next().unwrap_or(chunk);
                let signature = chunk.lines().find(|l| l.contains("fn ")).unwrap_or("");
                if body.contains(&["WebviewWindowBuilder", "::new"].concat()) {
                    assert!(signature.contains("async fn"), "{file}: make this command async: {signature}");
                }
            }
        }
    }

    #[test]
    fn cover_files_must_be_images_of_a_sane_size() {
        let dir = std::env::temp_dir().join(format!("emuworld_cover_file_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("box.JPG"), b"jpeg bytes").unwrap();
        fs::write(dir.join("notes.txt"), b"text").unwrap();
        assert_eq!(read_cover_file(&dir.join("box.JPG")).unwrap(), b"jpeg bytes");
        assert!(read_cover_file(&dir.join("notes.txt")).unwrap_err().contains("Format"));
        assert!(read_cover_file(&dir.join("missing.png")).is_err());
        let big = fs::File::create(dir.join("huge.png")).unwrap();
        big.set_len(MAX_COVER_FILE_BYTES + 1).unwrap();
        drop(big);
        assert!(read_cover_file(&dir.join("huge.png")).unwrap_err().contains("25 Mo"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_chosen_cover_replaces_the_cached_one() {
        let dir = std::env::temp_dir().join(format!("emuworld_cover_pick_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Celeste [01002B30028F6000].png"), b"old png").unwrap();
        fs::write(dir.join("Celeste [01002B30028F6000].webp"), b"old webp").unwrap();
        fs::write(dir.join("Celeste 2.webp"), b"another game").unwrap();
        let mut png = Vec::new();
        image::RgbImage::from_pixel(4, 6, image::Rgb([200, 30, 30]))
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let data_url = replace_cached_cover(&dir, "Celeste [01002B30028F6000]", &png).expect("saved");
        assert!(data_url.starts_with("data:image/webp;base64,"));
        let mut left: Vec<String> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        left.sort();
        assert_eq!(left, vec!["Celeste 2.webp", "Celeste [01002B30028F6000].webp"], "old files of that game removed, other games kept");
        assert_ne!(fs::read(dir.join("Celeste [01002B30028F6000].webp")).unwrap(), b"old webp");
        assert!(replace_cached_cover(&dir, "Celeste", b"not an image").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    // A library that already has its covers must not list the cover folder,
    // nor take a file left behind by a failed download.
    #[test]
    fn exact_cached_cover_reads_the_game_file_directly() {
        let dir = std::env::temp_dir().join(format!("emuworld_cover_exact_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Zelda.webp"), vec![7u8; 6000]).unwrap();
        std::fs::write(dir.join("Mario.png"), vec![9u8; 6000]).unwrap();
        std::fs::write(dir.join("Broken.webp"), vec![1u8; 10]).unwrap();

        let (data, mime) = exact_cached_cover(&dir, "Zelda", 5000).expect("webp cover");
        assert_eq!((data.len(), mime), (6000, "image/webp"));
        let (_, mime) = exact_cached_cover(&dir, "Mario", 5000).expect("png cover");
        assert_eq!(mime, "image/png");
        assert!(exact_cached_cover(&dir, "Broken", 5000).is_none(), "too small to be a cover");
        assert!(exact_cached_cover(&dir, "Unknown", 5000).is_none());
        assert!(exact_cached_cover(&dir.join("no such console"), "Zelda", 5000).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn boxart_log_starts_over_when_too_large() {
        let dir = std::env::temp_dir().join(format!("emuworld_boxart_log_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("boxart_fetch.log");
        std::fs::write(&log, vec![b'x'; 300]).unwrap();

        assert!(!reset_log_if_large(&log, 1000), "small log is kept");
        assert_eq!(std::fs::metadata(&log).unwrap().len(), 300);
        assert!(reset_log_if_large(&log, 100));
        assert_eq!(std::fs::metadata(&log).unwrap().len(), 0);
        assert!(!reset_log_if_large(&dir.join("missing.log"), 100));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_lists_ps4_and_ps5_folder_games_once() {
        let root = fake_library("ps45", &[
            "PS4/CUSA00900/eboot.bin",
            "PS4/CUSA00900/sce_sys/about/right.sprx",
            "PS4/CUSA00900/data/intro.bin",
            "PlayStation 5/PPSA01234/eboot.bin",
            "NES/Mario.nes",
        ]);
        let roms = scan_roms(root.to_string_lossy().to_string());
        let mut found: Vec<(String, String)> = roms.iter().map(|r| (r.console.clone(), r.name.clone())).collect();
        found.sort();
        assert_eq!(found, [
            ("NES".to_string(), "Mario".to_string()),
            ("PlayStation 4".to_string(), "CUSA00900".to_string()),
            ("PlayStation 5".to_string(), "PPSA01234".to_string()),
        ], "one entry per game folder, nothing from inside it");
        let ps4 = roms.iter().find(|r| r.console == "PlayStation 4").unwrap();
        assert_eq!(ps4.emulator_id, "shadps4");
        assert!(ps4.path.ends_with("eboot.bin"), "shadPS4 boots the executable: {}", ps4.path);
        let ps5 = roms.iter().find(|r| r.console == "PlayStation 5").unwrap();
        assert_eq!(ps5.emulator_id, "kytyps5");
        assert!(ps5.path.ends_with("PPSA01234"), "KytyPS5 boots the folder: {}", ps5.path);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn game_flag_and_release_asset_of_the_ps4_ps5_emulators() {
        assert_eq!(game_path_flag("cemu"), Some("-g"));
        assert_eq!(game_path_flag("shadps4"), Some("-g"));
        assert_eq!(game_path_flag("kytyps5"), Some("--game"));
        assert_eq!(game_path_flag("dolphin"), None);

        assert!(is_windows_x64_asset("shadps4-win64-sdl-0.21.0.zip"));
        assert!(is_windows_x64_asset("KytyPS5-2026-11-11-bc934ef-Windows-x64.zip"));
        assert!(is_windows_x64_asset("lichii-windows-x86_64.zip"));
        assert!(!is_windows_x64_asset("shadps4-linux-sdl-0.21.0.zip"));
        assert!(!is_windows_x64_asset("shadps4-macos-sdl-0.21.0.zip"));
        assert!(!is_windows_x64_asset("emu-win-x64.pdb.zip"));
    }

    // Lichii reads Switch games too, but they must stay with Ryubing: only
    // the Switch 2 package format goes to it, wherever the file is stored.
    #[test]
    fn scan_sends_nup_to_lichii_and_keeps_switch_games_on_ryubing() {
        let root = fake_library("ns2", &[
            "jeux switch 2/Mario Kart World [0400000000ABC000].nup",
            "Switch 2/Donkey Kong Bananza.nup",
            "jeux switch/Celeste [01002B30028F6000][v0].nsp",
        ]);
        let roms = scan_roms(root.to_string_lossy().to_string());
        let mut found: Vec<(String, String, String)> = roms.iter()
            .map(|r| (r.console.clone(), r.name.clone(), r.emulator_id.clone()))
            .collect();
        found.sort();
        assert_eq!(found, [
            ("Nintendo Switch".to_string(), "Celeste [01002B30028F6000][v0]".to_string(), "ryubing".to_string()),
            ("Nintendo Switch 2".to_string(), "Donkey Kong Bananza".to_string(), "lichii".to_string()),
            ("Nintendo Switch 2".to_string(), "Mario Kart World [0400000000ABC000]".to_string(), "lichii".to_string()),
        ]);
        assert_eq!(game_path_flag("lichii"), Some("-g"));
        let _ = std::fs::remove_dir_all(&root);
    }

    // Updating an emulator used to delete its whole folder: saves kept next to
    // the executable (shadPS4 `user/`, Ryubing `portable/`…) went with it.
    #[test]
    fn update_brings_back_the_user_files_of_the_previous_install() {
        let root = std::env::temp_dir().join(format!("emuworld_update_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let previous = update_backup_dir(&root, "shadps4");
        let updated = root.join("shadps4");
        let write = |path: PathBuf, content: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        };
        // Previous install: extracted into a versioned folder, with the user's data.
        write(previous.join("shadps4-0.20").join("shadPS4.exe"), "old program");
        write(previous.join("shadps4-0.20").join("user").join("savedata").join("CUSA00900").join("save.bin"), "40 hours");
        write(previous.join("shadps4-0.20").join("user").join("config.toml"), "my settings");
        write(previous.join("shadps4-0.20").join("readme.txt"), "old readme");
        // New install: another folder name, a new program and a new readme.
        write(updated.join("shadps4-0.21").join("shadPS4.exe"), "new program");
        write(updated.join("shadps4-0.21").join("readme.txt"), "new readme");

        let restored = carry_over_user_files(&previous, &updated, "shadPS4.exe").unwrap();
        assert_eq!(restored, 2, "the save and the settings");
        let new_root = updated.join("shadps4-0.21");
        let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
        assert_eq!(read(new_root.join("user").join("savedata").join("CUSA00900").join("save.bin")), "40 hours");
        assert_eq!(read(new_root.join("user").join("config.toml")), "my settings");
        assert_eq!(read(new_root.join("shadPS4.exe")), "new program", "the new version is never overwritten");
        assert_eq!(read(new_root.join("readme.txt")), "new readme");
        assert_eq!(update_backup_dir(&root, "shadps4"), root.join("shadps4.update-backup"));
        let _ = std::fs::remove_dir_all(&root);
    }

    // An update brought back the DLLs, programs and Qt plugins the new version
    // had dropped: a stale library next to the new executable can break it.
    #[test]
    fn an_update_does_not_bring_back_the_old_program_files() {
        let root = std::env::temp_dir().join(format!("emuworld_update_dll_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let previous = update_backup_dir(&root, "dolphin");
        let updated = root.join("dolphin");
        let write = |path: PathBuf| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        };
        for f in ["Dolphin.exe", "old.dll", "Updater.exe", "platforms/qwindows.dll", "Dolphin.pdb", "libold.so.2", "User/GC/card.raw", "cores/snes9x_libretro.dll", "portable.txt"] {
            write(previous.join(f));
        }
        write(updated.join("Dolphin.exe"));
        let restored = carry_over_user_files(&previous, &updated, "Dolphin.exe").unwrap();
        assert!(updated.join("User").join("GC").join("card.raw").exists());
        assert!(updated.join("cores").join("snes9x_libretro.dll").exists(), "RetroArch cores are the user's");
        assert!(updated.join("portable.txt").exists());
        for gone in ["old.dll", "Updater.exe", "platforms/qwindows.dll", "Dolphin.pdb", "libold.so.2"] {
            assert!(!updated.join(gone).exists(), "{} came back", gone);
        }
        assert_eq!(restored, 3);
        let _ = std::fs::remove_dir_all(&root);
    }

    // Mods installed in Ryubing's portable folder (and their activation file)
    // are user files: an update must bring them back.
    #[test]
    fn ryubing_mods_survive_an_update() {
        let root = std::env::temp_dir().join(format!("emuworld_ryu_update_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let previous = update_backup_dir(&root, "ryubing");
        let updated = root.join("ryubing");
        let write = |path: PathBuf, content: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        };
        let tid = "0100a5c00d162000";
        write(previous.join("Ryujinx.exe"), "old program");
        write(previous.join("portable").join("mods").join("contents").join(tid).join("Mod").join("romfs").join("a.txt"), "mod file");
        write(previous.join("portable").join("games").join(tid).join("mods.json"), "{\"mods\":[]}");
        write(updated.join("Ryujinx.exe"), "new program");

        carry_over_user_files(&previous, &updated, "Ryujinx.exe").unwrap();
        let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
        assert_eq!(read(updated.join("portable").join("mods").join("contents").join(tid).join("Mod").join("romfs").join("a.txt")), "mod file");
        assert_eq!(read(updated.join("portable").join("games").join(tid).join("mods.json")), "{\"mods\":[]}");
        assert_eq!(read(updated.join("Ryujinx.exe")), "new program");
        let _ = std::fs::remove_dir_all(&root);
    }

    // An "update" used to install the catalog's pinned archive again and record
    // the new version number. It must install the file of the release it found:
    // the same file as the catalog's, not an installer, symbols or a libretro core.
    #[test]
    fn an_update_installs_the_matching_file_of_the_new_release() {
        let assets = |names: &[&str]| -> Vec<(String, String)> {
            names.iter().map(|n| (n.to_string(), format!("https://example.test/{}", n))).collect()
        };
        let pick = |catalog_url: &str, catalog_ver: &str, latest: &str, names: &[&str]| {
            release_asset_for(catalog_url, catalog_ver, latest, &assets(names), "windows")
                .map(|(url, kind)| (url.rsplit('/').next().unwrap().to_string(), kind))
        };

        // Same file name, new version.
        assert_eq!(
            pick("https://github.com/mgba-emu/mgba/releases/download/0.10.5/mGBA-0.10.5-win64.7z", "0.10.5", "0.11.0",
                &["mGBA-0.11.0-win32-installer.exe", "mGBA-0.11.0-win32.7z", "mGBA-0.11.0-win64-installer.exe", "mGBA-0.11.0-win64.7z"]),
            Some(("mGBA-0.11.0-win64.7z".to_string(), "7z")));
        assert_eq!(
            pick("https://github.com/PCSX2/pcsx2/releases/download/v2.6.3/pcsx2-v2.6.3-windows-x64-Qt.7z", "2.6.3", "2.8.2",
                &["pcsx2-v2.8.2-windows-x64-installer.exe", "pcsx2-v2.8.2-windows-x64-Qt-symbols.7z", "pcsx2-v2.8.2-windows-x64-Qt.7z"]),
            Some(("pcsx2-v2.8.2-windows-x64-Qt.7z".to_string(), "7z")));
        // No "x64" in the name: the old matcher found nothing.
        assert_eq!(
            pick("https://github.com/SourMesen/Mesen2/releases/download/2.1.1/Mesen_2.1.1_Windows.zip", "2.1.1", "2.2.0",
                &["Mesen_2.2.0_Linux_x64.zip", "Mesen_2.2.0_Windows.zip"]),
            Some(("Mesen_2.2.0_Windows.zip".to_string(), "zip")));
        // A file name without version, and one whose archive type changed.
        assert_eq!(
            pick("https://github.com/zortos293/Lichii/releases/download/build-160/lichii-windows-x86_64-pgo.zip", "build-160", "build-170",
                &["lichii-linux-x86_64-pgo.tar.gz", "lichii-windows-x86_64-pgo.zip", "lichii-windows-x86_64.zip"]),
            Some(("lichii-windows-x86_64-pgo.zip".to_string(), "zip")));
        assert_eq!(
            pick("https://github.com/xenia-canary/xenia-canary/releases/download/29311dd/xenia_canary_windows.zip", "29311dd", "11bea29",
                &["xenia_canary_windows.7z"]),
            Some(("xenia_canary_windows.7z".to_string(), "7z")));
        // Renamed files: the only Windows 64-bit archive that is the program itself.
        assert_eq!(
            pick("https://github.com/xemu-project/xemu/releases/download/v0.8.135/xemu-win-x86_64-release.zip", "0.8.135", "0.8.139",
                &["xemu-0.8.139-dbg-windows-x86_64.zip", "xemu-0.8.139-windows-arm64.zip", "xemu-0.8.139-windows-x86_64-pdb.zip", "xemu-0.8.139-windows-x86_64.zip"]),
            Some(("xemu-0.8.139-windows-x86_64.zip".to_string(), "zip")));
        // Nothing usable, or no way to tell which one: no update rather than the wrong program.
        assert_eq!(pick("https://x.test/a/emu-1.0-win64.zip", "1.0", "2.0", &["emu-2.0-win64-installer.exe", "emu-2.0-linux.zip"]), None);
        assert_eq!(pick("https://x.test/a/emu-windows-msvc-1.0.zip", "1.0", "2.0", &["emu-libretro-windows-x86_64-2.0.zip", "emu-windows-a-2.0.zip", "emu-windows-b-2.0.zip"]), None);
    }

    // On Linux an update takes the Linux file of the release (AppImage, tar.gz).
    #[test]
    fn a_linux_update_installs_the_linux_file_of_the_new_release() {
        let assets = |names: &[&str]| -> Vec<(String, String)> {
            names.iter().map(|n| (n.to_string(), format!("https://example.test/{}", n))).collect()
        };
        let pick = |catalog_url: &str, catalog_ver: &str, latest: &str, names: &[&str]| {
            release_asset_for(catalog_url, catalog_ver, latest, &assets(names), "linux")
                .map(|(url, kind)| (url.rsplit('/').next().unwrap().to_string(), kind))
        };
        assert_eq!(
            pick("https://github.com/mgba-emu/mgba/releases/download/0.10.5/mGBA-0.10.5-appimage-x64.appimage", "0.10.5", "0.11.0",
                &["mGBA-0.11.0-win64.7z", "mGBA-0.11.0-appimage-arm64.appimage", "mGBA-0.11.0-appimage-x64.appimage"]),
            Some(("mGBA-0.11.0-appimage-x64.appimage".to_string(), "appimage")));
        assert_eq!(
            pick("https://git.ryujinx.app/projects/Ryubing/releases/download/1.3.3/ryujinx-1.3.3-linux_x64.tar.gz", "1.3.3", "1.3.4",
                &["ryujinx-1.3.4-win_x64.zip", "ryujinx-1.3.4-linux_arm64.tar.gz", "ryujinx-1.3.4-linux_x64.tar.gz"]),
            Some(("ryujinx-1.3.4-linux_x64.tar.gz".to_string(), "tar.gz")));
        // Renamed: the only Linux x86-64 program, not the debug or ARM build.
        assert_eq!(
            pick("https://github.com/xemu-project/xemu/releases/download/v0.8.135/xemu-0.8.135-x86_64.AppImage", "0.8.135", "0.9.0",
                &["xemu-0.9.0-dbg-x86_64.AppImage", "xemu-0.9.0-aarch64.AppImage", "xemu-v0.9.0-linux-x86_64.AppImage", "xemu-0.9.0-windows-x86_64.zip"]),
            Some(("xemu-v0.9.0-linux-x86_64.AppImage".to_string(), "appimage")));
        // A Windows-only release offers nothing on Linux.
        assert_eq!(pick("https://x.test/a/emu-1.0-linux-x64.zip", "1.0", "2.0", &["emu-2.0-windows-x64.zip"]), None);
        assert_eq!(archive_type_of("Cemu-2.6-x86_64.AppImage"), Some("appimage"));
        assert_eq!(archive_type_of("kyty.TAR.GZ"), Some("tar.gz"));
        assert!(trusted_update_archive("ppsspp", "https://github.com/hrydgard/ppsspp/releases/download/v1.21.0/PPSSPP-v1.21.0-anylinux-x86_64.AppImage").is_some());
    }

    #[test]
    fn tar_gz_builds_extract_inside_the_install_folder() {
        let root = fake_library("targz", &[]);
        fs::create_dir_all(&root).unwrap();
        let archive = root.join("emu.tar.gz");
        {
            let gz = flate2::write::GzEncoder::new(fs::File::create(&archive).unwrap(), flate2::Compression::fast());
            let mut tar = tar::Builder::new(gz);
            let mut add = |name: &str, data: &[u8], mode: u32| {
                let mut header = tar::Header::new_gnu();
                header.set_size(data.len() as u64);
                header.set_mode(mode);
                header.set_entry_type(tar::EntryType::Regular);
                // set_path refuses "..": write the raw name like a crafted archive would.
                let bytes = name.as_bytes();
                header.as_old_mut().name[..bytes.len()].copy_from_slice(bytes);
                header.set_cksum();
                tar.append(&header, data).unwrap();
            };
            add("publish/Ryujinx", b"program", 0o755);
            add("publish/libSDL2.so", b"lib", 0o744);
            add("../evil.sh", b"evil", 0o755);
            tar.into_inner().unwrap().finish().unwrap();
        }
        let dest = root.join("ryubing");
        extract_tar_gz(&archive, &dest).unwrap();
        assert_eq!(fs::read(dest.join("publish").join("Ryujinx")).unwrap(), b"program");
        assert!(!root.join("evil.sh").exists(), "a path climbing out of the folder is refused");
        assert_eq!(find_executable(&dest, "Ryujinx"), Some(dest.join("publish").join("Ryujinx")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &std::path::Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&dest.join("publish").join("Ryujinx")), 0o755, "the program keeps its executable bit");
            let lost = dest.join("publish").join("libSDL2.so");
            fs::set_permissions(&lost, fs::Permissions::from_mode(0o644)).unwrap();
            make_executable(&lost).unwrap();
            assert_eq!(mode(&lost), 0o755);
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn wayland_sessions_are_recognised() {
        assert!(is_wayland_session(Some("wayland"), None));
        assert!(is_wayland_session(None, Some("wayland-0")));
        assert!(!is_wayland_session(Some("x11"), None));
        assert!(!is_wayland_session(None, None));
    }

    #[test]
    fn rom_paths_keep_their_separators_off_windows() {
        assert_eq!(launch_path(r"\\?\C:/Roms/SNES/Zelda.sfc", "windows"), r"C:\Roms\SNES\Zelda.sfc");
        assert_eq!(launch_path("/home/me/Roms/SNES/Zelda.sfc", "linux"), "/home/me/Roms/SNES/Zelda.sfc");
    }

    #[test]
    fn the_fallback_program_is_one_that_runs_on_this_os() {
        assert!(is_fallback_program("mgba.exe", false, "windows"));
        assert!(!is_fallback_program("uninstall.exe", false, "windows"));
        assert!(!is_fallback_program("mgba.appimage", false, "windows"));
        assert!(is_fallback_program("mgba.appimage", false, "linux"));
        assert!(is_fallback_program("ryujinx", true, "linux"));
        assert!(!is_fallback_program("ryujinx", false, "linux"), "a file without the executable bit");
        assert!(!is_fallback_program("libsdl2.so", true, "linux"), "a library");
        assert!(!is_fallback_program("ryujinx.sh", true, "linux"), "a script");
        assert!(!is_fallback_program("kyty_updater", true, "linux"), "the updater");
        assert!(!is_fallback_program("mgba.exe", false, "linux"));
    }

    #[test]
    fn an_update_only_downloads_from_its_emulator_release_page() {
        let ok = "https://github.com/shadps4-emu/shadPS4/releases/download/v.0.22.0/shadps4-win64-sdl-0.22.0.zip";
        assert_eq!(trusted_update_archive("shadps4", ok), Some((ok.to_string(), "zip")));
        assert_eq!(
            trusted_update_archive("dolphin", "https://dl.dolphin-emu.org/releases/2509/dolphin-2509-x64.7z").map(|a| a.1),
            Some("7z"));
        assert!(trusted_update_archive("ryubing", "https://git.ryujinx.app/projects/Ryubing/releases/download/1.3.4/ryujinx-1.3.4-win_x64.zip").is_some());
        // Another repository, another host, not an archive, no update source, nothing.
        assert!(trusted_update_archive("shadps4", "https://github.com/someone/else/releases/download/v1/shadps4-win64.zip").is_none());
        assert!(trusted_update_archive("shadps4", "https://evil.example/shadps4-win64-sdl-0.22.0.zip").is_none());
        assert!(trusted_update_archive("shadps4", "http://github.com/shadps4-emu/shadPS4/releases/download/v.0.22.0/a.zip").is_none());
        assert!(trusted_update_archive("shadps4", "https://github.com/shadps4-emu/shadPS4/releases/download/v.0.22.0/setup.exe").is_none());
        assert!(trusted_update_archive("shadps4", "https://github.com/shadps4-emu/shadPS4/releases/download/../../../evil/a.zip").is_none());
        assert!(trusted_update_archive("retroarch-nes", ok).is_none());
        assert!(trusted_update_archive("shadps4", "").is_none());
    }

    // A real "jeux switch 2" folder: games as .nsp were filed under Switch (Ryubing),
    // and a .nup with a version tag was hidden as if it were an update.
    #[test]
    fn scan_finds_every_switch2_game_whatever_its_format() {
        let root = fake_library("ns2all", &[
            "jeux switch 2/Mario Kart World [0400C3F00006E000].nsp",
            "jeux switch 2/Splatoon Raider ROM [0400380020056000].nsp",
            "jeux switch 2/The Legend of Zelda Ocarina of Time [0400486024DEC000][v131072].nup",
            "jeux switch 2/[Game] Pokemon Pokopia (v2.0.1)[0400A3A01EE4C000].nup",
            "jeux switch 2/No Id Game.xci",
            "jeux switch 2/Mario Kart World [0400C3F00006E800][v65536].nsp",
            "jeux switch/Celeste [01002B30028F6000][v0].nsp",
            "jeux switch/Celeste [01002B30028F6800][v65536].nsp",
        ]);
        let roms = scan_roms(root.to_string_lossy().to_string());
        let mut found: Vec<(String, String, String)> = roms.iter()
            .map(|r| (r.console.clone(), r.name.clone(), r.emulator_id.clone()))
            .collect();
        found.sort();
        let ns2 = |name: &str| ("Nintendo Switch 2".to_string(), name.to_string(), "lichii".to_string());
        assert_eq!(found, [
            ("Nintendo Switch".to_string(), "Celeste [01002B30028F6000][v0]".to_string(), "ryubing".to_string()),
            ns2("Mario Kart World [0400C3F00006E000]"),
            ns2("No Id Game"),
            ns2("Splatoon Raider ROM [0400380020056000]"),
            ns2("The Legend of Zelda Ocarina of Time [0400486024DEC000][v131072]"),
            ns2("[Game] Pokemon Pokopia (v2.0.1)[0400A3A01EE4C000]"),
        ], "updates of both consoles stay hidden");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn switch2_games_are_told_apart_by_title_id_then_by_folder() {
        assert!(is_switch2_game("Mario Kart World [0400C3F00006E000]", "jeux switch"));
        assert!(!is_switch2_game("Celeste [01002B30028F6000][v0]", "jeux switch 2"), "a Switch game misplaced in the Switch 2 folder");
        assert!(is_switch2_game("No Id Game", "jeux switch 2"));
        assert!(is_switch2_game("No Id Game", "Nintendo Switch2"));
        assert!(is_switch2_game("No Id Game", "NS2"));
        assert!(!is_switch2_game("No Id Game", "jeux switch"));
        assert_eq!(title_id_in("[Game] Pokopia (v2.0.1)[0400a3a01ee4c000]").as_deref(), Some("0400A3A01EE4C000"));
        assert_eq!(title_id_in("Hyrule_Warriors_Age_of_Imprisonment"), None);
    }

    #[test]
    fn cover_search_ignores_the_words_dump_sites_add() {
        assert_eq!(clean_game_name("Donkey Kong Bananza ROM [040074A01BF12000]"), "Donkey Kong Bananza");
        assert_eq!(clean_game_name("Mario Tennis Fever  ROM [0400D4201C6EA000]"), "Mario Tennis Fever");
        assert_eq!(clean_game_name("[Game] Pokemon Pokopia (v2.0.1)[0400A3A01EE4C000]"), "Pokemon Pokopia");
        assert_eq!(clean_game_name("Hyrule_Warriors_Age_of_Imprisonment.nup"), "Hyrule Warriors Age of Imprisonment");
        // Only the appended word: a title is left alone.
        assert_eq!(clean_game_name("ROM Check Fail"), "ROM Check Fail");
        assert_eq!(clean_game_name("Rome Total War"), "Rome Total War");
    }

    #[test]
    fn wikipedia_cover_must_come_from_an_article_about_the_game() {
        assert!(!wiki_article_is_about("Mario Tennis Fever", "History of video games"));
        assert!(!wiki_article_is_about("Donkey Kong Bananza", "Rikers Island"));
        assert!(wiki_article_is_about("Mario Tennis Fever", "Mario Tennis Fever"));
        assert!(wiki_article_is_about("Wind Waker", "The Legend of Zelda: The Wind Waker"));
        assert!(wiki_article_is_about("Luigi's Mansion", "Luigi's Mansion (video game)"));
        assert!(wiki_article_is_about("pokemon lune", "Pokémon Sun and Moon"), "half of the words is enough for a translated title");
        assert!(wiki_article_is_about("Pokémon Écarlate", "Pokemon Scarlet and Violet"));
    }

    #[test]
    fn a_switch2_edition_is_looked_up_as_its_switch_game() {
        let ns2 = "Nintendo Switch 2";
        assert_eq!(switch2_edition_base("Super Mario Bros Wonder Switch 2 Edition [010015100B514000]", ns2).as_deref(), Some("Super Mario Bros Wonder"));
        assert_eq!(switch2_edition_base("Kirby and the Forgotten Land - Nintendo Switch 2 Edition + Star-Crossed World", ns2).as_deref(), Some("Kirby and the Forgotten Land"));
        assert_eq!(switch2_edition_base("Zelda_Tears_of_the_Kingdom_Nintendo_Switch2_Edition.nup", ns2).as_deref(), Some("Zelda Tears of the Kingdom"));
        // A plain Switch 2 game, or another console: nothing to fall back to.
        assert_eq!(switch2_edition_base("Mario Kart World [0400C3F00006E000]", ns2), None);
        assert_eq!(switch2_edition_base("Super Mario Bros Wonder Switch 2 Edition", "Nintendo Switch"), None);
        assert_eq!(switch2_edition_base("Switch 2 Edition", ns2), None);
    }

    #[test]
    fn the_system_helpers_work_off_windows_too() {
        // /proc/<pid>/comm keeps 15 characters.
        assert!(super::comm_matches("rpcs3\n", "rpcs3"));
        assert!(super::comm_matches("duckstation-qt-\n", "duckstation-qt-x64-ReleaseLTCG"));
        assert!(!super::comm_matches("rpcs3-other\n", "rpcs3"));
        assert!(!super::comm_matches("", "rpcs3"));
        let os = "NAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\n";
        assert_eq!(super::os_release_name(os).as_deref(), Some("Ubuntu 24.04.1 LTS"));
        assert_eq!(super::os_release_name("NAME=x"), None);
        let tools = super::linux_screenshot_commands(std::path::Path::new("/tmp/shot.png"));
        assert_eq!(tools[0], ("grim", vec!["/tmp/shot.png".to_string()]));
        assert!(tools.iter().all(|(_, args)| args.iter().any(|a| a == "/tmp/shot.png")));
    }

    #[test]
    fn open_path_only_opens_existing_paths_inside_emuworld_folders() {
        let root = fake_library("openpath", &["NES/Zelda.nes", "logs/emuworld.log"]);
        let roots = [root.clone()];
        assert!(super::open_path_allowed(&root.join("NES").to_string_lossy(), &roots).is_ok(), "a folder");
        assert!(super::open_path_allowed(&root.join("logs").join("emuworld.log").to_string_lossy(), &roots).is_ok(), "a file (the day's log)");
        assert!(super::open_path_allowed(&root.join("missing").to_string_lossy(), &roots).is_err());
        assert!(super::open_path_allowed(&std::env::temp_dir().to_string_lossy(), &roots).is_err(), "outside");
        assert!(super::open_path_allowed("https://example.com", &roots).is_err());
        assert!(super::open_path_allowed(&format!("{}/../x", root.to_string_lossy()), &roots).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn every_log_line_is_cleaned_and_actions_say_how_they_went() {
        // Other tests log at the same time: look for our own lines.
        let logged = |needle: &str| super::app_logs().lock().unwrap().iter().any(|l| l.contains(needle));
        super::push_log("INFO", "requête https://api.example.com/?key=SECRET42&q=zelda-logtest");
        assert!(logged("key=<masqué>&q=zelda-logtest"));
        assert!(!logged("SECRET42"));
        super::log_action("Favori: 'Zelda logtest' (NES)", &Ok::<bool, String>(true), |f| if *f { "ajouté".into() } else { "retiré".into() });
        assert!(logged("Favori: 'Zelda logtest' (NES) → ajouté"));
        super::log_action("Collection créée: 'RPG logtest'", &Err::<(), String>("disque plein".into()), |_| "ok".into());
        assert!(super::app_logs().lock().unwrap().iter().any(|l| l.starts_with("[ERROR]") && l.ends_with("Collection créée: 'RPG logtest' → échec: disque plein")));
    }

    #[test]
    fn steamgriddb_is_a_fallback_after_the_exact_sources() {
        let src = include_str!("lib.rs");
        let body = &src[src.find("async fn fetch_boxart_once").unwrap()..];
        let at = |needle: &str| body.find(needle).unwrap_or_else(|| panic!("{} not in fetch_boxart_once", needle));
        let sgdb = at("steamgriddb::find_cover(");
        assert!(at("folder_game_icon(") < sgdb, "PS4/PS5 game icon first");
        assert!(at("iidb_api::find_boxart(") < sgdb);
        assert!(at("launchbox::find_box_url(") < sgdb, "after LaunchBox");
        assert!(sgdb < at("--- 3.2: Wikipedia ---"), "before Wikipedia");
    }

    #[test]
    fn a_ps4_or_ps5_cover_is_the_icon_in_the_game_folder() {
        let root = fake_library("psicon", &[
            "PlayStation 4/CUSA00900/eboot.bin",
            "PlayStation 4/CUSA00900/sce_sys/icon0.png",
            "PS5/PPSA01234/eboot.bin",
            "PS5/PPSA01234/sce_sys/icon0.png",
            "NES/CUSA00900/sce_sys/icon0.png",
        ]);
        // No param.sfo / param.json: the folder name is the game's name.
        assert_eq!(
            folder_game_icon(&root, "PlayStation 4", "CUSA00900"),
            Some(root.join("PlayStation 4").join("CUSA00900").join("sce_sys").join("icon0.png")),
        );
        assert_eq!(
            folder_game_icon(&root, "PlayStation 5", "PPSA01234"),
            Some(root.join("PS5").join("PPSA01234").join("sce_sys").join("icon0.png")),
        );
        // Other consoles never use it, and an unknown game has none.
        assert_eq!(folder_game_icon(&root, "NES", "CUSA00900"), None);
        assert_eq!(folder_game_icon(&root, "PlayStation 4", "Bloodborne"), None);
        let _ = fs::remove_dir_all(&root);
    }

    fn fake_library(tag: &str, files: &[&str]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("emuworld_scan_{}_{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for f in files {
            let p = root.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, b"rom").unwrap();
        }
        root
    }

    fn scanned(root: &std::path::Path) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = scan_roms(root.to_string_lossy().to_string())
            .into_iter()
            .map(|r| (r.console, r.name))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn scan_detects_games_and_skips_noise() {
        let root = fake_library("main", &[
            "NES/Super Mario Bros. 3 (Europe).nes",
            // Multi-track CD: only the .cue is a game, not its .bin tracks.
            "PlayStation 1/Crash/Crash Bandicoot.cue",
            "PlayStation 1/Crash/Crash Bandicoot (Track 1).bin",
            "PlayStation 1/Crash/Crash Bandicoot (Track 2).bin",
            // Dreamcast: .gdi preferred over .cue in the same folder.
            "Dreamcast/Shenmue/Shenmue.gdi",
            "Dreamcast/Shenmue/Shenmue.cue",
            "Dreamcast/Shenmue/track01.bin",
            // Switch: base game kept, update and DLC (by title id) hidden.
            "Nintendo Switch/Zelda [0100000000010000][v0].nsp",
            "Nintendo Switch/Zelda Update [0100000000010800][v65536].nsp",
            "Nintendo Switch/Zelda DLC [0100000000011001].nsp",
            // Markdown outside a Mega Drive folder is not a ROM.
            "README.md",
            "Mega Drive/Sonic.md",
            // Junk shipped by Vimm.
            "NES/Vimm's Lair.txt",
            // Unknown extension.
            "NES/cover.jpg",
        ]);
        assert_eq!(scanned(&root), vec![
            ("Dreamcast".to_string(), "Shenmue".to_string()),
            ("Mega Drive".to_string(), "Sonic".to_string()),
            ("NES".to_string(), "Super Mario Bros. 3 (Europe)".to_string()),
            ("Nintendo Switch".to_string(), "Zelda [0100000000010000][v0]".to_string()),
            ("PlayStation 1".to_string(), "Crash Bandicoot".to_string()),
        ]);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn scan_detects_ps3_folder_games_under_aliases() {
        let root = fake_library("ps3", &[
            "PS3/God of War III/PS3_DISC.SFB",
            "PS3/God of War III/PS3_GAME/USRDIR/EBOOT.BIN",
        ]);
        let roms = scan_roms(root.to_string_lossy().to_string());
        assert_eq!(roms.len(), 1, "exactly one PS3 game, EBOOT.BIN not listed twice: {:?}", roms);
        assert_eq!(roms[0].console, "PlayStation 3");
        assert_eq!(roms[0].name, "God of War III");
        assert!(roms[0].path.ends_with("EBOOT.BIN"));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn scan_uses_folder_aliases_for_zipped_roms() {
        // A .zip carries no console information: the folder name must decide,
        // including the short aliases people actually use.
        let root = fake_library("zip", &[
            "SNES/Chrono Trigger.zip",
            "GBA/Pokemon Emeraude.zip",
            "Game Boy/Tetris.zip",
            "MAME/pacman.zip",
        ]);
        let consoles: std::collections::HashMap<String, String> = scan_roms(root.to_string_lossy().to_string())
            .into_iter().map(|r| (r.name, r.console)).collect();
        assert_eq!(consoles.get("Chrono Trigger").map(String::as_str), Some("Super Nintendo"));
        assert_eq!(consoles.get("Pokemon Emeraude").map(String::as_str), Some("Game Boy Advance"));
        assert_eq!(consoles.get("Tetris").map(String::as_str), Some("Game Boy Advance"));
        assert_eq!(consoles.get("pacman").map(String::as_str), Some("Arcade"));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn scan_of_missing_folder_is_empty() {
        let missing = std::env::temp_dir().join("emuworld_scan_does_not_exist_42");
        assert!(scan_roms(missing.to_string_lossy().to_string()).is_empty());
    }

    #[test]
    fn every_normalized_folder_name_is_a_catalog_console() {
        // normalize_console_folder output is compared to catalog consoles:
        // a name that exists nowhere in the catalog silently breaks detection.
        // (The Windows catalog: on Linux a console may have no emulator yet.)
        let catalog = emulators::catalog_for("windows");
        let aliases = [
            "psp", "ps1", "psx", "ps2", "ps3", "ps4", "ps5", "n64", "nds", "ds", "3ds", "gc", "gamecube", "wii", "wiiu",
            "nes", "famicom", "snes", "super famicom", "gba", "gb", "game boy", "gbc", "game boy color",
            "switch", "switch 2", "ns2", "md", "genesis", "dc", "vb", "sega cd", "32x", "xbox", "xbox 360", "atari 5200",
            "atari 7800", "jaguar", "lynx", "tg16", "pc engine", "tgcd", "cdi", "saturn", "gg", "sms",
        ];
        for alias in aliases {
            let normalized = normalize_console_folder(alias);
            assert!(
                catalog.iter().any(|e| e.console == normalized),
                "folder alias {:?} maps to {:?}, which no emulator in the catalog handles",
                alias, normalized
            );
        }
    }

    #[test]
    fn catalog_is_consistent() {
        for os in ["windows", "linux"] {
            catalog_is_consistent_on(&emulators::catalog_for(os));
        }
    }

    fn catalog_is_consistent_on(catalog: &[emulators::EmulatorInfo]) {
        let mut ids = std::collections::HashSet::new();
        for e in catalog {
            assert!(ids.insert(e.id.clone()), "duplicate emulator id {}", e.id);
            assert_eq!(e.id, e.id.to_lowercase(), "emulator ids must be lowercase (folder names on disk): {}", e.id);
            assert!(!e.console.is_empty() && !e.name.is_empty(), "{} has an empty name/console", e.id);
            // PS4 / PS5 games are folders found by ps_games.rs, not files with an extension.
            let folder_games = ps_games::emulator_for(&e.console) == Some(e.id.as_str());
            assert_eq!(e.supported_extensions.is_empty(), folder_games, "{}: file extensions, or folder games declared in ps_games.rs", e.id);
            for ext in &e.supported_extensions {
                assert_eq!(ext, &ext.to_lowercase(), "{}: extensions are matched lowercase", e.id);
                assert!(!ext.starts_with('.'), "{}: extension {:?} must not start with a dot", e.id, ext);
            }
        }
    }

    #[test]
    fn title_id_filter_handles_switch_and_wiiu() {
        assert!(!is_update_or_dlc("Mario Odyssey [0100000000010000]", "nsp"));
        assert!(is_update_or_dlc("Mario Odyssey [0100000000010800]", "nsp"));
        assert!(is_update_or_dlc("Splatoon [0005000E10176900]", "wux"));
        assert!(is_update_or_dlc("Splatoon DLC [0005000C10176900]", "wux"));
        assert!(!is_update_or_dlc("Splatoon [0005000010176900]", "wux"));
    }

    #[test]
    fn cover_name_cleaning_strips_tags_and_extensions() {
        let cleaned = clean_game_name("Halo 2 (France) (En,Ja,Fr,De,Es,It,Zh,Ko).xiso");
        assert!(cleaned.to_lowercase().starts_with("halo 2"), "got {:?}", cleaned);
        assert!(!cleaned.contains('('), "got {:?}", cleaned);
        assert!(!cleaned.to_lowercase().contains("xiso"), "got {:?}", cleaned);
        let switch = clean_game_name("Pokemon Sword [0100ABF008968000][v0] (Incl. 2 DLCs).nsp");
        assert!(switch.to_lowercase().starts_with("pokemon sword"), "got {:?}", switch);
        assert!(!switch.to_lowercase().contains("dlc"), "got {:?}", switch);
    }

    #[test]
    fn orphan_session_counts_until_last_heartbeat_only() {
        let s = serde_json::json!({ "start_epoch": 1_000, "last_seen_epoch": 2_800 });
        assert_eq!(orphan_session_seconds(&s), 1_800);
        // Legacy file without heartbeat: unknown duration, credit nothing.
        assert_eq!(orphan_session_seconds(&serde_json::json!({ "start_epoch": 1_000 })), 0);
        // Clock went backwards / corrupt values.
        assert_eq!(orphan_session_seconds(&serde_json::json!({ "start_epoch": 5_000, "last_seen_epoch": 4_000 })), 0);
        assert_eq!(orphan_session_seconds(&serde_json::json!({ "start_epoch": 1, "last_seen_epoch": 999_999 })), 86_400);
    }

    #[test]
    fn active_download_guard_rejects_duplicates_and_clears_cancel() {
        let id = "test_dup_guard";
        cancelled_downloads().lock().unwrap().insert(id.to_string());
        let first = ActiveDownloadGuard::acquire(id).expect("first acquire");
        assert!(!cancelled_downloads().lock().unwrap().contains(id), "stale cancel flag must be cleared");
        assert!(ActiveDownloadGuard::acquire(id).is_none(), "second concurrent download must be refused");
        cancelled_downloads().lock().unwrap().insert(id.to_string());
        drop(first);
        assert!(!cancelled_downloads().lock().unwrap().contains(id));
        assert!(ActiveDownloadGuard::acquire(id).is_some());
    }
}
