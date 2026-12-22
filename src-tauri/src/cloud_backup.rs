use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::io::{Read, Write};
use base64::Engine;

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct B2Config {
    pub key_id: String,
    pub app_key: String,
    pub bucket_id: String,
    pub bucket_name: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SaveEntry {
    pub emulator: String,
    pub game_name: String,
    pub file_name: String,
    pub size: u64,
    pub modified: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CloudFile {
    pub file_name: String,
    pub file_id: String,
    pub size: u64,
    pub upload_timestamp: u64,
}

#[derive(Debug, Deserialize)]
struct B2AuthResponse {
    #[serde(rename = "authorizationToken")]
    authorization_token: String,
    #[serde(rename = "apiUrl")]
    api_url: String,
}

#[derive(Debug, Deserialize)]
struct B2GetUploadUrlResponse {
    #[serde(rename = "uploadUrl")]
    upload_url: String,
    #[serde(rename = "authorizationToken")]
    authorization_token: String,
}

#[derive(Debug, Deserialize)]
struct B2UploadFileResponse {
    #[serde(rename = "fileId")]
    file_id: String,
    #[serde(rename = "fileName")]
    #[allow(dead_code)]
    file_name: String,
}

#[derive(Debug, Deserialize)]
struct B2ListFilesResponse {
    files: Vec<B2FileInfo>,
}

#[derive(Debug, Deserialize)]
struct B2FileInfo {
    #[serde(rename = "fileId")]
    file_id: String,
    #[serde(rename = "fileName")]
    file_name: String,
    #[serde(rename = "contentLength")]
    content_length: u64,
    #[serde(rename = "uploadTimestamp")]
    upload_timestamp: u64,
}

fn config_path() -> PathBuf {
    crate::emuworld_base_dir().join("b2_config.json")
}

fn parse_config(data: &[u8], path: &PathBuf) -> Result<B2Config, String> {
    serde_json::from_slice(data)
        .map_err(|error| format!("Invalid cloud backup configuration in {}: {}", path.display(), error))
}

fn load_config_from(path: &PathBuf) -> Result<B2Config, String> {
    let original = match fs::read(path) {
        Ok(data) => data,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(B2Config::default()),
        Err(error) => return Err(format!("Cannot read cloud backup configuration from {}: {}", path.display(), error)),
    };
    if parse_config(&original, path).is_ok() {
        crate::dpapi::migrate_plaintext_if_needed(path);
    }
    match crate::dpapi::read_and_decrypt(path) {
        Ok(plaintext) => parse_config(&plaintext, path),
        Err(decrypt_error) => parse_config(&original, path).map_err(|parse_error| {
            format!("Cannot decrypt or parse cloud backup configuration in {}: {}; {}", path.display(), decrypt_error, parse_error)
        }),
    }
}

pub fn load_config() -> Result<B2Config, String> {
    let path = config_path();
    load_config_from(&path).map_err(|error| {
        crate::push_log("ERROR", &error);
        error
    })
}

pub fn save_config(config: &B2Config) -> Result<(), String> {
    let path = config_path();
    let json = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    crate::push_log("INFO", "Sauvegarde de la configuration cloud");
    crate::dpapi::encrypt_and_write(&path, json.as_bytes()).map_err(|error| {
        let message = format!("Cannot save cloud backup configuration: {}", error);
        crate::push_log("ERROR", &message);
        message
    })?;
    crate::push_log("INFO", "Configuration cloud sauvegardée");
    Ok(())
}

/// Save file extensions we look for
const SAVE_EXTENSIONS: &[&str] = &[
    "srm", "sav", "state", "sav0", "sav1", "sav2", "sav3",
    "ss0", "ss1", "ss2", "ss3", "ss4", "ss5", "ss6", "ss7", "ss8", "ss9",
    "mcr", "mcd", "gme", "psv", "psx",
    "dsv", "sna", "sta",
    "eep", "fla", "mpk", "sra",
    "bsv", "oops", "cht",
    "rtc", "savestate",
];

/// Known save locations for each emulator (relative to the emulator install dir + AppData paths)
fn save_dirs_for_emulator(emulator_id: &str, install_dir: &PathBuf) -> Vec<(String, PathBuf)> {
    let mut paths = Vec::new();

    let common_save_folders = match emulator_id {
        "retroarch" => vec!["saves", "states"],
        "duckstation" => vec!["memcards", "savestates"],
        "pcsx2" => vec!["memcards", "sstates"],
        "dolphin" => vec!["GC", "Wii", "StateSaves"],
        "ppsspp" => vec!["SAVEDATA", "PPSSPP_STATE"],
        "ryubing" => vec!["save"],
        "cemu" => vec!["save"],
        "mgba" => vec!["battery", "state", "Saves"],
        "mesen" => vec!["Saves", "SaveStates", "RecentGames"],
        "snes9x" => vec!["Saves"],
        "melonds" => vec!["battery", "saves"],
        "rpcs3" => vec!["savedata"],
        _ => vec!["saves", "Saves", "save"],
    };

    // Search the install directory recursively
    find_save_dirs_recursive(install_dir, &common_save_folders, 0, 3, &mut paths);

    // Also scan AppData/Roaming paths where emulators store saves externally
    // Windows: %APPDATA%, %LOCALAPPDATA% and Documents (Linux: below).
    if let Some(roaming) = dirs::config_dir().filter(|_| cfg!(windows)) {
        let appdata_paths: Vec<(&str, PathBuf)> = match emulator_id {
            "ryubing" | "ryujinx" => vec![
                ("bis/user/save", roaming.join("Ryujinx").join("bis").join("user").join("save")),
                ("bis/system/save", roaming.join("Ryujinx").join("bis").join("system").join("save")),
            ],
            "dolphin" => vec![
                ("GC", roaming.join("Dolphin Emulator").join("GC")),
                ("Wii", roaming.join("Dolphin Emulator").join("Wii")),
                ("StateSaves", roaming.join("Dolphin Emulator").join("StateSaves")),
            ],
            "cemu" => vec![
                ("save", roaming.join("Cemu").join("mlc01").join("usr").join("save")),
            ],
            "ppsspp" => vec![
                ("SAVEDATA", roaming.join("PPSSPP").join("memstick").join("PSP").join("SAVEDATA")),
                ("PPSSPP_STATE", roaming.join("PPSSPP").join("memstick").join("PSP").join("PPSSPP_STATE")),
            ],
            _ => vec![],
        };
        for (label, path) in appdata_paths {
            if path.exists() {
                paths.push((label.to_string(), path));
            }
        }
    }

    // Also scan %LOCALAPPDATA% paths
    if let Some(local) = dirs::data_local_dir().filter(|_| cfg!(windows)) {
        let local_paths: Vec<(&str, PathBuf)> = match emulator_id {
            "mesen" => vec![
                ("Saves", local.join("Mesen").join("Saves")),
                ("SaveStates", local.join("Mesen").join("SaveStates")),
                ("RecentGames", local.join("Mesen").join("RecentGames")),
            ],
            "melonds" | "melonDS" => vec![
                ("saves", local.join("melonDS").join("saves")),
            ],
            "mgba" => vec![
                ("battery", local.join("mGBA").join("battery")),
                ("state", local.join("mGBA").join("state")),
            ],
            "duckstation" => vec![
                ("memcards", local.join("DuckStation").join("memcards")),
                ("savestates", local.join("DuckStation").join("savestates")),
            ],
            "pcsx2" => vec![
                ("memcards", local.join("PCSX2").join("memcards")),
                ("sstates", local.join("PCSX2").join("sstates")),
            ],
            "rpcs3" => vec![
                ("savedata", local.join("rpcs3").join("dev_hdd0").join("home").join("00000001").join("savedata")),
            ],
            _ => vec![],
        };
        for (label, path) in local_paths {
            if path.exists() {
                paths.push((label.to_string(), path));
            }
        }
    }

    // Check Documents folder too (some emulators use this)
    if let Some(docs) = dirs::document_dir().filter(|_| cfg!(windows)) {
        let doc_paths: Vec<(&str, PathBuf)> = match emulator_id {
            "dolphin" => vec![
                ("GC", docs.join("Dolphin Emulator").join("GC")),
                ("Wii", docs.join("Dolphin Emulator").join("Wii")),
                ("StateSaves", docs.join("Dolphin Emulator").join("StateSaves")),
            ],
            "pcsx2" => vec![
                ("memcards", docs.join("PCSX2").join("memcards")),
                ("sstates", docs.join("PCSX2").join("sstates")),
            ],
            "duckstation" => vec![
                ("memcards", docs.join("DuckStation").join("memcards")),
                ("savestates", docs.join("DuckStation").join("savestates")),
            ],
            "rpcs3" => vec![
                ("savedata", docs.join("rpcs3").join("dev_hdd0").join("home").join("00000001").join("savedata")),
            ],
            _ => vec![],
        };
        for (label, path) in doc_paths {
            if path.exists() {
                paths.push((label.to_string(), path));
            }
        }
    }

    #[cfg(not(windows))]
    if let (Some(config), Some(data)) = (dirs::config_dir(), dirs::data_dir()) {
        for (label, path) in linux_save_dirs(emulator_id, &config, &data) {
            if path.exists() {
                paths.push((label.to_string(), path));
            }
        }
    }

    paths
}

/// Where emulators keep their saves on Linux, outside their install folder:
/// `config` is ~/.config, `data` ~/.local/share (XDG).
#[cfg_attr(windows, allow(dead_code))]
fn linux_save_dirs(emulator_id: &str, config: &std::path::Path, data: &std::path::Path) -> Vec<(&'static str, PathBuf)> {
    let join = |base: &std::path::Path, parts: &[&str]| parts.iter().fold(base.to_path_buf(), |p, part| p.join(part));
    match emulator_id {
        "ryubing" | "ryujinx" => vec![
            ("bis/user/save", join(config, &["Ryujinx", "bis", "user", "save"])),
            ("bis/system/save", join(config, &["Ryujinx", "bis", "system", "save"])),
        ],
        "dolphin" => vec![
            ("GC", join(data, &["dolphin-emu", "GC"])),
            ("Wii", join(data, &["dolphin-emu", "Wii"])),
            ("StateSaves", join(data, &["dolphin-emu", "StateSaves"])),
        ],
        "cemu" => vec![("save", join(data, &["Cemu", "mlc01", "usr", "save"]))],
        "ppsspp" => vec![
            ("SAVEDATA", join(config, &["ppsspp", "PSP", "SAVEDATA"])),
            ("PPSSPP_STATE", join(config, &["ppsspp", "PSP", "PPSSPP_STATE"])),
        ],
        "duckstation" => vec![
            ("memcards", join(data, &["duckstation", "memcards"])),
            ("savestates", join(data, &["duckstation", "savestates"])),
        ],
        "pcsx2" => vec![
            ("memcards", join(config, &["PCSX2", "memcards"])),
            ("sstates", join(config, &["PCSX2", "sstates"])),
        ],
        "rpcs3" => vec![("savedata", join(config, &["rpcs3", "dev_hdd0", "home", "00000001", "savedata"]))],
        "mesen" => vec![
            ("Saves", join(config, &["Mesen2", "Saves"])),
            ("SaveStates", join(config, &["Mesen2", "SaveStates"])),
        ],
        _ => vec![],
    }
}

fn find_save_dirs_recursive(dir: &PathBuf, targets: &[&str], depth: u32, max_depth: u32, results: &mut Vec<(String, PathBuf)>) {
    if depth > max_depth { return; }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() { continue; }
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();

        if targets.iter().any(|t| t.eq_ignore_ascii_case(&name)) {
            // Check if this dir actually contains save files
            if dir_has_save_files(&path) {
                results.push((name.clone(), path.clone()));
            }
        }

        // Keep searching deeper
        if depth < max_depth {
            find_save_dirs_recursive(&path, targets, depth + 1, max_depth, results);
        }
    }
}

fn dir_has_save_files(dir: &PathBuf) -> bool {
    let walker = walkdir::WalkDir::new(dir).max_depth(3).into_iter().filter_map(|e| e.ok());
    for entry in walker {
        let path = entry.path();
        if !path.is_file() { continue; }
        if let Some(ext) = path.extension() {
            let ext_str = ext.to_string_lossy().to_lowercase();
            if SAVE_EXTENSIONS.contains(&ext_str.as_str()) {
                return true;
            }
        }
    }
    false
}

/// RetroArch's data folder (saves/, states/): next to retroarch.exe, or the
/// Linux AppImage's portable home.
fn find_retroarch_base(install_dir: &PathBuf) -> PathBuf {
    let exe = install_dir.join(crate::emulators::RETROARCH_EXE);
    if exe.exists() {
        return crate::emulators::retroarch_data_dir(&exe);
    }
    if let Ok(entries) = fs::read_dir(install_dir) {
        for entry in entries.flatten() {
            let exe = entry.path().join(crate::emulators::RETROARCH_EXE);
            if exe.exists() {
                return crate::emulators::retroarch_data_dir(&exe);
            }
        }
    }
    install_dir.clone()
}

/// Emulators that store saves as raw binary files without standard extensions
const APPDATA_ALL_FILES_EMULATORS: &[&str] = &["ryubing", "ryujinx", "cemu"];

fn is_save_file(path: &std::path::Path, include_all: bool) -> bool {
    let file_name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    // Always skip lock files and temp files
    if file_name.ends_with(".lock") || file_name.ends_with(".tmp") {
        return false;
    }
    if include_all {
        // For emulators like Ryujinx that store saves as raw files (no extension)
        // Skip common non-save extensions
        if let Some(ext) = path.extension() {
            let ext_str = ext.to_string_lossy().to_lowercase();
            let skip = ["exe", "dll", "ini", "cfg", "log", "txt", "json", "xml", "png", "jpg", "bmp", "ico", "md"];
            return !skip.contains(&ext_str.as_str());
        }
        return true; // no extension = likely raw save data
    }
    if let Some(ext) = path.extension() {
        let ext_str = ext.to_string_lossy().to_lowercase();
        SAVE_EXTENSIONS.contains(&ext_str.as_str())
    } else {
        false
    }
}

pub fn scan_saves(emulators_dir: &str) -> Vec<SaveEntry> {
    let base = PathBuf::from(emulators_dir);
    let mut entries = Vec::new();

    // Scan all directories in the emulators folder
    let emu_dirs = match fs::read_dir(&base) {
        Ok(e) => e,
        Err(_) => return entries,
    };

    for emu_entry in emu_dirs.flatten() {
        let emu_dir = emu_entry.path();
        if !emu_dir.is_dir() { continue; }
        let emu_id = emu_dir.file_name().unwrap_or_default().to_string_lossy().to_string();

        // For retroarch, find the actual base (may be nested)
        let effective_dir = if emu_id == "retroarch" {
            find_retroarch_base(&emu_dir)
        } else {
            emu_dir.clone()
        };

        let include_all = APPDATA_ALL_FILES_EMULATORS.contains(&emu_id.as_str());
        let save_dirs = save_dirs_for_emulator(&emu_id, &effective_dir);
        for (category, dir) in save_dirs {
            let walker = walkdir::WalkDir::new(&dir).max_depth(5).into_iter().filter_map(|e| e.ok());
            for file in walker {
                let path = file.path().to_path_buf();
                if !path.is_file() { continue; }
                if !is_save_file(&path, include_all) { continue; }
                let meta = match fs::metadata(&path) {
                    Ok(m) => m,
                    Err(_) => continue,
                };
                let modified = meta.modified()
                    .map(|t| {
                        let dt: chrono::DateTime<chrono::Local> = t.into();
                        dt.format("%Y-%m-%d %H:%M").to_string()
                    })
                    .unwrap_or_default();

                let rel = path.strip_prefix(&dir).unwrap_or(&path);
                entries.push(SaveEntry {
                    emulator: emu_id.clone(),
                    game_name: format!("{}/{}", category, rel.to_string_lossy().replace('\\', "/")),
                    file_name: path.file_name().unwrap_or_default().to_string_lossy().to_string(),
                    size: meta.len(),
                    modified,
                });
            }
        }
    }

    // Also scan the ROMs directory for saves that live next to ROM files
    let config_path = crate::emuworld_base_dir().join("config.json");
    if let Ok(config_data) = fs::read_to_string(&config_path) {
        if let Ok(config) = serde_json::from_str::<serde_json::Value>(&config_data) {
            if let Some(roms_dir) = config.get("roms_directory").and_then(|v| v.as_str()) {
                let roms_path = PathBuf::from(roms_dir);
                if roms_path.exists() {
                    let walker = walkdir::WalkDir::new(&roms_path).max_depth(4).into_iter().filter_map(|e| e.ok());
                    for file in walker {
                        let path = file.path().to_path_buf();
                        if !path.is_file() { continue; }
                        if !is_save_file(&path, false) { continue; }
                        let meta = match fs::metadata(&path) {
                            Ok(m) => m,
                            Err(_) => continue,
                        };
                        let modified = meta.modified()
                            .map(|t| {
                                let dt: chrono::DateTime<chrono::Local> = t.into();
                                dt.format("%Y-%m-%d %H:%M").to_string()
                            })
                            .unwrap_or_default();

                        let rel = path.strip_prefix(&roms_path).unwrap_or(&path);
                        let console = rel.components().next()
                            .map(|c| c.as_os_str().to_string_lossy().to_string())
                            .unwrap_or_else(|| "unknown".to_string());
                        entries.push(SaveEntry {
                            emulator: format!("roms/{}", console),
                            game_name: rel.to_string_lossy().replace('\\', "/").to_string(),
                            file_name: path.file_name().unwrap_or_default().to_string_lossy().to_string(),
                            size: meta.len(),
                            modified,
                        });
                    }
                }
            }
        }
    }

    entries
}

/// Folders a backup may write back into, by name: the emulators folder and the
/// user folders where emulators keep their saves. A zip only ever names one
/// of these and a path inside it, never an absolute path.
pub fn known_roots(emulators_dir: &str) -> Vec<(&'static str, PathBuf)> {
    let mut roots = vec![("emulators", PathBuf::from(emulators_dir))];
    if let Some(p) = dirs::config_dir() { roots.push(("appdata", p)); }
    if let Some(p) = dirs::data_local_dir() { roots.push(("localappdata", p)); }
    if let Some(p) = dirs::data_dir() { roots.push(("data", p)); }
    if let Some(p) = dirs::document_dir() { roots.push(("documents", p)); }
    roots
}

/// Where a save folder lives, as (root name, path inside it with `/`): the
/// most specific root wins (the emulators folder sits inside %LOCALAPPDATA%).
fn origin_of(dir: &std::path::Path, roots: &[(&'static str, PathBuf)]) -> Option<(String, String)> {
    roots
        .iter()
        .filter_map(|(name, root)| dir.strip_prefix(root).ok().map(|rel| (root.components().count(), name, rel)))
        .max_by_key(|(depth, _, _)| *depth)
        .map(|(_, name, rel)| (name.to_string(), rel.to_string_lossy().replace('\\', "/")))
}

const MANIFEST: &str = "emuworld_manifest.json";

/// Each save folder of a backup: its prefix in the zip and where it came from.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
struct ManifestFolder {
    zip: String,
    root: String,
    path: String,
}

#[derive(Debug, Serialize, Deserialize, Default)]
struct Manifest {
    folders: Vec<ManifestFolder>,
}

pub fn create_backup_zip(emulators_dir: &str) -> Result<PathBuf, String> {
    let saves = scan_saves(emulators_dir);
    if saves.is_empty() {
        return Err("No saves found to backup.".to_string());
    }

    let base = PathBuf::from(emulators_dir);
    let roots = known_roots(emulators_dir);
    let backup_dir = crate::emuworld_base_dir().join("backups");
    fs::create_dir_all(&backup_dir).map_err(|e| e.to_string())?;

    let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let zip_path = backup_dir.join(format!("emuworld_saves_{}.zip", timestamp));
    let file = fs::File::create(&zip_path).map_err(|e| e.to_string())?;
    let mut zip_writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let known_emus = [
        "retroarch", "duckstation", "pcsx2", "dolphin", "ppsspp",
        "ryubing", "cemu", "mgba", "mesen", "snes9x", "melonds", "rpcs3",
    ];

    let mut manifest = Manifest::default();
    let mut written = 0u32;
    for emu_id in &known_emus {
        let emu_dir = base.join(emu_id);
        let effective_dir = if *emu_id == "retroarch" && emu_dir.exists() {
            find_retroarch_base(&emu_dir)
        } else {
            emu_dir.clone()
        };

        let include_all = APPDATA_ALL_FILES_EMULATORS.contains(emu_id);
        let save_dirs = save_dirs_for_emulator(emu_id, &effective_dir);
        for (category, dir) in save_dirs {
            let Some((root, path)) = origin_of(&dir, &roots) else {
                crate::push_log("WARN", &format!("Sauvegarde: dossier hors des dossiers connus ignoré: {}", dir.display()));
                continue;
            };
            // The same folder found twice (install dir and %APPDATA%) is saved once;
            // two folders of the same category get distinct prefixes.
            if manifest.folders.iter().any(|f| f.root == root && f.path == path) {
                continue;
            }
            let mut prefix = format!("{}/{}", emu_id, category);
            let mut n = 2;
            while manifest.folders.iter().any(|f| f.zip == prefix) {
                prefix = format!("{}/{}-{}", emu_id, category, n);
                n += 1;
            }
            manifest.folders.push(ManifestFolder { zip: prefix.clone(), root, path });

            let walker = walkdir::WalkDir::new(&dir).max_depth(5).into_iter().filter_map(|e| e.ok());
            for entry in walker {
                let path = entry.path();
                if !path.is_file() { continue; }
                if !is_save_file(path, include_all) { continue; }
                let rel = path.strip_prefix(&dir).unwrap_or(path);
                let archive_name = format!("{}/{}", prefix, rel.to_string_lossy().replace('\\', "/"));
                let buf = match fs::read(path) {
                    Ok(b) => b,
                    Err(e) => {
                        crate::push_log("WARN", &format!("Sauvegarde: {} illisible: {}", path.display(), e));
                        continue;
                    }
                };
                zip_writer.start_file(&archive_name, options).map_err(|e| format!("Zip: {}: {}", archive_name, e))?;
                zip_writer.write_all(&buf).map_err(|e| format!("Zip: {}: {}", archive_name, e))?;
                written += 1;
            }
        }
    }

    let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    zip_writer.start_file(MANIFEST, options).map_err(|e| e.to_string())?;
    zip_writer.write_all(&manifest_json).map_err(|e| e.to_string())?;
    zip_writer.finish().map_err(|e| e.to_string())?;
    crate::push_log("INFO", &format!("Sauvegarde: {} fichiers dans {} dossiers", written, manifest.folders.len()));
    Ok(zip_path)
}

/// `a/b/c` as plain folder names only: no `..`, root or drive.
fn plain_relative(path: &str) -> Option<PathBuf> {
    let p = PathBuf::from(path);
    p.components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
        .then_some(p)
}

/// The file a zip entry goes to: the folder its manifest prefix came from,
/// or (backups made before the manifest) the emulators folder.
fn restore_target(name: &std::path::Path, manifest: &Manifest, roots: &[(&'static str, PathBuf)]) -> Option<(PathBuf, PathBuf)> {
    let name_str = name.to_string_lossy().replace('\\', "/");
    let folder = manifest
        .folders
        .iter()
        .filter(|f| name_str.starts_with(&format!("{}/", f.zip)))
        .max_by_key(|f| f.zip.len());
    match folder {
        Some(f) => {
            let root = roots.iter().find(|(n, _)| *n == f.root)?.1.clone();
            let inner = plain_relative(&name_str[f.zip.len() + 1..])?;
            let folder_path = if f.path.is_empty() { PathBuf::new() } else { plain_relative(&f.path)? };
            Some((root.clone(), root.join(folder_path).join(inner)))
        }
        None => {
            let root = roots.iter().find(|(n, _)| *n == "emulators")?.1.clone();
            Some((root.clone(), root.join(name)))
        }
    }
}

pub fn restore_backup_zip(zip_path: &str, emulators_dir: &str) -> Result<u32, String> {
    restore_backup_zip_into(zip_path, &known_roots(emulators_dir))
}

fn restore_backup_zip_into(zip_path: &str, roots: &[(&'static str, PathBuf)]) -> Result<u32, String> {
    let file = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let manifest: Manifest = match archive.by_name(MANIFEST) {
        Ok(mut entry) => {
            let mut data = Vec::new();
            entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
            serde_json::from_slice(&data).map_err(|e| format!("Manifeste de sauvegarde illisible: {}", e))?
        }
        Err(_) => {
            crate::push_log("INFO", "Restauration: ancienne sauvegarde sans manifeste, tout va dans le dossier des émulateurs");
            Manifest::default()
        }
    };
    let mut restored = 0u32;
    let mut skipped = 0u32;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() { continue; }
        if entry.size() > 512 * 1024 * 1024 {
            return Err(format!("Entrée ZIP trop volumineuse : {} octets", entry.size()));
        }
        let Some(name) = entry.enclosed_name() else {
            skipped += 1;
            continue;
        };
        if name == std::path::Path::new(MANIFEST) {
            continue;
        }
        let Some((root, dest)) = restore_target(&name, &manifest, roots) else {
            crate::push_log("WARN", &format!("Restauration: {} ignoré (dossier inconnu)", name.display()));
            skipped += 1;
            continue;
        };
        let (Some(parent), Some(file_name)) = (dest.parent(), dest.file_name()) else {
            skipped += 1;
            continue;
        };
        fs::create_dir_all(parent).map_err(|e| format!("{}: {}", parent.display(), e))?;
        // Both sides canonical (\\?\C:\… on Windows): the file itself may not exist yet.
        let canonical_root = root.canonicalize().map_err(|e| format!("{}: {}", root.display(), e))?;
        let canonical_parent = parent.canonicalize().map_err(|e| format!("{}: {}", parent.display(), e))?;
        if !canonical_parent.starts_with(&canonical_root) {
            crate::push_log("WARN", &format!("Restauration: {} ignoré (hors de {})", name.display(), root.display()));
            skipped += 1;
            continue;
        }
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        fs::write(canonical_parent.join(file_name), &buf).map_err(|e| e.to_string())?;
        restored += 1;
    }

    crate::push_log("INFO", &format!("Restauration: {} fichiers restaurés, {} ignorés", restored, skipped));
    Ok(restored)
}

// ============================================================
// B2 Cloud API
// ============================================================

pub async fn b2_authorize(key_id: &str, app_key: &str) -> Result<(String, String), String> {
    let client = reqwest::Client::new();
    let credentials = format!("{}:{}", key_id, app_key);
    let encoded = base64::engine::general_purpose::STANDARD.encode(credentials.as_bytes());

    let resp = client
        .get("https://api.backblazeb2.com/b2api/v2/b2_authorize_account")
        .header("Authorization", format!("Basic {}", encoded))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("B2 auth failed ({}): {}", status, body));
    }

    let auth: B2AuthResponse = resp.json().await.map_err(|e| e.to_string())?;
    Ok((auth.authorization_token, auth.api_url))
}

pub async fn b2_upload_file(
    api_url: &str,
    auth_token: &str,
    bucket_id: &str,
    file_name: &str,
    data: Vec<u8>,
) -> Result<String, String> {
    let client = reqwest::Client::new();

    // Get upload URL
    let get_url_resp = client
        .post(format!("{}/b2api/v2/b2_get_upload_url", api_url))
        .header("Authorization", auth_token)
        .json(&serde_json::json!({ "bucketId": bucket_id }))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !get_url_resp.status().is_success() {
        return Err(format!("B2 get_upload_url failed: {}", get_url_resp.status()));
    }

    let upload_info: B2GetUploadUrlResponse = get_url_resp.json().await.map_err(|e| e.to_string())?;

    // Calculate SHA1
    let digest = sha1_hash(&data);

    // Upload
    let resp = client
        .post(&upload_info.upload_url)
        .header("Authorization", &upload_info.authorization_token)
        .header("X-Bz-File-Name", urlencoding::encode(file_name).as_ref())
        .header("Content-Type", "application/zip")
        .header("Content-Length", data.len())
        .header("X-Bz-Content-Sha1", &digest)
        .body(data)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("B2 upload failed: {}", body));
    }

    let result: B2UploadFileResponse = resp.json().await.map_err(|e| e.to_string())?;
    Ok(result.file_id)
}

pub async fn b2_list_files(
    api_url: &str,
    auth_token: &str,
    bucket_id: &str,
    prefix: &str,
) -> Result<Vec<CloudFile>, String> {
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{}/b2api/v2/b2_list_file_names", api_url))
        .header("Authorization", auth_token)
        .json(&serde_json::json!({
            "bucketId": bucket_id,
            "prefix": prefix,
            "maxFileCount": 100
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(format!("B2 list failed: {}", resp.status()));
    }

    let list: B2ListFilesResponse = resp.json().await.map_err(|e| e.to_string())?;
    Ok(list.files.iter().map(|f| CloudFile {
        file_name: f.file_name.clone(),
        file_id: f.file_id.clone(),
        size: f.content_length,
        upload_timestamp: f.upload_timestamp,
    }).collect())
}

pub async fn b2_download_file(
    api_url: &str,
    auth_token: &str,
    file_id: &str,
) -> Result<Vec<u8>, String> {
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{}/b2api/v2/b2_download_file_by_id", api_url))
        .header("Authorization", auth_token)
        .json(&serde_json::json!({ "fileId": file_id }))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        // Try GET endpoint
        let resp2 = client
            .get(format!("{}/b2api/v2/b2_download_file_by_id?fileId={}", api_url, file_id))
            .header("Authorization", auth_token)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if !resp2.status().is_success() {
            return Err(format!("B2 download failed: {}", resp2.status()));
        }
        return resp2.bytes().await.map(|b| b.to_vec()).map_err(|e| e.to_string());
    }

    resp.bytes().await.map(|b| b.to_vec()).map_err(|e| e.to_string())
}

pub async fn b2_delete_file(
    api_url: &str,
    auth_token: &str,
    file_id: &str,
    file_name: &str,
) -> Result<(), String> {
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{}/b2api/v2/b2_delete_file_version", api_url))
        .header("Authorization", auth_token)
        .json(&serde_json::json!({
            "fileId": file_id,
            "fileName": file_name
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("B2 delete failed: {}", body));
    }

    Ok(())
}

fn sha1_hash(data: &[u8]) -> String {
    use sha1::Digest;
    let mut hasher = sha1::Sha1::new();
    hasher.update(data);
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
mod tests {
    #[test]
    fn linux_saves_are_found_in_the_xdg_folders() {
        use std::path::Path;
        let (config, data) = (Path::new("/home/me/.config"), Path::new("/home/me/.local/share"));
        let dirs = |id: &str| super::linux_save_dirs(id, config, data).into_iter().map(|(label, p)| (label, p)).collect::<Vec<_>>();
        assert_eq!(dirs("dolphin")[0], ("GC", data.join("dolphin-emu").join("GC")));
        assert_eq!(dirs("ppsspp")[0], ("SAVEDATA", config.join("ppsspp").join("PSP").join("SAVEDATA")));
        assert_eq!(dirs("duckstation")[0].1, data.join("duckstation").join("memcards"));
        assert!(dirs("ryubing")[0].1.starts_with(config.join("Ryujinx")));
        assert!(dirs("unknown").is_empty());
    }

    use super::{load_config_from, parse_config};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_path() -> PathBuf {
        let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        std::env::temp_dir().join(format!("emuworld-b2-{}-{}.json", std::process::id(), id))
    }

    #[test]
    fn parses_valid_config() {
        let config = parse_config(
            br#"{"key_id":"key","app_key":"secret","bucket_id":"bucket","bucket_name":"saves"}"#,
            &PathBuf::from("b2_config.json"),
        )
        .unwrap();
        assert_eq!(config.key_id, "key");
        assert_eq!(config.bucket_name, "saves");
    }

    #[test]
    fn corrupt_config_is_reported_and_preserved() {
        let path = test_path();
        let original = b"{invalid";
        fs::write(&path, original).unwrap();

        assert!(load_config_from(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);

        fs::remove_file(path).unwrap();
    }
    // A save restored on a PC where the file does not exist yet is written
    // (it used to be skipped on Windows: `\\?\C:` vs `C:` prefixes).
    #[test]
    fn restore_writes_saves_that_do_not_exist_yet() {
        use std::io::Write;
        let root = test_path().with_extension("");
        let emus = root.join("Emulators");
        fs::create_dir_all(&emus).unwrap();
        let zip_path = root.join("backup.zip");
        {
            let mut z = zip::ZipWriter::new(fs::File::create(&zip_path).unwrap());
            z.start_file("retroarch/saves/Pokémon Émeraude.srm", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"save").unwrap();
            z.finish().unwrap();
        }
        let restored = super::restore_backup_zip(&zip_path.to_string_lossy(), &emus.to_string_lossy()).unwrap();
        let written = emus.join("retroarch").join("saves").join("Pokémon Émeraude.srm");
        let ok = written.exists();
        fs::remove_dir_all(&root).ok();
        assert!(ok && restored == 1, "restored={} file written={}", restored, ok);
    }

    fn zip_with(path: &std::path::Path, entries: &[(&str, &[u8])]) {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, data) in entries {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn restore_puts_each_folder_back_where_its_manifest_says() {
        let root = test_path().with_extension("");
        let (emus, appdata) = (root.join("Emulators"), root.join("AppData"));
        fs::create_dir_all(&emus).unwrap();
        fs::create_dir_all(&appdata).unwrap();
        let zip_path = root.join("backup.zip");
        let manifest = br#"{"folders":[
            {"zip":"dolphin/GC","root":"appdata","path":"Dolphin Emulator/GC"},
            {"zip":"retroarch/saves","root":"emulators","path":"retroarch/RetroArch-Win64/saves"}]}"#;
        zip_with(&zip_path, &[
            ("emuworld_manifest.json", manifest),
            ("dolphin/GC/EUR/Card A/MemoryCardA.raw", b"gc"),
            ("retroarch/saves/Zelda.srm", b"ra"),
        ]);
        let roots = [("emulators", emus.clone()), ("appdata", appdata.clone())];
        let restored = super::restore_backup_zip_into(&zip_path.to_string_lossy(), &roots).unwrap();
        let gc = fs::read(appdata.join("Dolphin Emulator").join("GC").join("EUR").join("Card A").join("MemoryCardA.raw"));
        let ra = fs::read(emus.join("retroarch").join("RetroArch-Win64").join("saves").join("Zelda.srm"));
        let manifest_written = emus.join("emuworld_manifest.json").exists();
        fs::remove_dir_all(&root).ok();
        assert_eq!(restored, 2);
        assert_eq!(gc.unwrap(), b"gc");
        assert_eq!(ra.unwrap(), b"ra");
        assert!(!manifest_written);
    }

    #[test]
    fn restore_never_leaves_its_folders() {
        let root = test_path().with_extension("");
        let emus = root.join("Emulators");
        fs::create_dir_all(&emus).unwrap();
        let zip_path = root.join("backup.zip");
        let manifest = br#"{"folders":[
            {"zip":"a","root":"emulators","path":"../outside"},
            {"zip":"b","root":"system","path":"x"}]}"#;
        zip_with(&zip_path, &[("emuworld_manifest.json", manifest), ("a/x.srm", b"1"), ("b/y.srm", b"2"), ("../z.srm", b"3")]);
        let restored = super::restore_backup_zip_into(&zip_path.to_string_lossy(), &[("emulators", emus.clone())]).unwrap();
        let outside = root.join("outside").exists() || root.join("z.srm").exists();
        fs::remove_dir_all(&root).ok();
        assert_eq!(restored, 0);
        assert!(!outside);
    }

    #[test]
    fn a_save_folder_is_named_from_its_most_specific_root() {
        let local = PathBuf::from("C:/Users/me/AppData/Local");
        let emus = local.join("EmuWorld").join("Emulators");
        let roots = [("emulators", emus.clone()), ("localappdata", local.clone())];
        assert_eq!(super::origin_of(&emus.join("pcsx2").join("memcards"), &roots), Some(("emulators".into(), "pcsx2/memcards".into())));
        assert_eq!(super::origin_of(&local.join("DuckStation").join("memcards"), &roots), Some(("localappdata".into(), "DuckStation/memcards".into())));
        assert_eq!(super::origin_of(&PathBuf::from("D:/Elsewhere"), &roots), None);
    }
}
