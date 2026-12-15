//! Turns an emulator's own FPS counter on or off by rewriting one line of its
//! config file just before a launch. Pure text functions (`with_fps`) and path
//! rules (`config_file`) are kept apart from the file access (`apply_with`).
//! A config file that does not exist is never created.

use std::fs;
use std::path::{Path, PathBuf};

use crate::push_log;

/// Folders the config paths hang from (real ones come from the `dirs` crate).
pub struct Dirs {
    pub appdata: PathBuf,
    pub local_appdata: PathBuf,
    pub documents: PathBuf,
    /// Linux: `~/.config`
    pub config: PathBuf,
    /// Linux: `~/.local/share`
    pub data: PathBuf,
}

/// Config file holding the FPS counter of `emu_id`; `None` when the emulator
/// is not handled here (RetroArch has its own path in `launch_game`).
pub fn config_file(emu_id: &str, exe_dir: &Path, os: &str, dirs: &Dirs) -> Option<PathBuf> {
    let linux = os == "linux";
    let path = match emu_id {
        "dolphin" => {
            if linux {
                dirs.config.join("dolphin-emu").join("GFX.ini")
            } else {
                crate::netplay::dolphin_user_dir(exe_dir, &dirs.appdata, &dirs.documents).join("Config").join("GFX.ini")
            }
        }
        "pcsx2" => {
            if linux {
                dirs.config.join("PCSX2").join("inis").join("PCSX2.ini")
            } else if exe_dir.join("portable.ini").exists() || exe_dir.join("portable.txt").exists() {
                exe_dir.join("inis").join("PCSX2.ini")
            } else {
                dirs.documents.join("PCSX2").join("inis").join("PCSX2.ini")
            }
        }
        "duckstation" => {
            if linux {
                dirs.data.join("duckstation").join("settings.ini")
            } else if exe_dir.join("settings.ini").exists() || exe_dir.join("portable.txt").exists() {
                exe_dir.join("settings.ini")
            } else {
                dirs.local_appdata.join("DuckStation").join("settings.ini")
            }
        }
        "ppsspp" => {
            let memstick = if linux {
                dirs.config.join("ppsspp")
            } else {
                crate::netplay::ppsspp_memstick(exe_dir, &dirs.documents)
            };
            memstick.join("PSP").join("SYSTEM").join("ppsspp.ini")
        }
        "cemu" => {
            if linux {
                dirs.config.join("Cemu").join("settings.xml")
            } else if exe_dir.join("portable").is_dir() {
                exe_dir.join("portable").join("settings.xml")
            } else {
                dirs.appdata.join("Cemu").join("settings.xml")
            }
        }
        "rpcs3" => {
            if linux {
                dirs.config.join("rpcs3").join("config.yml")
            } else {
                exe_dir.join("config").join("config.yml")
            }
        }
        _ => return None,
    };
    Some(path)
}

/// `text` with the FPS counter set; `None` for an unsupported emulator, or
/// when the XML/YAML block that must hold the setting is missing.
pub fn with_fps(emu_id: &str, text: &str, on: bool) -> Option<String> {
    let text = text.trim_start_matches('\u{feff}');
    let word = |t: &'static str, f: &'static str| (if on { t } else { f }).to_string();
    let ini = |section: &str, key: &str, value: String| {
        crate::netplay::set_ini_values(text, section, &[(key, value)])
    };
    match emu_id {
        "dolphin" => Some(ini("Settings", "ShowFPS", word("True", "False"))),
        "pcsx2" => Some(ini("EmuCore/GS", "OsdShowFPS", word("true", "false"))),
        "duckstation" => Some(ini("Display", "ShowFPS", word("true", "false"))),
        "ppsspp" => {
            let flags = ini_value(text, "Graphics", "iShowStatusFlags").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
            let flags = if on { flags | 2 } else { flags & !2 };
            Some(ini("Graphics", "iShowStatusFlags", flags.to_string()))
        }
        "cemu" => cemu_with_fps(text, on),
        "rpcs3" => rpcs3_with_fps(text, on),
        _ => None,
    }
}

/// Value of `key` inside `[section]` of an INI text.
fn ini_value(text: &str, section: &str, key: &str) -> Option<String> {
    let header = format!("[{}]", section);
    let mut inside = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t.eq_ignore_ascii_case(&header);
        } else if inside {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim() == key {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

/// Lines with their own line ending kept (`\r\n`, `\n` or none).
fn lines_keeping_endings(text: &str) -> Vec<String> {
    text.split_inclusive('\n').map(str::to_string).collect()
}

fn ending_of(line: &str) -> &str {
    if line.ends_with("\r\n") {
        "\r\n"
    } else if line.ends_with('\n') {
        "\n"
    } else {
        ""
    }
}

fn indent_of(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

fn cemu_with_fps(text: &str, on: bool) -> Option<String> {
    let mut lines = lines_keeping_endings(text);
    let start = lines.iter().position(|l| l.trim() == "<Overlay>")?;
    let end = (start + 1..lines.len()).find(|&i| lines[i].trim() == "</Overlay>")?;
    let value = if on { "true" } else { "false" };
    match (start + 1..end).find(|&i| lines[i].trim_start().starts_with("<FPS>")) {
        Some(i) => {
            let new = format!("{}<FPS>{}</FPS>{}", indent_of(&lines[i]), value, ending_of(&lines[i]));
            lines[i] = new;
        }
        None => {
            let prev = &lines[end - 1];
            let eol = match ending_of(&lines[start]) {
                "" => "\n",
                e => e,
            };
            let new = format!("{}<FPS>{}</FPS>{}", indent_of(prev), value, eol);
            lines.insert(end, new);
        }
    }
    Some(lines.concat())
}

fn rpcs3_with_fps(text: &str, on: bool) -> Option<String> {
    let mut lines = lines_keeping_endings(text);
    let head = lines.iter().position(|l| l.trim() == "Performance Overlay:")?;
    let head_indent = indent_of(&lines[head]).len();
    let value = if on { "true" } else { "false" };
    // The block runs up to the next line indented no deeper than its header.
    let mut child_indent: Option<usize> = None;
    for i in head + 1..lines.len() {
        if lines[i].trim().is_empty() {
            continue;
        }
        let indent = indent_of(&lines[i]).len();
        if indent <= head_indent {
            break;
        }
        let child = *child_indent.get_or_insert(indent);
        if indent == child && lines[i].trim_start().starts_with("Enabled:") {
            let new = format!("{}Enabled: {}{}", indent_of(&lines[i]), value, ending_of(&lines[i]));
            lines[i] = new;
            return Some(lines.concat());
        }
    }
    // No `Enabled:` yet: add it right under the header.
    let eol = match ending_of(&lines[head]) {
        "" => {
            lines[head].push('\n');
            "\n".to_string()
        }
        e => e.to_string(),
    };
    let pad = " ".repeat(child_indent.unwrap_or(head_indent + 2));
    lines.insert(head + 1, format!("{}Enabled: {}{}", pad, value, eol));
    Some(lines.concat())
}

/// Reads the config of `emu_id`, sets the counter and writes it back.
/// `Some(path)` when the file was written; a missing file is left alone.
pub fn apply_with(emu_id: &str, exe_dir: &Path, os: &str, dirs: &Dirs, on: bool) -> Option<PathBuf> {
    let path = config_file(emu_id, exe_dir, os, dirs)?;
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            push_log("INFO", &format!("FPS: config de {} absente ({}), rien changé", emu_id, path.display()));
            return None;
        }
        Err(e) => {
            push_log("WARN", &format!("FPS: lecture de {} impossible ({}): {}", emu_id, path.display(), e));
            return None;
        }
    };
    let Some(new) = with_fps(emu_id, &text, on) else {
        push_log("WARN", &format!("FPS: format inattendu pour {} ({}), rien changé", emu_id, path.display()));
        return None;
    };
    if let Err(e) = fs::write(&path, new) {
        push_log("WARN", &format!("FPS: écriture de {} impossible ({}): {}", emu_id, path.display(), e));
        return None;
    }
    push_log("INFO", &format!("FPS: compteur {} pour {} ({})", if on { "activé" } else { "désactivé" }, emu_id, path.display()));
    Some(path)
}

/// `apply_with` on the real folders of this machine.
pub fn apply(emu_id: &str, exe_path: &Path, on: bool) {
    let Some(exe_dir) = exe_path.parent() else { return };
    let home = dirs::home_dir().unwrap_or_default();
    let dirs = Dirs {
        appdata: dirs::data_dir().unwrap_or_else(|| home.clone()),
        local_appdata: dirs::data_local_dir().unwrap_or_else(|| home.clone()),
        documents: dirs::document_dir().unwrap_or_else(|| home.clone()),
        config: dirs::config_dir().unwrap_or_else(|| home.clone()),
        data: dirs::data_dir().unwrap_or(home),
    };
    apply_with(emu_id, exe_dir, std::env::consts::OS, &dirs, on);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_emulators_get_their_fps_line() {
        let d = with_fps("dolphin", "[Settings]\r\nShowFPS = False\r\nWidescreenHack = True\r\n[Hacks]\r\nShowFPS = False\r\n", true).unwrap();
        assert!(d.contains("[Settings]\nShowFPS = True\nWidescreenHack = True"));
        assert!(d.contains("[Hacks]\nShowFPS = False"));
        assert!(with_fps("pcsx2", "[EmuCore/GS]\nOsdShowFPS = false\n", true).unwrap().contains("OsdShowFPS = true"));
        assert!(with_fps("duckstation", "[Display]\nShowFPS = true\n", false).unwrap().contains("ShowFPS = false"));
        assert!(with_fps("duckstation", "\u{feff}[Main]\nX = 1\n", true).unwrap().contains("[Display]\nShowFPS = true"));
        assert!(!with_fps("duckstation", "\u{feff}[Main]\nX = 1\n", true).unwrap().contains('\u{feff}'));
        assert_eq!(with_fps("mgba", "", true), None);
    }

    #[test]
    fn ppsspp_keeps_its_other_status_flags() {
        assert!(with_fps("ppsspp", "[Graphics]\niShowStatusFlags = 4\n", true).unwrap().contains("iShowStatusFlags = 6"));
        assert!(with_fps("ppsspp", "[Graphics]\niShowStatusFlags = 6\n", false).unwrap().contains("iShowStatusFlags = 4"));
        assert!(with_fps("ppsspp", "[Graphics]\nFrameSkip = 0\n", true).unwrap().contains("iShowStatusFlags = 2"));
    }

    #[test]
    fn cemu_fps_is_set_inside_the_overlay_block_only() {
        let xml = "<content>\r\n  <Overlay>\r\n    <Position>1</Position>\r\n    <FPS>false</FPS>\r\n  </Overlay>\r\n  <Notification>\r\n    <FPS>false</FPS>\r\n  </Notification>\r\n</content>\r\n";
        let out = with_fps("cemu", xml, true).unwrap();
        assert!(out.contains("<Overlay>\r\n    <Position>1</Position>\r\n    <FPS>true</FPS>\r\n  </Overlay>"));
        assert!(out.contains("<Notification>\r\n    <FPS>false</FPS>"));
        let no_fps = with_fps("cemu", "<content>\n  <Overlay>\n    <Position>1</Position>\n  </Overlay>\n</content>\n", true).unwrap();
        assert!(no_fps.contains("<FPS>true</FPS>\n  </Overlay>"));
        assert_eq!(with_fps("cemu", "<content></content>", true), None);
    }

    #[test]
    fn rpcs3_switches_its_performance_overlay_only() {
        let yml = "Video:\r\n  Performance Overlay:\r\n    Enabled: false\r\n    Enable Framerate Graph: false\r\n  Shader Loading Dialog:\r\n    Enabled: false\r\nNet:\r\n  Enabled: false\r\n";
        let out = with_fps("rpcs3", yml, true).unwrap();
        assert!(out.contains("Performance Overlay:\r\n    Enabled: true\r\n    Enable Framerate Graph: false"));
        assert!(out.contains("Shader Loading Dialog:\r\n    Enabled: false"));
        assert!(out.contains("Net:\r\n  Enabled: false"));
        assert_eq!(with_fps("rpcs3", "Video:\n  Renderer: Vulkan\n", true), None);
        // A block without its `Enabled:` line gets one, and the next block is untouched.
        let bare = with_fps("rpcs3", "Video:\n  Performance Overlay:\n    Enable Framerate Graph: false\n  Other:\n    Enabled: false\n", true).unwrap();
        assert!(bare.contains("Performance Overlay:\n    Enabled: true\n    Enable Framerate Graph: false"));
        assert!(bare.contains("Other:\n    Enabled: false"));
    }

    fn temp_dirs(tag: &str) -> (PathBuf, PathBuf, Dirs) {
        let root = std::env::temp_dir().join(format!("emuworld_fps_{}_{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let exe_dir = root.join("emu");
        fs::create_dir_all(&exe_dir).unwrap();
        let dirs = Dirs {
            appdata: root.join("appdata"),
            local_appdata: root.join("local"),
            documents: root.join("docs"),
            config: root.join("config"),
            data: root.join("data"),
        };
        (root, exe_dir, dirs)
    }

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
    }

    #[test]
    fn config_files_are_found_on_windows_and_linux() {
        let (root, exe, d) = temp_dirs("paths");
        let cf = |id: &str, os: &str| config_file(id, &exe, os, &d);

        // Windows, nothing portable.
        assert_eq!(cf("pcsx2", "windows"), Some(d.documents.join("PCSX2/inis/PCSX2.ini")));
        assert_eq!(cf("duckstation", "windows"), Some(d.local_appdata.join("DuckStation/settings.ini")));
        assert_eq!(cf("dolphin", "windows"), Some(d.appdata.join("Dolphin Emulator/Config/GFX.ini")));
        assert_eq!(cf("ppsspp", "windows"), Some(exe.join("memstick/PSP/SYSTEM/ppsspp.ini")));
        assert_eq!(cf("cemu", "windows"), Some(d.appdata.join("Cemu/settings.xml")));
        assert_eq!(cf("rpcs3", "windows"), Some(exe.join("config/config.yml")));

        // Linux.
        assert_eq!(cf("pcsx2", "linux"), Some(d.config.join("PCSX2/inis/PCSX2.ini")));
        assert_eq!(cf("duckstation", "linux"), Some(d.data.join("duckstation/settings.ini")));
        assert_eq!(cf("dolphin", "linux"), Some(d.config.join("dolphin-emu/GFX.ini")));
        assert_eq!(cf("ppsspp", "linux"), Some(d.config.join("ppsspp/PSP/SYSTEM/ppsspp.ini")));
        assert_eq!(cf("cemu", "linux"), Some(d.config.join("Cemu/settings.xml")));
        assert_eq!(cf("rpcs3", "linux"), Some(d.config.join("rpcs3/config.yml")));

        // Not handled here.
        assert_eq!(cf("mgba", "windows"), None);
        assert_eq!(cf("retroarch", "linux"), None);

        // Portable installs (Windows).
        touch(&exe.join("portable.ini"));
        assert_eq!(cf("pcsx2", "windows"), Some(exe.join("inis/PCSX2.ini")));
        touch(&exe.join("settings.ini"));
        assert_eq!(cf("duckstation", "windows"), Some(exe.join("settings.ini")));
        touch(&exe.join("portable.txt"));
        assert_eq!(cf("dolphin", "windows"), Some(exe.join("User/Config/GFX.ini")));
        fs::create_dir_all(exe.join("portable")).unwrap();
        assert_eq!(cf("cemu", "windows"), Some(exe.join("portable/settings.xml")));
        // portable.txt alone is enough for PCSX2 and DuckStation.
        fs::remove_file(exe.join("portable.ini")).unwrap();
        fs::remove_file(exe.join("settings.ini")).unwrap();
        assert_eq!(cf("pcsx2", "windows"), Some(exe.join("inis/PCSX2.ini")));
        assert_eq!(cf("duckstation", "windows"), Some(exe.join("settings.ini")));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn apply_rewrites_an_existing_config_and_never_creates_one() {
        let (root, exe, d) = temp_dirs("apply");
        let gfx = d.config.join("dolphin-emu/GFX.ini");

        assert_eq!(apply_with("dolphin", &exe, "linux", &d, true), None);
        assert!(!gfx.exists());
        assert!(!d.config.exists(), "no folder is created either");

        fs::create_dir_all(gfx.parent().unwrap()).unwrap();
        fs::write(&gfx, "[Settings]\nShowFPS = False\n").unwrap();
        assert_eq!(apply_with("dolphin", &exe, "linux", &d, true), Some(gfx.clone()));
        assert!(fs::read_to_string(&gfx).unwrap().contains("ShowFPS = True"));

        let cemu = d.config.join("Cemu/settings.xml");
        fs::create_dir_all(cemu.parent().unwrap()).unwrap();
        let xml = "<content>\r\n  <Notification>\r\n    <FPS>false</FPS>\r\n  </Notification>\r\n</content>\r\n";
        fs::write(&cemu, xml).unwrap();
        assert_eq!(apply_with("cemu", &exe, "linux", &d, true), None);
        assert_eq!(fs::read_to_string(&cemu).unwrap(), xml);
        let _ = fs::remove_dir_all(root);
    }
}
