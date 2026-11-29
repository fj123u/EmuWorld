use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SetupFile {
    pub url: String,
    /// Relative path inside the emulator install dir (e.g. "keys.txt" or "portable/system/prod.keys")
    pub dest: String,
    /// If true, the downloaded file is a zip that should be extracted at `dest` (treated as dir)
    pub extract: bool,
    /// Optional SHA256 hex digest — if set, downloaded file is verified before install
    #[serde(default)]
    pub expected_sha256: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct EmulatorInfo {
    pub id: String,
    pub name: String,
    pub console: String,
    pub description: String,
    pub download_url: String,
    pub executable_name: String,
    pub supported_extensions: Vec<String>,
    pub icon: String,
    pub website: String,
    /// "zip" or "7z" — determines extraction method
    pub archive_type: String,
    pub category: String,
    /// Optional: libretro core filename (e.g., "mame_libretro.dll")
    pub core_name: Option<String>,
    /// Optional: extra files to download after install (keys, firmware, BIOS)
    #[serde(default)]
    pub setup_files: Vec<SetupFile>,
}

/// PS3 system software 4.93, from Sony's update server (the md5 in the path
/// is the file's).
pub const PS3_FIRMWARE_URL: &str = "http://dus01.ps3.update.playstation.net/update/ps3/image/us/2026_0318_a2b60b6ac1d2e49e230144345616927c/PS3UPDAT.PUP";
pub const PS3_FIRMWARE_SHA256: &str = "158471fd834f8ea8036136b6aab43cd86c7ba73d79ca30e0af3c0fe0001cf365";

/// Source type for update checks
pub enum UpdateSource {
    GitHub(&'static str, &'static str),          // (owner/repo, current_version)
    Forgejo(&'static str, &'static str),         // (api_base_url, current_version)
    DolphinEmu(&'static str),                    // current_version
}

/// Returns update source info for emulators that support auto-update
pub fn update_info(id: &str) -> Option<UpdateSource> {
    match id {
        "mesen" => Some(UpdateSource::GitHub("SourMesen/Mesen2", "2.1.1")),
        "mgba" => Some(UpdateSource::GitHub("mgba-emu/mgba", "0.10.5")),
        "snes9x" => Some(UpdateSource::GitHub("snes9xgit/snes9x", "1.63")),
        "dolphin" => Some(UpdateSource::DolphinEmu(if cfg!(windows) { "2412" } else { LINUX_DOLPHIN_VERSION })),
        "melonds" => Some(UpdateSource::GitHub("melonDS-emu/melonDS", "1.1")),
        "azahar" => Some(UpdateSource::GitHub("azahar-emu/azahar", "2125.1.2")),
        "cemu" => Some(UpdateSource::GitHub("cemu-project/Cemu", "2.6")),
        "duckstation" => Some(UpdateSource::GitHub("stenzek/duckstation", "latest")),
        "pcsx2" => Some(UpdateSource::GitHub("PCSX2/pcsx2", "2.6.3")),
        "ppsspp" => Some(UpdateSource::GitHub("hrydgard/ppsspp", "1.20.3")),
        "flycast" => Some(UpdateSource::GitHub("flyinghead/flycast", "2.6")),
        "xemu" => Some(UpdateSource::GitHub("xemu-project/xemu", "0.8.135")),
        "shadps4" => Some(UpdateSource::GitHub("shadps4-emu/shadPS4", "0.21.0")),
        "kytyps5" => Some(UpdateSource::GitHub("KytyPS5/KytyPS5", "KytyPS5-2026-11-11-bc934ef")),
        "xenia" => Some(UpdateSource::GitHub("xenia-canary/xenia-canary", "29311dd")),
        "project64" => Some(UpdateSource::GitHub("pj64team/Project64-Legacy", "1.6.4")),
        "lichii" => Some(UpdateSource::GitHub("zortos293/Lichii", "build-160")),
        "ryubing" => Some(UpdateSource::Forgejo("https://git.ryujinx.app/api/v1/repos/projects/Ryubing/releases?limit=1", "1.3.3")),
        _ => None,
    }
}

const WINDOWS_RETROARCH_URL: &str = "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z";
const LINUX_RETROARCH_URL: &str = "https://buildbot.libretro.com/stable/1.20.0/linux/x86_64/RetroArch.7z";
const LINUX_RETROARCH_EXE: &str = "RetroArch-Linux-x86_64.AppImage";
const LINUX_DOLPHIN_VERSION: &str = "2609b";
const WINDOWS_CORES: &str = "https://buildbot.libretro.com/nightly/windows/x86_64/latest/";

/// RetroArch's program on this OS (the Linux archive holds an AppImage).
#[cfg(windows)]
pub const RETROARCH_EXE: &str = "retroarch.exe";
#[cfg(not(windows))]
pub const RETROARCH_EXE: &str = LINUX_RETROARCH_EXE;

/// Where RetroArch keeps retroarch.cfg, cores, saves, states and BIOS
/// files, from its program: next to retroarch.exe on Windows; on Linux the
/// AppImage's portable home (`<AppImage>.home/.config/retroarch`, shipped in
/// the buildbot archive: RetroArch then never touches ~/.config).
pub fn retroarch_data_dir_for(exe: &std::path::Path, os: &str) -> std::path::PathBuf {
    if os == "windows" {
        return exe.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    }
    let mut home = exe.as_os_str().to_owned();
    home.push(".home");
    std::path::PathBuf::from(home).join(".config").join("retroarch")
}

/// [`retroarch_data_dir_for`] on this OS.
pub fn retroarch_data_dir(exe: &std::path::Path) -> std::path::PathBuf {
    retroarch_data_dir_for(exe, std::env::consts::OS)
}

/// KytyPS5's launcher (the program to open without a game) on this OS.
pub fn kyty_launcher_name() -> &'static str {
    if cfg!(windows) { "kyty_launcher.exe" } else { "kyty_launcher" }
}

/// The executable of an emulator of this OS's catalog ("Dolphin.exe" or
/// "Dolphin.AppImage"), or `fallback` when the id is unknown.
pub fn executable_of(id: &str, fallback: &str) -> String {
    get_catalog().into_iter().find(|e| e.id == id).map(|e| e.executable_name).unwrap_or_else(|| fallback.to_string())
}

/// The RetroArch archive for this OS.
pub fn retroarch_url() -> &'static str {
    if cfg!(windows) { WINDOWS_RETROARCH_URL } else { LINUX_RETROARCH_URL }
}

/// A libretro core's file on `os`: the catalog names the Windows DLL
/// ("mesen_libretro.dll"), Linux loads "mesen_libretro.so".
pub fn core_file_for(windows_name: &str, os: &str) -> String {
    match windows_name.strip_suffix(".dll") {
        Some(stem) if os != "windows" => format!("{}.so", stem),
        _ => windows_name.to_string(),
    }
}

/// [`core_file_for`] on this OS.
pub fn core_file(windows_name: &str) -> String {
    core_file_for(windows_name, std::env::consts::OS)
}

/// The libretro buildbot's zip of a core file for `os`.
pub fn core_url_for(core_file: &str, os: &str) -> String {
    let platform = if os == "windows" { "windows" } else { "linux" };
    format!("https://buildbot.libretro.com/nightly/{}/x86_64/latest/{}.zip", platform, core_file)
}

/// [`core_url_for`] on this OS.
pub fn core_url(core_file: &str) -> String {
    core_url_for(core_file, std::env::consts::OS)
}

/// Extension of a libretro core on this OS.
pub fn core_extension() -> &'static str {
    if cfg!(windows) { ".dll" } else { ".so" }
}

/// Dolphin's download for a release ("2609b") on `os`.
pub fn dolphin_download_url(version: &str, os: &str) -> String {
    let file = if os == "windows" { format!("dolphin-{}-x64.7z", version) } else { format!("dolphin-{}-x64.AppImage", version) };
    format!("https://dl.dolphin-emu.org/releases/{}/{}", version, file)
}

/// (download url, executable, archive type) of an emulator's Linux build,
/// checked on the release pages on 2026-11-23. AppImages are saved under a
/// fixed name so launching and updating never depend on the release's file
/// name. None: no Linux build (Project64 — RetroArch N64 covers the
/// console) or one too experimental to offer (Xenia).
fn linux_build(id: &str) -> Option<(String, &'static str, &'static str)> {
    let gh = |repo: &str, tag: &str, file: &str| format!("https://github.com/{}/releases/download/{}/{}", repo, tag, file);
    Some(match id {
        "mesen" => (gh("SourMesen/Mesen2", "2.1.1", "Mesen_2.1.1_Linux_x64.zip"), "Mesen", "zip"),
        "mgba" => (gh("mgba-emu/mgba", "0.10.5", "mGBA-0.10.5-appimage-x64.appimage"), "mGBA.AppImage", "appimage"),
        "snes9x" => (gh("snes9xgit/snes9x", "1.63", "Snes9x-1.63-x86_64.AppImage"), "Snes9x.AppImage", "appimage"),
        "dolphin" => (dolphin_download_url(LINUX_DOLPHIN_VERSION, "linux"), "Dolphin.AppImage", "appimage"),
        "melonds" => (gh("melonDS-emu/melonDS", "1.1", "melonDS-1.1-appimage-x86_64.zip"), "melonDS-x86_64.AppImage", "zip"),
        "azahar" => (gh("azahar-emu/azahar", "2125.1.2", "azahar.AppImage"), "azahar.AppImage", "appimage"),
        "cemu" => (gh("cemu-project/Cemu", "v2.6", "Cemu-2.6-x86_64.AppImage"), "Cemu.AppImage", "appimage"),
        "ryubing" => ("https://git.ryujinx.app/projects/Ryubing/releases/download/1.3.3/ryujinx-1.3.3-linux_x64.tar.gz".to_string(), "Ryujinx", "tar.gz"),
        "lichii" => (gh("zortos293/Lichii", "build-160", "lichii-linux-x86_64-pgo.AppImage"), "lichii.AppImage", "appimage"),
        "duckstation" => (gh("stenzek/duckstation", "latest", "DuckStation-x64.AppImage"), "DuckStation.AppImage", "appimage"),
        "pcsx2" => (gh("PCSX2/pcsx2", "v2.6.3", "pcsx2-v2.6.3-linux-appimage-x64-Qt.AppImage"), "pcsx2-qt.AppImage", "appimage"),
        "rpcs3" => (gh("RPCS3/rpcs3-binaries-linux", "build-ffeb16fe1ec7a6a62ac317270dab20197b060ef9", "rpcs3-v0.0.37-18146-ffeb16fe_linux64.AppImage"), "rpcs3.AppImage", "appimage"),
        "ppsspp" => (gh("hrydgard/ppsspp", "v1.20.3", "PPSSPP-v1.20.3-anylinux-x86_64.AppImage"), "PPSSPP.AppImage", "appimage"),
        "flycast" => (gh("flyinghead/flycast", "v2.6", "flycast-x86_64.AppImage"), "flycast.AppImage", "appimage"),
        "xemu" => (gh("xemu-project/xemu", "v0.8.135", "xemu-0.8.135-x86_64.AppImage"), "xemu.AppImage", "appimage"),
        "shadps4" => (gh("shadps4-emu/shadPS4", "v.0.21.0", "shadps4-linux-sdl-0.21.0.zip"), "Shadps4-sdl.AppImage", "zip"),
        "kytyps5" => (gh("KytyPS5/KytyPS5", "KytyPS5-2026-11-11-bc934ef", "KytyPS5-2026-11-11-bc934ef-Linux-x86_64.tar.gz"), "kyty_emulator", "tar.gz"),
        _ => return None,
    })
}

/// The catalog's entry as it installs on Linux, or None when the emulator
/// has no Linux build.
fn linux_variant(mut emu: EmulatorInfo) -> Option<EmulatorInfo> {
    if emu.id.starts_with("retroarch") {
        emu.download_url = LINUX_RETROARCH_URL.to_string();
        emu.executable_name = LINUX_RETROARCH_EXE.to_string();
        emu.archive_type = "7z".to_string();
        emu.core_name = emu.core_name.map(|core| core_file_for(&core, "linux"));
        for sf in &mut emu.setup_files {
            if let Some(core) = sf.url.strip_prefix(WINDOWS_CORES).and_then(|f| f.strip_suffix(".zip")) {
                sf.url = core_url_for(&core_file_for(core, "linux"), "linux");
            }
        }
        return Some(emu);
    }
    let (url, exe, kind) = linux_build(&emu.id)?;
    emu.download_url = url;
    emu.executable_name = exe.to_string();
    emu.archive_type = kind.to_string();
    Some(emu)
}

/// The catalog for `os` ("windows", or the Linux builds anywhere else).
pub fn catalog_for(os: &str) -> Vec<EmulatorInfo> {
    let catalog = windows_catalog();
    if os == "windows" {
        catalog
    } else {
        catalog.into_iter().filter_map(linux_variant).collect()
    }
}

/// Returns the built-in catalog of supported emulators for this OS.
pub fn get_catalog() -> Vec<EmulatorInfo> {
    catalog_for(std::env::consts::OS)
}

/// The catalog's Windows builds (the reference: other OSes derive from it).
fn windows_catalog() -> Vec<EmulatorInfo> {
    vec![
        // ═══════════════════════════════════════════════════════════
        //  NINTENDO
        // ═══════════════════════════════════════════════════════════
        EmulatorInfo {
            id: "mesen".to_string(),
            name: "Mesen 2".to_string(),
            console: "NES".to_string(),
            description: "Industry-leading accuracy for NES, SNES, and Game Boy. High-performance 64-bit emulator.".to_string(),
            download_url: "https://github.com/SourMesen/Mesen2/releases/download/2.1.1/Mesen_2.1.1_Windows.zip".to_string(),
            executable_name: "Mesen.exe".to_string(),
            supported_extensions: vec!["nes".to_string(), "fds".to_string(), "nsf".to_string()],
            icon: "🧬".to_string(),
            website: "https://www.mesen.ca/".to_string(),
            archive_type: "zip".to_string(),
            category: "Nintendo".to_string(),
            core_name: None,
            setup_files: vec![],
        },
        EmulatorInfo {
            id: "mgba".to_string(),
            name: "mGBA".to_string(),
            console: "Game Boy Advance".to_string(),
            description: "A fast and accurate GBA emulator. Also supports Game Boy and Game Boy Color.".to_string(),
            download_url: "https://github.com/mgba-emu/mgba/releases/download/0.10.5/mGBA-0.10.5-win64.7z".to_string(),
            executable_name: "mGBA.exe".to_string(),
            supported_extensions: vec!["gba".to_string(), "gb".to_string(), "gbc".to_string()],
            icon: "🟢".to_string(),
            website: "https://mgba.io".to_string(),
            archive_type: "7z".to_string(),
            category: "Nintendo".to_string(),
            core_name: None,
            setup_files: vec![],
        },
        EmulatorInfo {
            id: "snes9x".to_string(),
            name: "Snes9x".to_string(),
            console: "Super Nintendo".to_string(),
            description: "A portable, freeware Super Nintendo Entertainment System emulator.".to_string(),
            download_url: "https://github.com/snes9xgit/snes9x/releases/download/1.63/snes9x-1.63-win32-x64.zip".to_string(),
            executable_name: "snes9x-x64.exe".to_string(),
            supported_extensions: vec!["sfc".to_string(), "smc".to_string()],
            icon: "🟣".to_string(),
            website: "https://www.snes9x.com".to_string(),
            archive_type: "zip".to_string(),
            category: "Nintendo".to_string(),
            core_name: None,
            setup_files: vec![],
        },
        EmulatorInfo {
            id: "project64".to_string(),
            name: "Project64".to_string(),
            console: "Nintendo 64".to_string(),
            description: "The leading N64 emulator with great compatibility and plugin support.".to_string(),
            download_url: "https://github.com/pj64team/Project64-Legacy/releases/download/Project64-1.6.4/Project64.Legacy.v1.6.4.The.End.-.2024.06.22.zip".to_string(),
            executable_name: "Project64.exe".to_string(),
            supported_extensions: vec!["z64".to_string(), "n64".to_string(), "v64".to_string()],
            icon: "🟡".to_string(),
            website: "https://www.pj64-emu.com".to_string(),
            archive_type: "zip".to_string(),
            category: "Nintendo".to_string(),
            core_name: None,
            setup_files: vec![],
        },
        EmulatorInfo {
            id: "dolphin".to_string(),
            name: "Dolphin".to_string(),
            console: "GameCube / Wii".to_string(),
            description: "The gold standard emulator for GameCube and Wii games.".to_string(),
            download_url: "https://dl.dolphin-emu.org/releases/2412/dolphin-2412-x64.7z".to_string(),
            executable_name: "Dolphin.exe".to_string(),
            supported_extensions: vec!["iso".to_string(), "gcm".to_string(), "wbfs".to_string(), "rvz".to_string(), "ciso".to_string(), "gcz".to_string(), "nkit.iso".to_string()],
            icon: "🐬".to_string(),
            website: "https://dolphin-emu.org".to_string(),
            archive_type: "7z".to_string(),
            category: "Nintendo".to_string(),
            core_name: None,
            setup_files: vec![],
        },
        EmulatorInfo {
            id: "melonds".to_string(),
            name: "melonDS".to_string(),
            console: "Nintendo DS".to_string(),
            description: "A modern Nintendo DS and DSi emulator focused on accuracy and performance.".to_string(),
            download_url: "https://github.com/melonDS-emu/melonDS/releases/download/1.1/melonDS-1.1-windows-x86_64.zip".to_string(),
            executable_name: "melonDS.exe".to_string(),
            supported_extensions: vec!["nds".to_string(), "ds".to_string()],
            icon: "📱".to_string(),
            website: "https://melonds.kuribo64.net".to_string(),
            archive_type: "zip".to_string(),
            category: "Nintendo".to_string(),
            core_name: None,
            setup_files: vec![],
        },
        EmulatorInfo {
            id: "azahar".to_string(),
            name: "Azahar".to_string(),
            console: "Nintendo 3DS".to_string(),
            description: "Fork maintenu de Citra — émule la Nintendo 3DS avec bonne compatibilité et performances.".to_string(),
            download_url: "https://github.com/azahar-emu/azahar/releases/download/2125.1.2/azahar-windows-msvc-2125.1.2.zip".to_string(),
            executable_name: "azahar.exe".to_string(),
            supported_extensions: vec!["3ds".to_string(), "cci".to_string(), "cxi".to_string(), "app".to_string(), "3dsx".to_string(), "cia".to_string()],
            icon: "🌸".to_string(),
            website: "https://azahar-emu.org/".to_string(),
            archive_type: "zip".to_string(),
            category: "Nintendo".to_string(),
            core_name: None,
            setup_files: vec![],
        },
        EmulatorInfo {
            id: "cemu".to_string(),
            name: "Cemu".to_string(),
            console: "Wii U".to_string(),
            description: "Highly polished Wii U emulator capable of running major titles at 4K and beyond.".to_string(),
            download_url: "https://github.com/cemu-project/Cemu/releases/download/v2.6/cemu-2.6-windows-x64.zip".to_string(),
            executable_name: "Cemu.exe".to_string(),
            supported_extensions: vec!["wud".to_string(), "wux".to_string(), "rpx".to_string()],
            icon: "📽️".to_string(),
            website: "https://cemu.info".to_string(),
            archive_type: "zip".to_string(),
            category: "Nintendo".to_string(),
            core_name: None,
            setup_files: vec![
                SetupFile {
                    url: "https://gist.githubusercontent.com/MuTLY/7876de98811aac72b13b31c24c84b5be/raw/keys.txt".to_string(),
                    dest: "keys.txt".to_string(),
                    extract: false,
                    expected_sha256: None,
                },
            ],
        },
        EmulatorInfo {
            id: "ryubing".to_string(),
            name: "Ryubing".to_string(),
            console: "Nintendo Switch".to_string(),
            description: "A community fork of Ryujinx for Nintendo Switch emulation. Fast, accurate, and actively maintained on GitLab.".to_string(),
            download_url: "https://git.ryujinx.app/projects/Ryubing/releases/download/1.3.3/ryujinx-1.3.3-win_x64.zip".to_string(),
            executable_name: "Ryujinx.exe".to_string(),
            supported_extensions: vec!["nca".to_string(), "nro".to_string(), "nsp".to_string(), "xci".to_string()],
            icon: "🎮".to_string(),
            website: "https://git.ryujinx.app/ryubing/ryujinx".to_string(),
            archive_type: "zip".to_string(),
            category: "Nintendo".to_string(),
            core_name: None,
            setup_files: vec![
                SetupFile {
                    url: "https://raw.githubusercontent.com/THZoria/NX_Firmware/master/prod.keys".to_string(),
                    dest: "portable/system/prod.keys".to_string(),
                    extract: false,
                    expected_sha256: None,
                },
                SetupFile {
                    url: "https://github.com/THZoria/NX_Firmware/releases/download/22.1.0/Firmware.22.1.0.zip".to_string(),
                    dest: "portable/system/Contents/registered".to_string(),
                    extract: true,
                    expected_sha256: None,
                },
            ],
        },
        // Lichii also reads nsp / xci, but only `nup` (Switch 2 packages) is declared:
        // Switch games stay with Ryubing. No keys or firmware are downloaded for it.
        // Not run in portable mode on purpose: an update replaces the whole
        // install folder, and a `user/` folder in it would lose the saves.
        EmulatorInfo {
            id: "lichii".to_string(),
            name: "Lichii".to_string(),
            console: "Nintendo Switch 2".to_string(),
            description: "Émulateur Nintendo Switch 2 très expérimental (un à deux builds par jour) : peu de jeux tournent, et il demande un PC puissant. Jeux au format .nup. Réglages et sauvegardes dans %APPDATA%\\lichii.".to_string(),
            download_url: "https://github.com/zortos293/Lichii/releases/download/build-160/lichii-windows-x86_64-pgo.zip".to_string(),
            executable_name: "lichii.exe".to_string(),
            supported_extensions: vec!["nup".to_string()],
            icon: "🎮".to_string(),
            website: "https://github.com/zortos293/Lichii".to_string(),
            archive_type: "zip".to_string(),
            category: "Nintendo".to_string(),
            core_name: None,
            setup_files: vec![],
        },
        EmulatorInfo {
            id: "retroarch-nes".to_string(),
            name: "RetroArch (NES)".to_string(),
            console: "NES".to_string(),
            description: "NES via RetroArch's Mesen core. Supports netplay.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["nes".to_string(), "fds".to_string(), "nsf".to_string()],
            icon: "🎮".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Nintendo".to_string(),
            core_name: Some("mesen_libretro.dll".to_string()),
            setup_files: vec![
                SetupFile {
                    url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/mesen_libretro.dll.zip".to_string(),
                    dest: "cores".to_string(),
                    extract: true,
                    expected_sha256: None,
                },
            ],
        },
        EmulatorInfo {
            id: "retroarch-snes".to_string(),
            name: "RetroArch (SNES)".to_string(),
            console: "Super Nintendo".to_string(),
            description: "Super Nintendo via RetroArch's Snes9x core. Supports netplay.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["sfc".to_string(), "smc".to_string()],
            icon: "🟣".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Nintendo".to_string(),
            core_name: Some("snes9x_libretro.dll".to_string()),
            setup_files: vec![
                SetupFile {
                    url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/snes9x_libretro.dll.zip".to_string(),
                    dest: "cores".to_string(),
                    extract: true,
                    expected_sha256: None,
                },
            ],
        },
        EmulatorInfo {
            id: "retroarch-gba".to_string(),
            name: "RetroArch (GBA)".to_string(),
            console: "Game Boy Advance".to_string(),
            description: "Game Boy Advance via RetroArch's mGBA core. Supports netplay.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["gba".to_string(), "gb".to_string(), "gbc".to_string()],
            icon: "🟢".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Nintendo".to_string(),
            core_name: Some("mgba_libretro.dll".to_string()),
            setup_files: vec![
                SetupFile {
                    url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/mgba_libretro.dll.zip".to_string(),
                    dest: "cores".to_string(),
                    extract: true,
                    expected_sha256: None,
                },
            ],
        },
        EmulatorInfo {
            id: "retroarch-n64".to_string(),
            name: "RetroArch (N64)".to_string(),
            console: "Nintendo 64".to_string(),
            description: "Nintendo 64 via RetroArch's Mupen64Plus-Next core. Supports netplay.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["n64".to_string(), "z64".to_string(), "v64".to_string()],
            icon: "🟡".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Nintendo".to_string(),
            core_name: Some("mupen64plus_next_libretro.dll".to_string()),
            setup_files: vec![
                SetupFile {
                    url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/mupen64plus_next_libretro.dll.zip".to_string(),
                    dest: "cores".to_string(),
                    extract: true,
                    expected_sha256: None,
                },
            ],
        },
        EmulatorInfo {
            id: "retroarch-nds".to_string(),
            name: "RetroArch (DS)".to_string(),
            console: "Nintendo DS".to_string(),
            description: "Nintendo DS via RetroArch's melonDS core. Supports netplay.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["nds".to_string()],
            icon: "📱".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Nintendo".to_string(),
            core_name: Some("melonds_libretro.dll".to_string()),
            setup_files: vec![
                SetupFile {
                    url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/melonds_libretro.dll.zip".to_string(),
                    dest: "cores".to_string(),
                    extract: true,
                    expected_sha256: None,
                },
            ],
        },
        EmulatorInfo {
            id: "retroarch-dc".to_string(),
            name: "RetroArch (Dreamcast)".to_string(),
            console: "Dreamcast".to_string(),
            description: "Sega Dreamcast via RetroArch's Flycast core. Supports netplay.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["cdi".to_string(), "gdi".to_string(), "chd".to_string(), "cue".to_string()],
            icon: "🌀".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Sega".to_string(),
            core_name: Some("flycast_libretro.dll".to_string()),
            setup_files: vec![
                SetupFile {
                    url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/flycast_libretro.dll.zip".to_string(),
                    dest: "cores".to_string(),
                    extract: true,
                    expected_sha256: None,
                },
            ],
        },
        EmulatorInfo {
            id: "retroarch-vb".to_string(),
            name: "RetroArch (Virtual Boy)".to_string(),
            console: "Virtual Boy".to_string(),
            description: "Nintendo Virtual Boy via RetroArch's Beetle VB core.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["vb".to_string(), "vboy".to_string()],
            icon: "🔴".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Nintendo".to_string(),
            core_name: Some("mednafen_vb_libretro.dll".to_string()),
            setup_files: vec![
                SetupFile {
                    url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/mednafen_vb_libretro.dll.zip".to_string(),
                    dest: "cores".to_string(),
                    extract: true,
                    expected_sha256: None,
                },
            ],
        },
        // ═══════════════════════════════════════════════════════════
        //  SONY
        // ═══════════════════════════════════════════════════════════
        EmulatorInfo {
            id: "duckstation".to_string(),
            name: "DuckStation".to_string(),
            console: "PlayStation 1".to_string(),
            description: "A PS1 emulator focused on playability, speed, and long-term maintainability.".to_string(),
            download_url: "https://github.com/stenzek/duckstation/releases/download/latest/duckstation-windows-x64-release.zip".to_string(),
            executable_name: "duckstation-qt-x64-ReleaseLTCG.exe".to_string(),
            supported_extensions: vec!["bin".to_string(), "iso".to_string(), "cue".to_string(), "chd".to_string()],
            icon: "⚪".to_string(),
            website: "https://www.duckstation.org".to_string(),
            archive_type: "zip".to_string(),
            category: "Sony".to_string(),
            core_name: None,
            setup_files: vec![
                SetupFile {
                    url: "https://ps1emulator.com/SCPH1001.BIN".to_string(),
                    dest: "bios/SCPH1001.BIN".to_string(),
                    extract: false,
                    expected_sha256: None,
                },
            ],
        },
        EmulatorInfo {
            id: "pcsx2".to_string(),
            name: "PCSX2".to_string(),
            console: "PlayStation 2".to_string(),
            description: "The most trusted PlayStation 2 emulator with Qt interface and Vulkan support.".to_string(),
            download_url: "https://github.com/PCSX2/pcsx2/releases/download/v2.6.3/pcsx2-v2.6.3-windows-x64-Qt.7z".to_string(),
            executable_name: "pcsx2-qt.exe".to_string(),
            supported_extensions: vec!["iso".to_string(), "bin".to_string(), "chd".to_string()],
            icon: "🔵".to_string(),
            website: "https://pcsx2.net".to_string(),
            archive_type: "7z".to_string(),
            category: "Sony".to_string(),
            core_name: None,
            setup_files: vec![
                SetupFile {
                    url: "https://archive.org/download/ps2-bios-megadump/PS2_BIOS.zip".to_string(),
                    dest: "bios".to_string(),
                    extract: true,
                    expected_sha256: None,
                },
            ],
        },
        EmulatorInfo {
            id: "rpcs3".to_string(),
            name: "RPCS3".to_string(),
            console: "PlayStation 3".to_string(),
            description: "The world's first open-source PlayStation 3 emulator and debugger.".to_string(),
            download_url: "https://github.com/RPCS3/rpcs3-binaries-win/releases/download/build-ffeb16fe1ec7a6a62ac317270dab20197b060ef9/rpcs3-v0.0.37-18146-ffeb16fe_win64_msvc.7z".to_string(),
            executable_name: "rpcs3.exe".to_string(),
            supported_extensions: vec!["pbp".to_string(), "iso".to_string(), "pkg".to_string()],
            icon: "💿".to_string(),
            website: "https://rpcs3.net".to_string(),
            archive_type: "7z".to_string(),
            category: "Sony".to_string(),
            core_name: None,
            // Sony's official firmware 4.93 (ps3-updatelist.txt). Its update
            // server only answers plain http (its certificate is for another
            // name): the SHA-256 below is what makes the download safe.
            setup_files: vec![
                SetupFile {
                    url: PS3_FIRMWARE_URL.to_string(),
                    dest: "PS3UPDAT.PUP".to_string(),
                    extract: false,
                    expected_sha256: Some(PS3_FIRMWARE_SHA256.to_string()),
                },
            ],
        },
        EmulatorInfo {
            id: "ppsspp".to_string(),
            name: "PPSSPP".to_string(),
            console: "PlayStation Portable".to_string(),
            description: "The best PSP emulator, capable of running games at full HD and beyond.".to_string(),
            download_url: "https://github.com/hrydgard/ppsspp/releases/download/v1.20.3/PPSSPP-v1.20.3-Windows-x64.zip".to_string(),
            executable_name: "PPSSPPWindows64.exe".to_string(),
            supported_extensions: vec!["iso".to_string(), "cso".to_string(), "pbp".to_string()],
            icon: "⬛".to_string(),
            website: "https://www.ppsspp.org".to_string(),
            archive_type: "zip".to_string(),
            category: "Sony".to_string(),
            core_name: None,
            setup_files: vec![],
        },

        // ═══════════════════════════════════════════════════════════
        //  SEGA
        // ═══════════════════════════════════════════════════════════
        EmulatorInfo {
            id: "flycast".to_string(),
            name: "Flycast".to_string(),
            console: "Dreamcast".to_string(),
            description: "Multi-platform Dreamcast, Naomi, and Atomiswave emulator.".to_string(),
            download_url: "https://github.com/flyinghead/flycast/releases/download/v2.6/flycast-win64-2.6.zip".to_string(),
            executable_name: "flycast.exe".to_string(),
            supported_extensions: vec!["gdi".to_string(), "cdi".to_string(), "chd".to_string(), "cue".to_string()],
            icon: "🌀".to_string(),
            website: "https://github.com/flyinghead/flycast".to_string(),
            archive_type: "zip".to_string(),
            category: "Sega".to_string(),
            core_name: None,
            setup_files: vec![],
        },
        EmulatorInfo {
            id: "retroarch-md".to_string(),
            name: "RetroArch (Mega Drive)".to_string(),
            console: "Mega Drive".to_string(),
            description: "Sega Mega Drive / Genesis via RetroArch's Genesis Plus GX core.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["gen".to_string(), "md".to_string(), "smd".to_string(), "bin".to_string()],
            icon: "🎮".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Sega".to_string(),
            core_name: Some("genesis_plus_gx_libretro.dll".to_string()),
            setup_files: vec![SetupFile {
                url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/genesis_plus_gx_libretro.dll.zip".to_string(),
                dest: "cores".to_string(),
                extract: true,
                    expected_sha256: None,
            }],
        },
        EmulatorInfo {
            id: "retroarch-sms".to_string(),
            name: "RetroArch (Master System)".to_string(),
            console: "Master System".to_string(),
            description: "Sega Master System via RetroArch's Genesis Plus GX core.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["sms".to_string(), "sg".to_string()],
            icon: "🎮".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Sega".to_string(),
            core_name: Some("genesis_plus_gx_libretro.dll".to_string()),
            setup_files: vec![SetupFile {
                url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/genesis_plus_gx_libretro.dll.zip".to_string(),
                dest: "cores".to_string(),
                extract: true,
                    expected_sha256: None,
            }],
        },
        EmulatorInfo {
            id: "retroarch-gg".to_string(),
            name: "RetroArch (Game Gear)".to_string(),
            console: "Game Gear".to_string(),
            description: "Sega Game Gear via RetroArch's Genesis Plus GX core.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["gg".to_string()],
            icon: "🎮".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Sega".to_string(),
            core_name: Some("genesis_plus_gx_libretro.dll".to_string()),
            setup_files: vec![SetupFile {
                url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/genesis_plus_gx_libretro.dll.zip".to_string(),
                dest: "cores".to_string(),
                extract: true,
                    expected_sha256: None,
            }],
        },
        EmulatorInfo {
            id: "retroarch-segacd".to_string(),
            name: "RetroArch (Sega CD)".to_string(),
            console: "Sega CD".to_string(),
            description: "Sega CD / Mega CD via RetroArch's Genesis Plus GX core.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["cue".to_string(), "chd".to_string(), "iso".to_string()],
            icon: "💿".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Sega".to_string(),
            core_name: Some("genesis_plus_gx_libretro.dll".to_string()),
            setup_files: vec![
                SetupFile {
                    url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/genesis_plus_gx_libretro.dll.zip".to_string(),
                    dest: "cores".to_string(),
                    extract: true,
                    expected_sha256: None,
                },
                SetupFile {
                    url: "https://raw.githubusercontent.com/fj123u/EmuWorld/main/bios/segacd/bios_CD_E.bin".to_string(),
                    dest: "system/bios_CD_E.bin".to_string(),
                    extract: false,
                    expected_sha256: None,
                },
                SetupFile {
                    url: "https://raw.githubusercontent.com/fj123u/EmuWorld/main/bios/segacd/bios_CD_U.bin".to_string(),
                    dest: "system/bios_CD_U.bin".to_string(),
                    extract: false,
                    expected_sha256: None,
                },
                SetupFile {
                    url: "https://raw.githubusercontent.com/fj123u/EmuWorld/main/bios/segacd/bios_CD_J.bin".to_string(),
                    dest: "system/bios_CD_J.bin".to_string(),
                    extract: false,
                    expected_sha256: None,
                },
            ],
        },
        EmulatorInfo {
            id: "retroarch-32x".to_string(),
            name: "RetroArch (32X)".to_string(),
            console: "Sega 32X".to_string(),
            description: "Sega 32X via RetroArch's PicoDrive core.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["32x".to_string(), "bin".to_string()],
            icon: "🎯".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Sega".to_string(),
            core_name: Some("picodrive_libretro.dll".to_string()),
            setup_files: vec![SetupFile {
                url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/picodrive_libretro.dll.zip".to_string(),
                dest: "cores".to_string(),
                extract: true,
                    expected_sha256: None,
            }],
        },
        EmulatorInfo {
            id: "retroarch-saturn".to_string(),
            name: "RetroArch (Saturn)".to_string(),
            console: "Saturn".to_string(),
            description: "Sega Saturn via RetroArch's Kronos core.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["cue".to_string(), "iso".to_string(), "chd".to_string()],
            icon: "🪐".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Sega".to_string(),
            core_name: Some("kronos_libretro.dll".to_string()),
            setup_files: vec![
                SetupFile {
                    url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/kronos_libretro.dll.zip".to_string(),
                    dest: "cores".to_string(),
                    extract: true,
                    expected_sha256: None,
                },
                SetupFile {
                    url: "https://raw.githubusercontent.com/fj123u/EmuWorld/main/bios/saturn/sega_101.bin".to_string(),
                    dest: "system/sega_101.bin".to_string(),
                    extract: false,
                    expected_sha256: None,
                },
                SetupFile {
                    url: "https://raw.githubusercontent.com/fj123u/EmuWorld/main/bios/saturn/mpr-17933.bin".to_string(),
                    dest: "system/mpr-17933.bin".to_string(),
                    extract: false,
                    expected_sha256: None,
                },
            ],
        },

        // ═══════════════════════════════════════════════════════════
        //  MICROSOFT
        // ═══════════════════════════════════════════════════════════
        EmulatorInfo {
            id: "xemu".to_string(),
            name: "xemu".to_string(),
            console: "Xbox".to_string(),
            description: "Émulateur Xbox original open-source. Nécessite les jeux en format .iso (xiso).".to_string(),
            download_url: "https://github.com/xemu-project/xemu/releases/download/v0.8.135/xemu-win-x86_64-release.zip".to_string(),
            executable_name: "xemu.exe".to_string(),
            supported_extensions: vec!["iso".to_string(), "xbe".to_string()],
            icon: "❎".to_string(),
            website: "https://xemu.app".to_string(),
            archive_type: "zip".to_string(),
            category: "Microsoft".to_string(),
            core_name: None,
            setup_files: vec![
                SetupFile {
                    url: "https://raw.githubusercontent.com/fj123u/EmuWorld/main/bios/xbox/mcpx_1.0.bin".to_string(),
                    dest: "mcpx_1.0.bin".to_string(),
                    extract: false,
                    expected_sha256: None,
                },
                SetupFile {
                    url: "https://raw.githubusercontent.com/fj123u/EmuWorld/main/bios/xbox/Complex_4627v1.03.bin".to_string(),
                    dest: "Complex_4627v1.03.bin".to_string(),
                    extract: false,
                    expected_sha256: None,
                },
                SetupFile {
                    url: "https://raw.githubusercontent.com/fj123u/EmuWorld/main/bios/xbox/xbox_hdd.qcow2".to_string(),
                    dest: "xbox_hdd.qcow2".to_string(),
                    extract: false,
                    expected_sha256: None,
                },
            ],
        },

        // Games are folders (eboot.bin + sce_sys), found by ps_games.rs: no file extension.
        EmulatorInfo {
            id: "shadps4".to_string(),
            name: "shadPS4".to_string(),
            console: "PlayStation 4".to_string(),
            description: "Émulateur PlayStation 4, encore jeune : compatibilité variable. Jeux en dossiers (CUSA…/eboot.bin) dans un dossier « PS4 » ; certains demandent les modules système de ta console (dossier sys_modules).".to_string(),
            download_url: "https://github.com/shadps4-emu/shadPS4/releases/download/v.0.21.0/shadps4-win64-sdl-0.21.0.zip".to_string(),
            executable_name: "shadPS4.exe".to_string(),
            supported_extensions: vec![],
            icon: "🎮".to_string(),
            website: "https://shadps4.net".to_string(),
            archive_type: "zip".to_string(),
            category: "Sony".to_string(),
            core_name: None,
            setup_files: vec![],
        },
        EmulatorInfo {
            id: "kytyps5".to_string(),
            name: "KytyPS5".to_string(),
            console: "PlayStation 5".to_string(),
            description: "Émulateur PlayStation 5 expérimental : peu de jeux démarrent, et le comportement change d'un build à l'autre. Jeux en dossiers (PPSA…/eboot.bin) dans un dossier « PS5 ».".to_string(),
            download_url: "https://github.com/KytyPS5/KytyPS5/releases/download/KytyPS5-2026-11-11-bc934ef/KytyPS5-2026-11-11-bc934ef-Windows-x64.zip".to_string(),
            executable_name: "kyty_emulator.exe".to_string(),
            supported_extensions: vec![],
            icon: "🎮".to_string(),
            website: "https://github.com/KytyPS5/KytyPS5".to_string(),
            archive_type: "zip".to_string(),
            category: "Sony".to_string(),
            core_name: None,
            setup_files: vec![],
        },

        EmulatorInfo {
            id: "xenia".to_string(),
            name: "Xenia Canary".to_string(),
            console: "Xbox 360".to_string(),
            description: "Émulateur Xbox 360 expérimental. Bonne compatibilité sur les titres populaires.".to_string(),
            download_url: "https://github.com/xenia-canary/xenia-canary/releases/download/29311dd/xenia_canary_windows.zip".to_string(),
            executable_name: "xenia_canary.exe".to_string(),
            supported_extensions: vec!["iso".to_string(), "xex".to_string(), "zar".to_string()],
            icon: "🟢".to_string(),
            website: "https://xenia.jp".to_string(),
            archive_type: "zip".to_string(),
            category: "Microsoft".to_string(),
            core_name: None,
            setup_files: vec![],
        },

        // ═══════════════════════════════════════════════════════════
        //  ARCADE & RETRO
        // ═══════════════════════════════════════════════════════════
        EmulatorInfo {
            id: "retroarch-arcade".to_string(),
            name: "RetroArch (Arcade MAME)".to_string(),
            console: "Arcade".to_string(),
            description: "Thousands of arcade classics via RetroArch's MAME core.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["zip".to_string(), "7z".to_string()],
            icon: "🕹️".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Arcade & Retro".to_string(),
            core_name: Some("mame_libretro.dll".to_string()),
            setup_files: vec![SetupFile {
                url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/mame_libretro.dll.zip".to_string(),
                dest: "cores".to_string(),
                extract: true,
                    expected_sha256: None,
            }],
        },
        EmulatorInfo {
            id: "retroarch-neogeo".to_string(),
            name: "RetroArch (Neo-Geo)".to_string(),
            console: "Neo-Geo".to_string(),
            description: "SNK Neo-Geo arcade and home console systems via RetroArch.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["zip".to_string(), "7z".to_string()],
            icon: "🅰️".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Arcade & Retro".to_string(),
            core_name: Some("fbneo_libretro.dll".to_string()),
            setup_files: vec![SetupFile {
                url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/fbneo_libretro.dll.zip".to_string(),
                dest: "cores".to_string(),
                extract: true,
                    expected_sha256: None,
            }],
        },
        EmulatorInfo {
            id: "retroarch-pce".to_string(),
            name: "RetroArch (PC Engine)".to_string(),
            console: "PC Engine".to_string(),
            description: "PC Engine / TurboGrafx-16 classics via RetroArch.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["pce".to_string(), "cue".to_string()],
            icon: "🔶".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Arcade & Retro".to_string(),
            core_name: Some("mednafen_pce_fast_libretro.dll".to_string()),
            setup_files: vec![SetupFile {
                url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/mednafen_pce_fast_libretro.dll.zip".to_string(),
                dest: "cores".to_string(),
                extract: true,
                    expected_sha256: None,
            }],
        },
        EmulatorInfo {
            id: "retroarch-atari2600".to_string(),
            name: "RetroArch (Atari 2600)".to_string(),
            console: "Atari 2600".to_string(),
            description: "Atari 2600 via RetroArch's Stella core.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["a26".to_string(), "bin".to_string()],
            icon: "🟤".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Arcade & Retro".to_string(),
            core_name: Some("stella_libretro.dll".to_string()),
            setup_files: vec![SetupFile {
                url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/stella_libretro.dll.zip".to_string(),
                dest: "cores".to_string(),
                extract: true,
                    expected_sha256: None,
            }],
        },
        EmulatorInfo {
            id: "retroarch-atari5200".to_string(),
            name: "RetroArch (Atari 5200)".to_string(),
            console: "Atari 5200".to_string(),
            description: "Atari 5200 via RetroArch's Atari800 core.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["a52".to_string(), "bin".to_string(), "rom".to_string()],
            icon: "🕹️".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Arcade & Retro".to_string(),
            core_name: Some("atari800_libretro.dll".to_string()),
            setup_files: vec![SetupFile {
                url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/atari800_libretro.dll.zip".to_string(),
                dest: "cores".to_string(),
                extract: true,
                    expected_sha256: None,
            }],
        },
        EmulatorInfo {
            id: "retroarch-atari7800".to_string(),
            name: "RetroArch (Atari 7800)".to_string(),
            console: "Atari 7800".to_string(),
            description: "Atari 7800 ProSystem via RetroArch.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["a78".to_string(), "bin".to_string()],
            icon: "🕹️".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Arcade & Retro".to_string(),
            core_name: Some("prosystem_libretro.dll".to_string()),
            setup_files: vec![SetupFile {
                url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/prosystem_libretro.dll.zip".to_string(),
                dest: "cores".to_string(),
                extract: true,
                    expected_sha256: None,
            }],
        },
        EmulatorInfo {
            id: "retroarch-jaguar".to_string(),
            name: "RetroArch (Jaguar)".to_string(),
            console: "Jaguar".to_string(),
            description: "Atari Jaguar via RetroArch's Virtual Jaguar core.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["j64".to_string(), "jag".to_string(), "rom".to_string(), "bin".to_string()],
            icon: "🐆".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Arcade & Retro".to_string(),
            core_name: Some("virtualjaguar_libretro.dll".to_string()),
            setup_files: vec![SetupFile {
                url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/virtualjaguar_libretro.dll.zip".to_string(),
                dest: "cores".to_string(),
                extract: true,
                    expected_sha256: None,
            }],
        },
        EmulatorInfo {
            id: "retroarch-lynx".to_string(),
            name: "RetroArch (Lynx)".to_string(),
            console: "Lynx".to_string(),
            description: "Atari Lynx via RetroArch's Handy core.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["lnx".to_string(), "lyx".to_string(), "o".to_string()],
            icon: "🎮".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Arcade & Retro".to_string(),
            core_name: Some("handy_libretro.dll".to_string()),
            setup_files: vec![SetupFile {
                url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/handy_libretro.dll.zip".to_string(),
                dest: "cores".to_string(),
                extract: true,
                    expected_sha256: None,
            }],
        },
        EmulatorInfo {
            id: "retroarch-tg16".to_string(),
            name: "RetroArch (TurboGrafx-16)".to_string(),
            console: "TurboGrafx-16".to_string(),
            description: "TurboGrafx-16 / PC Engine via RetroArch's Mednafen PCE Fast core.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["pce".to_string(), "sgx".to_string(), "cue".to_string(), "chd".to_string()],
            icon: "📺".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Arcade & Retro".to_string(),
            core_name: Some("mednafen_pce_fast_libretro.dll".to_string()),
            setup_files: vec![SetupFile {
                url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/mednafen_pce_fast_libretro.dll.zip".to_string(),
                dest: "cores".to_string(),
                extract: true,
                    expected_sha256: None,
            }],
        },
        EmulatorInfo {
            id: "retroarch-tgcd".to_string(),
            name: "RetroArch (TurboGrafx-CD)".to_string(),
            console: "TurboGrafx-CD".to_string(),
            description: "TurboGrafx-CD / PC Engine CD via RetroArch's Mednafen PCE Fast core.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["cue".to_string(), "chd".to_string(), "iso".to_string()],
            icon: "💿".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Arcade & Retro".to_string(),
            core_name: Some("mednafen_pce_fast_libretro.dll".to_string()),
            setup_files: vec![
                SetupFile {
                    url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/mednafen_pce_fast_libretro.dll.zip".to_string(),
                    dest: "cores".to_string(),
                    extract: true,
                    expected_sha256: None,
                },
                SetupFile {
                    url: "https://raw.githubusercontent.com/fj123u/EmuWorld/main/bios/tgcd/syscard3.pce".to_string(),
                    dest: "system/syscard3.pce".to_string(),
                    extract: false,
                    expected_sha256: None,
                },
            ],
        },
        EmulatorInfo {
            id: "retroarch-cdi".to_string(),
            name: "RetroArch (CD-i)".to_string(),
            console: "CD-i".to_string(),
            description: "Philips CD-i via SAME CDi (expérimental).".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["chd".to_string(), "iso".to_string(), "cue".to_string()],
            icon: "📀".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Arcade & Retro".to_string(),
            core_name: Some("same_cdi_libretro.dll".to_string()),
            setup_files: vec![
                SetupFile {
                    url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/same_cdi_libretro.dll.zip".to_string(),
                    dest: "cores".to_string(),
                    extract: true,
                    expected_sha256: None,
                },
                SetupFile {
                    url: "https://raw.githubusercontent.com/fj123u/EmuWorld/main/bios/cdi/cdimono1.zip".to_string(),
                    dest: "system/cdimono1.zip".to_string(),
                    extract: false,
                    expected_sha256: None,
                },
            ],
        },
        EmulatorInfo {
            id: "retroarch-wswan".to_string(),
            name: "RetroArch (WonderSwan)".to_string(),
            console: "WonderSwan".to_string(),
            description: "Bandai WonderSwan / WonderSwan Color via RetroArch.".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["ws".to_string(), "wsc".to_string()],
            icon: "🔲".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Arcade & Retro".to_string(),
            core_name: Some("mednafen_wswan_libretro.dll".to_string()),
            setup_files: vec![SetupFile {
                url: "https://buildbot.libretro.com/nightly/windows/x86_64/latest/mednafen_wswan_libretro.dll.zip".to_string(),
                dest: "cores".to_string(),
                extract: true,
                    expected_sha256: None,
            }],
        },

        // ═══════════════════════════════════════════════════════════
        //  MULTI-SYSTEM
        // ═══════════════════════════════════════════════════════════
        EmulatorInfo {
            id: "retroarch".to_string(),
            name: "RetroArch".to_string(),
            console: "Multi-System".to_string(),
            description: "The ultimate all-in-one frontend for emulators (cores).".to_string(),
            download_url: "https://buildbot.libretro.com/stable/1.20.0/windows/x86_64/RetroArch.7z".to_string(),
            executable_name: "retroarch.exe".to_string(),
            supported_extensions: vec!["nes".to_string(), "sfc".to_string(), "gba".to_string(), "md".to_string()],
            icon: "🔄".to_string(),
            website: "https://www.retroarch.com".to_string(),
            archive_type: "7z".to_string(),
            category: "Multi-System".to_string(),
            core_name: None,
            setup_files: vec![],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Archive kinds the installer handles. "appimage" is a whole program in
    /// one file: kept as it is (named `executable_name`) and made executable.
    const ARCHIVE_TYPES: [&str; 4] = ["zip", "7z", "tar.gz", "appimage"];

    #[test]
    fn the_ps3_firmware_is_sonys_checked_by_its_hash() {
        for os in ["windows", "linux"] {
            let rpcs3 = catalog_for(os).into_iter().find(|e| e.id == "rpcs3").unwrap();
            let fw = &rpcs3.setup_files[0];
            // https fails: the server's certificate is for another name
            assert!(fw.url.starts_with("http://dus01.ps3.update.playstation.net/update/ps3/image/"), "{}", fw.url);
            let hash = fw.expected_sha256.as_deref().expect("plain http needs a hash check");
            assert_eq!(hash.len(), 64);
            assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn every_linux_build_is_a_real_linux_download() {
        let linux = catalog_for("linux");
        let windows = catalog_for("windows");
        assert!(linux.len() >= windows.len() - 2, "only Project64 and Xenia have no Linux build");
        for id in ["project64", "xenia"] {
            assert!(linux.iter().all(|e| e.id != id), "{} has no Linux build to offer", id);
        }
        for e in &linux {
            let url = e.download_url.to_lowercase();
            assert!(url.starts_with("https://"), "{}: {}", e.id, e.download_url);
            assert!(!url.contains("win"), "{}: a Windows file on Linux: {}", e.id, e.download_url);
            assert!(ARCHIVE_TYPES.contains(&e.archive_type.as_str()), "{}: unknown archive type {}", e.id, e.archive_type);
            assert!(!e.executable_name.to_lowercase().ends_with(".exe"), "{}: {}", e.id, e.executable_name);
            if e.archive_type == "appimage" {
                assert!(e.executable_name.ends_with(".AppImage"), "{}: an AppImage is saved as one", e.id);
            }
            if let Some(core) = &e.core_name {
                assert!(core.ends_with("_libretro.so"), "{}: Linux loads .so cores, not {}", e.id, core);
            }
            for sf in &e.setup_files {
                assert!(!sf.url.contains("/windows/") && !sf.url.contains(".dll"), "{}: Windows core {}", e.id, sf.url);
            }
        }
        // RetroArch cores come from the Linux buildbot.
        let nes = linux.iter().find(|e| e.id == "retroarch-nes").unwrap();
        assert_eq!(nes.core_name.as_deref(), Some("mesen_libretro.so"));
        assert_eq!(nes.setup_files[0].url, "https://buildbot.libretro.com/nightly/linux/x86_64/latest/mesen_libretro.so.zip");
        assert_eq!(nes.executable_name, "RetroArch-Linux-x86_64.AppImage");
        // The BIOS files stay the same.
        let segacd = |cat: &[EmulatorInfo]| cat.iter().find(|e| e.id == "retroarch-segacd").unwrap().setup_files.iter().skip(1).map(|s| s.url.clone()).collect::<Vec<_>>();
        assert_eq!(segacd(&linux), segacd(&windows));
    }

    #[test]
    fn retroarch_keeps_its_files_in_its_portable_folder() {
        use std::path::Path;
        let win = Path::new("C:\\E").join("retroarch").join("RetroArch-Win64").join("retroarch.exe");
        assert_eq!(retroarch_data_dir_for(&win, "windows"), Path::new("C:\\E").join("retroarch").join("RetroArch-Win64"));
        let linux = Path::new("/e/retroarch/RetroArch-Linux-x86_64/RetroArch-Linux-x86_64.AppImage");
        assert_eq!(
            retroarch_data_dir_for(linux, "linux"),
            Path::new("/e/retroarch/RetroArch-Linux-x86_64/RetroArch-Linux-x86_64.AppImage.home/.config/retroarch")
        );
    }

    #[test]
    fn the_windows_catalog_is_unchanged() {
        for e in catalog_for("windows") {
            assert!(e.archive_type == "zip" || e.archive_type == "7z", "{}", e.id);
            assert!(e.executable_name.to_lowercase().ends_with(".exe"), "{}", e.id);
            if let Some(core) = &e.core_name {
                assert!(core.ends_with(".dll"), "{}", e.id);
            }
        }
        assert_eq!(core_file_for("mesen_libretro.dll", "windows"), "mesen_libretro.dll");
        assert_eq!(core_file_for("mesen_libretro.dll", "linux"), "mesen_libretro.so");
        assert_eq!(core_url_for("mgba_libretro.dll", "windows"), "https://buildbot.libretro.com/nightly/windows/x86_64/latest/mgba_libretro.dll.zip");
        assert_eq!(dolphin_download_url("2609b", "windows"), "https://dl.dolphin-emu.org/releases/2609b/dolphin-2609b-x64.7z");
        assert_eq!(dolphin_download_url("2609b", "linux"), "https://dl.dolphin-emu.org/releases/2609b/dolphin-2609b-x64.AppImage");
    }
}
