//! Mod store (Switch / Ryubing) : catalogue Lichii, extraction, installation.
//!
//! Ce fichier relie les modules aux commandes Tauri `mods_*` de la fenêtre
//! « Mods ». Le réseau reste dans les commandes ; tout ce qui touche au disque
//! (`finish_from_extracted`, `finish_github`, `github_stage`…) est synchrone et
//! testé sans réseau.
//!
//! Préparation : chaque installation a un identifiant `install-<mod>-<n>` ;
//! `staging_dir()/<id>/` reçoit le téléchargement et l'extraction,
//! `staging_dir()/<id>-ready/` le mod prêt (payload + manifeste) que
//! `Ryubing::install_from_staging` déplace dans les mods. Les dossiers
//! `uninstall-*` du même dossier appartiennent à la désinstallation.
pub mod catalog;
pub mod archive;
pub mod layout;
pub mod github;
pub mod download;
pub mod manifest;
pub mod ryubing;
pub mod title_id;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use serde::Serialize;
use tauri::Emitter;

use crate::{log_action, push_log};
use catalog::{CatalogGame, GbFile, GithubBuild, ModDetail, ModSummary};
use download::Origin;
use github::PatchKind;
use manifest::{CheatEntry, Manifest};
use ryubing::{InstalledMod, Ryubing};

/// Patch GitHub seul, ou membre lu dans un ZIP : 2 Mio au plus.
const MAX_PATCH: u64 = 2 * 1024 * 1024;
const SEARCH_LIMIT: usize = 30;
const STAGING_PREFIX: &str = "install-";
const READY_SUFFIX: &str = "-ready";

#[derive(Serialize)]
pub struct ModsOverview {
    pub title_id: Option<String>,
    pub ryubing_installed: bool,
}

#[derive(Serialize)]
pub struct ModsList {
    pub catalog: Vec<ModSummary>,
    pub installed: Vec<InstalledMod>,
    /// Dossiers (`InstalledMod::folder`) pour lesquels une mise à jour existe.
    pub updates: Vec<String>,
}

/// Résultat d'une installation. `LinkOnly::reason` est un code stable que
/// l'interface traduit : `demo`, `unknown_source`, `no_download` (GitHub sans
/// patch installable), `no_file` (GameBanana sans fichier), `unsupported_url`,
/// `unknown_size`, `too_large`, `unknown_format`, `no_root` (format non reconnu).
#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum InstallStep {
    Installed { installed: InstalledMod },
    ChooseVariant { staging_id: String, variants: Vec<String>, preselected: Option<String> },
    LinkOnly { reason: String, source_url: Option<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Github,
    GameBanana,
}

/// Événement `mods-progress`. Pour `extract` et `install`, `total` = 0 : durée inconnue.
#[derive(Serialize, Clone)]
struct Progress {
    mod_id: String,
    stage: &'static str,
    done: u64,
    total: u64,
}

/// Installation GameBanana qui attend le choix d'une variante.
struct Pending {
    ry_base: PathBuf,
    tid: String,
    base: Manifest,
    extracted: PathBuf,
}

static PENDING: LazyLock<Mutex<HashMap<String, Pending>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Préparations en cours d'écriture : jamais balayées par `sweep_stale`.
static IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
/// Un seul appel au catalogue à la fois (limites de débit de l'API).
static CATALOG: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(|| tokio::sync::Mutex::new(()));

fn pending_map() -> std::sync::MutexGuard<'static, HashMap<String, Pending>> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

fn in_flight() -> std::sync::MutexGuard<'static, HashSet<String>> {
    IN_FLIGHT.lock().unwrap_or_else(|e| e.into_inner())
}

struct InFlight(String);
impl InFlight {
    fn new(sid: &str) -> Self {
        in_flight().insert(sid.to_string());
        InFlight(sid.to_string())
    }
}
impl Drop for InFlight {
    fn drop(&mut self) {
        in_flight().remove(&self.0);
    }
}

// ---------------------------------------------------------------------------
// Préparation
// ---------------------------------------------------------------------------

fn new_staging_id(mod_id: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let clean: String = mod_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(40).collect();
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{STAGING_PREFIX}{clean}-{nanos}-{}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

fn valid_staging_id(sid: &str) -> bool {
    sid.starts_with(STAGING_PREFIX)
        && sid.len() <= 120
        && !sid.ends_with(READY_SUFFIX)
        && sid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn work_dir(ry: &Ryubing, sid: &str) -> PathBuf {
    ry.staging_dir().join(sid)
}

fn ready_dir(ry: &Ryubing, sid: &str) -> PathBuf {
    ry.staging_dir().join(format!("{sid}{READY_SUFFIX}"))
}

/// Supprime les deux dossiers de préparation d'une installation.
fn cleanup(ry: &Ryubing, sid: &str) {
    if !valid_staging_id(sid) {
        return;
    }
    for dir in [work_dir(ry, sid), ready_dir(ry, sid)] {
        if dir.exists() {
            if let Err(e) = fs::remove_dir_all(&dir) {
                push_log("WARN", &format!("Mods : préparation {} non supprimée : {e}", dir.display()));
            }
        }
    }
}

/// Dossier `<id>` (parent de `extracted`) : doit être une préparation d'installation.
fn staging_id_of(ry: &Ryubing, extracted: &Path) -> Result<String, String> {
    let refused = || "Dossier d'extraction hors de la préparation d'EmuWorld : refusé".to_string();
    let work = extracted.parent().ok_or_else(refused)?;
    if work.parent() != Some(ry.staging_dir().as_path()) {
        return Err(refused());
    }
    let sid = work.file_name().and_then(|n| n.to_str()).ok_or_else(refused)?;
    if !valid_staging_id(sid) {
        return Err(refused());
    }
    Ok(sid.to_string())
}

/// Restes d'installations interrompues (arrêt de l'app) : ni en attente d'un
/// choix, ni en cours. Les `uninstall-*` et tout autre dossier sont laissés.
fn sweep_stale(ry: &Ryubing) {
    let Ok(rd) = fs::read_dir(ry.staging_dir()) else { return };
    let pending = pending_map();
    let flying = in_flight();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let sid = name.strip_suffix(READY_SUFFIX).unwrap_or(&name);
        if !valid_staging_id(sid) || pending.contains_key(sid) || flying.contains(sid) {
            continue;
        }
        match fs::remove_dir_all(entry.path()) {
            Ok(()) => push_log("INFO", &format!("Mods : ancienne préparation {name} supprimée")),
            Err(e) => push_log("WARN", &format!("Mods : ancienne préparation {name} non supprimée : {e}")),
        }
    }
}

fn reset_dir(dir: &Path) -> Result<(), String> {
    if dir.exists() {
        fs::remove_dir_all(dir).map_err(|e| format!("Préparation non vidée : {e}"))?;
    }
    fs::create_dir_all(dir).map_err(|e| format!("Préparation non créée : {e}"))
}

// ---------------------------------------------------------------------------
// Choix de la route et fin d'installation (sans réseau)
// ---------------------------------------------------------------------------

fn link_only(reason: &str, source_url: Option<String>) -> InstallStep {
    InstallStep::LinkOnly { reason: reason.to_string(), source_url }
}

/// GitHub, GameBanana, ou lien seulement (démo, source inconnue, rien d'installable).
pub fn install_route(d: &ModDetail) -> Result<Route, InstallStep> {
    let link = |reason: &str| -> Result<Route, InstallStep> { Err(link_only(reason, d.summary.source_url.clone())) };
    if d.summary.demo {
        return link("demo");
    }
    match d.summary.source.as_str() {
        "github" => {
            let installable = d.github.as_ref().is_some_and(|g| {
                g.builds.iter().any(|b| b.download.as_ref().is_some_and(|dl| github::patch_kind(&dl.kind).is_some()))
            });
            if installable { Ok(Route::Github) } else { link("no_download") }
        }
        "gamebanana" => {
            if d.external.as_ref().is_some_and(|e| !e.files.is_empty()) {
                Ok(Route::GameBanana)
            } else {
                link("no_file")
            }
        }
        _ => link("unknown_source"),
    }
}

fn base_manifest(d: &ModDetail, tid: &str, version: String) -> Manifest {
    Manifest {
        source: d.summary.source.clone(),
        mod_id: d.summary.id.clone(),
        title_id: tid.to_string(),
        name: d.summary.name.clone(),
        author: d.summary.author.clone(),
        source_url: d.summary.source_url.clone(),
        version,
        file_id: None,
        file_name: None,
        file_uploaded_at: None,
        variant: None,
        cheats: vec![],
        installed_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        files: vec![],
    }
}

/// Écrit le manifeste dans `ready`, installe, puis (GitHub, première
/// installation seulement) coche les cheats.
fn install_ready(ry: &Ryubing, tid: &str, ready: &Path, m: Manifest, check_cheats: bool) -> Result<InstallStep, String> {
    manifest::write(ready, &m).map_err(|e| format!("Manifeste non écrit : {e}"))?;
    let folder = ryubing::folder_name(&m.name, &m.mod_id);
    let fresh = manifest::read(&ry.contents_dir(tid).join(&folder)).is_none();
    ry.install_from_staging(tid, ready, &folder)?;
    if check_cheats && fresh && !m.cheats.is_empty() {
        let lines: Vec<String> = m.cheats.iter().map(|c| c.enabled_line.clone()).collect();
        if let Err(e) = ry.set_cheat_lines(tid, &lines, &[]) {
            push_log("WARN", &format!("Mods : {} installé, cheats non cochés : {e}", m.name));
        }
    }
    let installed = ry
        .installed(tid)
        .into_iter()
        .find(|i| i.folder == folder)
        .ok_or_else(|| format!("{folder} introuvable après l'installation"))?;
    Ok(InstallStep::Installed { installed })
}

/// Cheats de `cheats/<build id>.txt` d'une archive : toutes les sections, aucune cochée.
fn archive_cheats(ready: &Path, files: &[String]) -> Vec<CheatEntry> {
    let mut out = Vec::new();
    for rel in files {
        let Some(name) = rel.strip_prefix("cheats/") else { continue };
        if name.contains('/') || name.len() != 20 || !name.to_ascii_lowercase().ends_with(".txt") {
            continue;
        }
        let stem = &name[..16];
        if github::check_build_id(stem).is_err() {
            continue;
        }
        let text = match fs::read_to_string(ready.join(rel)) {
            Ok(t) => t,
            Err(e) => {
                push_log("WARN", &format!("Mods : cheats {name} illisibles : {e}"));
                continue;
            }
        };
        match github::section_names(&text) {
            Ok(names) => out.extend(names.into_iter().map(|n| CheatEntry { enabled_line: github::enabled_line(stem, &n), name: n })),
            Err(e) => push_log("WARN", &format!("Mods : cheats {name} ignorés : {e}")),
        }
    }
    out
}

fn finish_inner(
    ry: &Ryubing,
    tid: &str,
    mut base: Manifest,
    extracted: &Path,
    sid: &str,
    variant: Option<&str>,
    previous_variant: Option<&str>,
) -> Result<InstallStep, String> {
    let roots = layout::find_mod_roots(extracted, tid)?;
    let root = match variant {
        Some(v) => roots.iter().find(|r| r.name == v).ok_or_else(|| format!("Variante introuvable : {v}"))?,
        None => match roots.len() {
            0 => return Ok(link_only("no_root", base.source_url.clone())),
            1 => &roots[0],
            // Plusieurs racines : `ambiguous_layout` ne change rien ici.
            _ => {
                let variants: Vec<String> = roots.iter().map(|r| r.name.clone()).collect();
                let preselected = previous_variant.filter(|p| variants.iter().any(|v| v == p)).map(String::from);
                push_log("INFO", &format!("Mods : {} variantes pour {}, choix demandé", variants.len(), base.name));
                pending_map().insert(
                    sid.to_string(),
                    Pending { ry_base: ry.base.clone(), tid: tid.to_string(), base, extracted: extracted.to_path_buf() },
                );
                return Ok(InstallStep::ChooseVariant { staging_id: sid.to_string(), variants, preselected });
            }
        },
    };
    let ready = ready_dir(ry, sid);
    reset_dir(&ready)?;
    let files = layout::copy_payload(&root.path, &ready).map_err(|e| format!("Copie du mod impossible : {e}"))?;
    base.cheats = archive_cheats(&ready, &files);
    base.files = files;
    base.variant = Some(root.name.clone());
    base.title_id = tid.to_string();
    install_ready(ry, tid, &ready, base, false)
}

/// Fin d'une installation d'archive : 0 racine → lien seulement, 1 → installée,
/// plusieurs → choix (préparation gardée). Toute autre issue supprime la préparation.
pub fn finish_from_extracted(
    ry: &Ryubing,
    tid: &str,
    base: Manifest,
    extracted: &Path,
    variant: Option<&str>,
    previous_variant: Option<&str>,
) -> Result<InstallStep, String> {
    let sid = staging_id_of(ry, extracted)?;
    let result = finish_inner(ry, tid, base, extracted, &sid, variant, previous_variant);
    if !matches!(result, Ok(InstallStep::ChooseVariant { .. })) {
        cleanup(ry, &sid);
    }
    result
}

fn take_pending(sid: &str) -> Option<(Pending, InFlight)> {
    // En cours d'abord, puis retiré de l'attente : jamais balayé entre les deux.
    let guard = InFlight::new(sid);
    let p = pending_map().remove(sid)?;
    Some((p, guard))
}

fn choose_variant_blocking(sid: &str, variant: &str) -> Result<InstallStep, String> {
    let (p, _guard) = take_pending(sid).ok_or("Cette installation n'attend plus de choix")?;
    let ry = Ryubing { base: p.ry_base };
    finish_from_extracted(&ry, &p.tid, p.base, &p.extracted, Some(variant), None)
}

fn cancel_install_blocking(sid: &str) {
    if let Some((p, _guard)) = take_pending(sid) {
        cleanup(&Ryubing { base: p.ry_base }, sid);
    }
}

// ---------------------------------------------------------------------------
// GitHub
// ---------------------------------------------------------------------------

/// Contenu d'un patch téléchargé : le fichier, ou seulement `member` s'il s'agit d'un ZIP.
fn read_patch(file: &Path, member: Option<&str>) -> Result<Vec<u8>, String> {
    match member {
        None => {
            let len = fs::metadata(file).map_err(|e| e.to_string())?.len();
            if len > MAX_PATCH {
                return Err(format!("patch trop gros ({len} octets)"));
            }
            fs::read(file).map_err(|e| e.to_string())
        }
        Some(m) => {
            let mut zip = zip::ZipArchive::new(fs::File::open(file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            let mut entry = zip.by_name(m).map_err(|e| format!("{m} absent de l'archive ({e})"))?;
            if entry.size() > MAX_PATCH {
                return Err(format!("{m} trop gros ({} octets)", entry.size()));
            }
            let mut buf = Vec::new();
            (&mut entry).take(MAX_PATCH + 1).read_to_end(&mut buf).map_err(|e| e.to_string())?;
            if buf.len() as u64 > MAX_PATCH {
                return Err(format!("{m} trop gros"));
            }
            Ok(buf)
        }
    }
}

/// Une build : `None` si elle n'a rien à installer, sinon (fichier écrit, cheat).
fn stage_build(
    ready: &Path,
    b: &GithubBuild,
    downloaded: &HashMap<String, PathBuf>,
) -> Result<Option<(String, Option<CheatEntry>)>, String> {
    let Some(dl) = &b.download else { return Ok(None) };
    github::check_build_id(&b.id)?;
    let kind = github::patch_kind(&dl.kind).ok_or_else(|| format!("type de patch inconnu : {}", dl.kind))?;
    let file = downloaded.get(&dl.path).ok_or("fichier non téléchargé")?;
    let bytes = read_patch(file, dl.member.as_deref())?;
    let rel = github::target_path(&b.id, &kind);
    let dest = ready.join(&rel);
    if dest.exists() {
        return Err(format!("{rel} déjà écrit par une autre build"));
    }
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).map_err(|_| "texte illisible (UTF-8)".to_string());
    let (content, cheat) = match kind {
        PatchKind::Ips => (bytes, None),
        PatchKind::Pchtxt => {
            let t = text(bytes)?;
            if !github::pchtxt_matches(&t, &b.id) {
                return Err("le pchtxt vise une autre build".into());
            }
            (t.into_bytes(), None)
        }
        PatchKind::Cheat => {
            let (name, section) = github::select_cheat_section(&text(bytes)?, dl.tag.as_deref())?;
            let line = github::enabled_line(&b.id, &name);
            (section.into_bytes(), Some(CheatEntry { name, enabled_line: line }))
        }
    };
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&dest, content).map_err(|e| e.to_string())?;
    Ok(Some((rel, cheat)))
}

/// Écrit dans `ready` le patch de chaque build à partir des fichiers déjà
/// téléchargés (clé : `download.path`). Une build en échec est ignorée ;
/// aucune réussie → erreur.
fn github_stage(
    ready: &Path,
    builds: &[GithubBuild],
    downloaded: &HashMap<String, PathBuf>,
) -> Result<(Vec<String>, Vec<CheatEntry>), String> {
    let mut files = Vec::new();
    let mut cheats = Vec::new();
    for b in builds {
        match stage_build(ready, b, downloaded) {
            Ok(Some((rel, cheat))) => {
                files.push(rel);
                cheats.extend(cheat);
            }
            Ok(None) => {}
            Err(e) => {
                let id: String = b.id.chars().take(16).collect();
                push_log("WARN", &format!("Mods : build {id:?} ignorée : {e}"));
            }
        }
    }
    if files.is_empty() {
        return Err("Aucun patch de ce mod n'a pu être préparé".into());
    }
    files.sort();
    push_log("INFO", &format!("Mods : {} patch(s) préparé(s), {} cheat(s)", files.len(), cheats.len()));
    Ok((files, cheats))
}

/// Fin d'une installation GitHub ; la préparation est toujours supprimée.
fn finish_github(
    ry: &Ryubing,
    tid: &str,
    mut base: Manifest,
    sid: &str,
    builds: &[GithubBuild],
    downloaded: &HashMap<String, PathBuf>,
) -> Result<InstallStep, String> {
    let ready = ready_dir(ry, sid);
    let result = reset_dir(&ready).and_then(|()| {
        let (files, cheats) = github_stage(&ready, builds, downloaded)?;
        base.files = files;
        base.cheats = cheats;
        base.title_id = tid.to_string();
        install_ready(ry, tid, &ready, base, true)
    });
    cleanup(ry, sid);
    result
}

// ---------------------------------------------------------------------------
// Mods installés
// ---------------------------------------------------------------------------

/// Un mod installé par EmuWorld (avec manifeste) : (dossier, manifeste).
fn emuworld_mod(ry: &Ryubing, tid: &str, folder: &str) -> Result<(PathBuf, Manifest), String> {
    let m = ry.installed(tid).into_iter().find(|m| m.folder == folder).ok_or("Mod introuvable")?;
    let man = m.manifest.ok_or("Ce mod n'a pas été installé par EmuWorld : rien n'est modifié")?;
    Ok((ry.contents_dir(tid).join(&m.folder), man))
}

fn set_enabled_in(ry: &Ryubing, tid: &str, folder: &str, enabled: bool) -> Result<(), String> {
    let (dir, m) = emuworld_mod(ry, tid, folder)?;
    ry.set_mod_enabled(tid, &dir, &m.name, enabled).map_err(|e| e.to_string())
}

/// Coche ou décoche toutes les lignes du cheat `cheat` (une par build).
fn set_cheat_in(ry: &Ryubing, tid: &str, folder: &str, cheat: &str, enabled: bool) -> Result<(), String> {
    let (_, m) = emuworld_mod(ry, tid, folder)?;
    let lines: Vec<String> = m.cheats.iter().filter(|c| c.name == cheat).map(|c| c.enabled_line.clone()).collect();
    if lines.is_empty() {
        return Err(format!("Cheat inconnu : {cheat}"));
    }
    let r = if enabled { ry.set_cheat_lines(tid, &lines, &[]) } else { ry.set_cheat_lines(tid, &[], &lines) };
    r.map_err(|e| e.to_string())
}

fn filter_games(games: Vec<CatalogGame>, query: &str) -> Vec<CatalogGame> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return vec![];
    }
    games.into_iter().filter(|g| g.name.to_lowercase().contains(&q)).take(SEARCH_LIMIT).collect()
}

// ---------------------------------------------------------------------------
// Commandes Tauri
// ---------------------------------------------------------------------------

fn locate_ryubing() -> Option<Ryubing> {
    let emu = crate::emulators::get_catalog().into_iter().find(|e| e.id == "ryubing")?;
    let config = crate::get_config();
    ryubing::locate(Path::new(&config.emulators_directory), &emu.executable_name)
}

fn require_ryubing() -> Result<Ryubing, String> {
    locate_ryubing().ok_or_else(|| "Ryubing n'est pas installé".to_string())
}

fn checked_tid(tid: &str) -> Result<String, String> {
    if catalog::is_valid_title_id(tid) {
        Ok(tid.to_ascii_uppercase())
    } else {
        Err("Title ID invalide".into())
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(f).await.map_err(|e| format!("tâche interrompue ({e})"))?
}

fn emit(app: &tauri::AppHandle, mod_id: &str, stage: &'static str, done: u64, total: u64) {
    let _ = app.emit("mods-progress", Progress { mod_id: mod_id.to_string(), stage, done, total });
}

fn describe_step(s: &InstallStep) -> String {
    match s {
        InstallStep::Installed { installed } => format!("installé ({})", installed.folder),
        InstallStep::ChooseVariant { variants, .. } => format!("{} variantes, choix demandé", variants.len()),
        InstallStep::LinkOnly { reason, .. } => format!("lien seulement ({reason})"),
    }
}

#[tauri::command]
pub async fn mods_overview(rom_path: String, rom_name: String) -> ModsOverview {
    push_log("INFO", &format!("Mods : ouverture pour {rom_name}"));
    let overview = blocking(move || {
        Ok(ModsOverview {
            title_id: title_id::for_rom(&rom_path, &rom_name, &title_id::load_links()),
            ryubing_installed: locate_ryubing().is_some(),
        })
    })
    .await
    .unwrap_or(ModsOverview { title_id: None, ryubing_installed: false });
    push_log(
        "INFO",
        &format!(
            "Mods : Title ID {}, Ryubing {}",
            overview.title_id.as_deref().unwrap_or("inconnu"),
            if overview.ryubing_installed { "installé" } else { "absent" }
        ),
    );
    overview
}

#[tauri::command]
pub fn mods_link_title(rom_path: String, title_id: String) -> Result<(), String> {
    push_log("INFO", &format!("Mods : association du Title ID {title_id}"));
    let result = checked_tid(&title_id).and_then(|tid| title_id::save_link(&rom_path, &tid));
    log_action(&format!("Mods : lier {title_id}"), &result, |_| "ok".into());
    result
}

#[tauri::command]
pub async fn mods_search_games(query: String) -> Result<Vec<CatalogGame>, String> {
    push_log("INFO", &format!("Mods : recherche de jeu « {} »", query.trim()));
    let result = async {
        if query.trim().is_empty() {
            return Ok(vec![]);
        }
        let games = {
            let _catalog = CATALOG.lock().await;
            catalog::all_games().await?
        };
        Ok(filter_games(games, &query))
    }
    .await;
    log_action("Mods : recherche de jeu", &result, |g| format!("{} résultat(s)", g.len()));
    result
}

async fn list_inner(title_id: &str) -> Result<ModsList, String> {
    let tid = checked_tid(title_id)?;
    let installed = match locate_ryubing() {
        Some(ry) => {
            let t = tid.clone();
            blocking(move || Ok(ry.installed(&t))).await?
        }
        None => vec![],
    };
    let _catalog = CATALOG.lock().await;
    let catalog: Vec<ModSummary> = catalog::mods_for_title(&tid).await?.into_iter().filter(|m| !m.demo).collect();
    let mut updates = Vec::new();
    for m in &installed {
        let Some(man) = &m.manifest else { continue };
        match catalog::detail(&man.mod_id).await {
            Ok(d) => {
                if manifest::update_available(man, &d) {
                    updates.push(m.folder.clone());
                }
            }
            Err(e) => push_log("WARN", &format!("Mods : mise à jour de {} non vérifiée : {e}", m.folder)),
        }
    }
    Ok(ModsList { catalog, installed, updates })
}

#[tauri::command]
pub async fn mods_list(title_id: String) -> Result<ModsList, String> {
    push_log("INFO", &format!("Mods : liste pour {title_id}"));
    let result = list_inner(&title_id).await;
    log_action(&format!("Mods : liste {title_id}"), &result, |l| {
        format!("{} au catalogue, {} installé(s), {} mise(s) à jour", l.catalog.len(), l.installed.len(), l.updates.len())
    });
    result
}

#[tauri::command]
pub async fn mods_detail(mod_id: String) -> Result<ModDetail, String> {
    push_log("INFO", &format!("Mods : fiche {mod_id}"));
    let result = {
        let _catalog = CATALOG.lock().await;
        catalog::detail(&mod_id).await
    };
    log_action(&format!("Mods : fiche {mod_id}"), &result, |d| d.summary.name.clone());
    result
}

fn choose_file(files: &[GbFile], file_id: Option<u64>) -> Result<&GbFile, String> {
    match file_id {
        Some(id) => files.iter().find(|f| f.id == id).ok_or_else(|| "Ce fichier n'est plus proposé sur la fiche".into()),
        None if files.len() == 1 => Ok(&files[0]),
        None => Err("Plusieurs fichiers : choisir celui à installer".into()),
    }
}

async fn install_github(ry: &Ryubing, tid: &str, d: &ModDetail, sid: &str, app: &tauri::AppHandle) -> Result<InstallStep, String> {
    let meta = d.github.as_ref().ok_or("Fiche GitHub sans dépôt")?;
    // Un téléchargement par chemin, pour les builds utilisables seulement.
    let mut wanted: Vec<(String, u64, String)> = Vec::new();
    for b in &meta.builds {
        let Some(dl) = &b.download else { continue };
        let id: String = b.id.chars().take(16).collect();
        if let Err(e) = github::check_build_id(&b.id) {
            push_log("WARN", &format!("Mods : build {id:?} ignorée : {e}"));
            continue;
        }
        if github::patch_kind(&dl.kind).is_none() {
            push_log("WARN", &format!("Mods : build {id} ignorée : type {}", dl.kind));
            continue;
        }
        let max = if dl.member.is_some() { archive::LIMITS.max_compressed } else { MAX_PATCH };
        if dl.size_bytes == 0 || dl.size_bytes > max {
            push_log("WARN", &format!("Mods : build {id} ignorée : taille {}", dl.size_bytes));
            continue;
        }
        if !wanted.iter().any(|w| w.0 == dl.path) {
            wanted.push((dl.path.clone(), dl.size_bytes, dl.sha256.clone()));
        }
    }
    let total: u64 = wanted.iter().map(|w| w.1).sum();
    let dl_dir = work_dir(ry, sid).join("dl");
    let mut downloaded = HashMap::new();
    let mut offset = 0u64;
    for (i, (path, size, sha)) in wanted.iter().enumerate() {
        let url = github::raw_url(&meta.repository, &meta.commit, path);
        let dest = dl_dir.join(i.to_string());
        let (app2, mod_id, base) = (app.clone(), d.summary.id.clone(), offset);
        let progress = move |done: u64, _: u64| emit(&app2, &mod_id, "download", base + done, total);
        match download::fetch_verified(&url, Origin::Github, *size, Some(sha), &dest, &progress).await {
            Ok(_) => {
                downloaded.insert(path.clone(), dest);
            }
            Err(e) => push_log("WARN", &format!("Mods : fichier {} de {} ignoré : {e}", i + 1, d.summary.name)),
        }
        offset += size;
    }
    emit(app, &d.summary.id, "install", 0, 0);
    let base = base_manifest(d, tid, manifest::github_version(meta));
    let (ry2, tid2, sid2, builds) = (Ryubing { base: ry.base.clone() }, tid.to_string(), sid.to_string(), meta.builds.clone());
    blocking(move || finish_github(&ry2, &tid2, base, &sid2, &builds, &downloaded)).await
}

async fn install_gamebanana(
    ry: &Ryubing,
    tid: &str,
    d: &ModDetail,
    file_id: Option<u64>,
    sid: &str,
    previous_variant: Option<String>,
    app: &tauri::AppHandle,
) -> Result<InstallStep, String> {
    let ext = d.external.as_ref().ok_or("Fiche GameBanana sans fichier")?;
    let file = choose_file(&ext.files, file_id)?;
    let link = |reason: &str| Ok(link_only(reason, d.summary.source_url.clone()));
    if !download::source_url_allowed(&Origin::GameBanana, &file.download_url) {
        push_log("WARN", &format!("Mods : lien de téléchargement de {} non pris en charge", d.summary.name));
        return link("unsupported_url");
    }
    if file.size_bytes == 0 {
        return link("unknown_size");
    }
    if file.size_bytes > archive::LIMITS.max_compressed {
        return link("too_large");
    }
    let work = work_dir(ry, sid);
    let archive_path = work.join("archive");
    let (app2, mod_id, total) = (app.clone(), d.summary.id.clone(), file.size_bytes);
    let progress = move |done: u64, _: u64| emit(&app2, &mod_id, "download", done, total);
    let sha = download::fetch_verified(&file.download_url, Origin::GameBanana, file.size_bytes, file.sha256.as_deref(), &archive_path, &progress)
        .await?;
    if archive::sniff(&archive_path).is_none() {
        return link("unknown_format");
    }
    emit(app, &d.summary.id, "extract", 0, 0);
    let extracted = work.join("x");
    let (a, x) = (archive_path.clone(), extracted.clone());
    blocking(move || {
        let r = archive::extract_limited(&a, &x, &archive::LIMITS);
        let _ = fs::remove_file(&a);
        r
    })
    .await?;
    emit(app, &d.summary.id, "install", 0, 0);
    let mut base = base_manifest(d, tid, manifest::gamebanana_version(file.id, &sha));
    base.file_id = Some(file.id);
    base.file_name = Some(file.name.clone());
    base.file_uploaded_at = file.uploaded_at.clone();
    let (ry2, tid2) = (Ryubing { base: ry.base.clone() }, tid.to_string());
    blocking(move || finish_from_extracted(&ry2, &tid2, base, &extracted, None, previous_variant.as_deref())).await
}

async fn install(title_id: &str, mod_id: &str, file_id: Option<u64>, app: &tauri::AppHandle, label: &mut String) -> Result<InstallStep, String> {
    let tid = checked_tid(title_id)?;
    let ry = require_ryubing()?;
    // Fiche toujours revalidée juste avant l'installation.
    let d = {
        let _catalog = CATALOG.lock().await;
        catalog::detail(mod_id).await?
    };
    *label = d.summary.name.clone();
    if !d.summary.title_ids.is_empty() && !d.summary.title_ids.iter().any(|t| t.eq_ignore_ascii_case(&tid)) {
        return Err("Ce mod est pour un autre jeu".into());
    }
    let route = match install_route(&d) {
        Ok(r) => r,
        Err(step) => return Ok(step),
    };
    sweep_stale(&ry);
    let previous_variant = ry
        .installed(&tid)
        .into_iter()
        .filter_map(|m| m.manifest)
        .find(|m| m.mod_id == d.summary.id)
        .and_then(|m| m.variant);
    let sid = new_staging_id(&d.summary.id);
    let _flight = InFlight::new(&sid);
    emit(app, &d.summary.id, "download", 0, 0);
    let result = match route {
        Route::Github => install_github(&ry, &tid, &d, &sid, app).await,
        Route::GameBanana => install_gamebanana(&ry, &tid, &d, file_id, &sid, previous_variant, app).await,
    };
    if !matches!(result, Ok(InstallStep::ChooseVariant { .. })) {
        cleanup(&ry, &sid);
    }
    result
}

#[tauri::command]
pub async fn mods_install(title_id: String, mod_id: String, file_id: Option<u64>, app_handle: tauri::AppHandle) -> Result<InstallStep, String> {
    push_log("INFO", &format!("Mods : installation de {mod_id} demandée ({title_id})"));
    let mut label = mod_id.clone();
    let result = install(&title_id, &mod_id, file_id, &app_handle, &mut label).await;
    log_action(&format!("Mods : installer {label}"), &result, describe_step);
    result
}

#[tauri::command]
pub async fn mods_choose_variant(staging_id: String, variant: String) -> Result<InstallStep, String> {
    push_log("INFO", &format!("Mods : variante « {variant} » choisie ({staging_id})"));
    let label = pending_map().get(&staging_id).map(|p| p.base.name.clone()).unwrap_or_else(|| staging_id.clone());
    let result = blocking(move || choose_variant_blocking(&staging_id, &variant)).await;
    log_action(&format!("Mods : installer {label}"), &result, describe_step);
    result
}

#[tauri::command]
pub async fn mods_cancel_install(staging_id: String) {
    push_log("INFO", &format!("Mods : installation {staging_id} annulée"));
    let _ = blocking(move || {
        cancel_install_blocking(&staging_id);
        Ok(())
    })
    .await;
    push_log("INFO", "Mods : préparation supprimée");
}

#[tauri::command]
pub async fn mods_set_enabled(title_id: String, folder: String, enabled: bool) -> Result<(), String> {
    push_log("INFO", &format!("Mods : {} {folder} ({title_id})", if enabled { "activation de" } else { "désactivation de" }));
    let label = format!("Mods : {} {folder}", if enabled { "activer" } else { "désactiver" });
    let result = blocking(move || set_enabled_in(&require_ryubing()?, &checked_tid(&title_id)?, &folder, enabled)).await;
    log_action(&label, &result, |_| "ok".into());
    result
}

#[tauri::command]
pub async fn mods_set_cheat(title_id: String, folder: String, cheat: String, enabled: bool) -> Result<(), String> {
    push_log("INFO", &format!("Mods : cheat « {cheat} » de {folder} {}", if enabled { "coché" } else { "décoché" }));
    let label = format!("Mods : cheat {cheat} {}", if enabled { "activé" } else { "désactivé" });
    let result = blocking(move || set_cheat_in(&require_ryubing()?, &checked_tid(&title_id)?, &folder, &cheat, enabled)).await;
    log_action(&label, &result, |_| "ok".into());
    result
}

#[tauri::command]
pub async fn mods_uninstall(title_id: String, folder: String) -> Result<(), String> {
    push_log("INFO", &format!("Mods : désinstallation de {folder} ({title_id})"));
    let label = format!("Mods : désinstaller {folder}");
    let result = blocking(move || require_ryubing()?.uninstall(&checked_tid(&title_id)?, &folder)).await;
    log_action(&label, &result, |_| "ok".into());
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    const TID: &str = "0100A5C00D162000";

    fn ryu(tag: &str) -> (PathBuf, Ryubing) {
        let root = std::env::temp_dir().join(format!("emuworld_modcmd_{}_{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let base = root.join("portable");
        fs::create_dir_all(&base).unwrap();
        (root, Ryubing { base })
    }

    fn detail(json: &str) -> ModDetail {
        serde_json::from_str(json).unwrap()
    }

    fn gb_base() -> Manifest {
        Manifest {
            source: "gamebanana".into(),
            mod_id: "gb-1".into(),
            title_id: TID.into(),
            name: "Big Mod".into(),
            author: Some("A".into()),
            source_url: Some("https://gamebanana.com/mods/1".into()),
            version: "1-0123456789abcdef".into(),
            file_id: Some(1),
            file_name: Some("m.zip".into()),
            file_uploaded_at: None,
            variant: None,
            cheats: vec![],
            installed_at: "2026-12-22T10:00:00Z".into(),
            files: vec![],
        }
    }

    fn write_tree(dir: &Path, files: &[(&str, &str)]) {
        for (rel, content) in files {
            let p = dir.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, content).unwrap();
        }
    }

    /// Archive déjà extraite d'une installation en cours : `<staging>/<sid>/x`.
    fn extracted(ry: &Ryubing, files: &[(&str, &str)]) -> (String, PathBuf) {
        let sid = new_staging_id("gb-1");
        let x = work_dir(ry, &sid).join("x");
        fs::create_dir_all(&x).unwrap();
        write_tree(&x, files);
        (sid, x)
    }

    fn staging_entries(ry: &Ryubing) -> Vec<String> {
        let Ok(rd) = fs::read_dir(ry.staging_dir()) else { return vec![] };
        let mut v: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    fn pending(sid: &str) -> bool {
        PENDING.lock().unwrap().contains_key(sid)
    }

    fn installed_of(step: InstallStep) -> InstalledMod {
        match step {
            InstallStep::Installed { installed } => installed,
            InstallStep::ChooseVariant { variants, .. } => panic!("choix de variante inattendu : {variants:?}"),
            InstallStep::LinkOnly { reason, .. } => panic!("lien seulement inattendu : {reason}"),
        }
    }

    #[test]
    fn unknown_source_and_demo_are_link_only() {
        let link = |j: &str| match install_route(&detail(j)) {
            Err(InstallStep::LinkOnly { reason, source_url }) => (reason, source_url),
            Err(_) => panic!("étape inattendue"),
            Ok(r) => panic!("route inattendue {r:?}"),
        };
        let (reason, url) = link(r#"{"id":"x","name":"N","source":"newsource","source_url":"https://example.org/m"}"#);
        assert_eq!(reason, "unknown_source");
        assert_eq!(url.as_deref(), Some("https://example.org/m"));

        let gh = include_str!("testdata/detail_github_cheat.json");
        let mut demo: serde_json::Value = serde_json::from_str(gh).unwrap();
        demo["demo"] = true.into();
        assert_eq!(link(&demo.to_string()).0, "demo");
        let gb = include_str!("testdata/detail_gamebanana.json");
        let mut demo: serde_json::Value = serde_json::from_str(gb).unwrap();
        demo["demo"] = true.into();
        assert_eq!(link(&demo.to_string()).0, "demo");

        // GitHub sans téléchargement, ou d'un type inconnu ; GameBanana sans fichier.
        assert_eq!(
            link(r#"{"id":"x","name":"N","source":"github","github":{"repository":"a/b","commit":"c","builds":[{"id":"0123456789ABCDEF"}]}}"#).0,
            "no_download"
        );
        assert_eq!(
            link(r#"{"id":"x","name":"N","source":"github","github":{"repository":"a/b","commit":"c","builds":[{"id":"0123456789ABCDEF","download":{"path":"p","size_bytes":1,"sha256":"00","kind":"nso"}}]}}"#).0,
            "no_download"
        );
        assert_eq!(link(r#"{"id":"x","name":"N","source":"github"}"#).0, "no_download");
        assert_eq!(link(r#"{"id":"x","name":"N","source":"gamebanana","external":{"id":1,"files":[]}}"#).0, "no_file");

        assert_eq!(install_route(&detail(gh)).ok(), Some(Route::Github));
        assert_eq!(install_route(&detail(gb)).ok(), Some(Route::GameBanana));
    }

    #[test]
    fn one_root_installs_directly() {
        let (root, ry) = ryu("one_root");
        let (sid, x) = extracted(
            &ry,
            &[("MyMod/atmosphere/contents/0100A5C00D162000/romfs/data.bin", "d"), ("MyMod/readme.txt", "r")],
        );
        let installed = installed_of(finish_from_extracted(&ry, TID, gb_base(), &x, None, None).unwrap());
        assert_eq!(installed.folder, ryubing::folder_name("Big Mod", "gb-1"));
        assert!(installed.enabled);
        let dir = ry.contents_dir(TID).join(&installed.folder);
        assert_eq!(fs::read_to_string(dir.join("romfs").join("data.bin")).unwrap(), "d");
        assert!(!dir.join("readme.txt").exists());
        let m = installed.manifest.unwrap();
        assert_eq!(m.variant.as_deref(), Some("MyMod"));
        assert_eq!(m.files, vec!["romfs/data.bin".to_string()]);
        assert_eq!(m.title_id, TID);
        assert!(staging_entries(&ry).is_empty(), "préparation restante : {:?}", staging_entries(&ry));
        assert!(!pending(&sid));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn several_roots_ask_for_a_variant_with_previous_preselected() {
        let (root, ry) = ryu("variants");
        let tree = [("60fps/romfs/a.txt", "60"), ("30fps/romfs/a.txt", "30")];
        let (sid, x) = extracted(&ry, &tree);
        match finish_from_extracted(&ry, TID, gb_base(), &x, None, Some("60fps")).unwrap() {
            InstallStep::ChooseVariant { staging_id, variants, preselected } => {
                assert_eq!(staging_id, sid);
                assert_eq!(variants, vec!["30fps".to_string(), "60fps".to_string()]);
                assert_eq!(preselected.as_deref(), Some("60fps"));
            }
            _ => panic!("un choix de variante était attendu"),
        }
        // La préparation est gardée pour le choix du joueur.
        assert!(x.join("60fps").is_dir());
        assert!(pending(&sid));

        let installed = installed_of(choose_variant_blocking(&sid, "60fps").unwrap());
        let dir = ry.contents_dir(TID).join(&installed.folder);
        assert_eq!(fs::read_to_string(dir.join("romfs").join("a.txt")).unwrap(), "60");
        assert_eq!(installed.manifest.unwrap().variant.as_deref(), Some("60fps"));
        assert!(!pending(&sid));
        assert!(staging_entries(&ry).is_empty(), "préparation restante : {:?}", staging_entries(&ry));

        // Variante précédente absente de la nouvelle archive : rien de présélectionné ;
        // annuler supprime la préparation.
        let (sid2, x2) = extracted(&ry, &tree);
        match finish_from_extracted(&ry, TID, gb_base(), &x2, None, Some("1440p")).unwrap() {
            InstallStep::ChooseVariant { preselected, .. } => assert!(preselected.is_none()),
            _ => panic!("un choix de variante était attendu"),
        }
        cancel_install_blocking(&sid2);
        assert!(!pending(&sid2));
        assert!(staging_entries(&ry).is_empty(), "préparation restante : {:?}", staging_entries(&ry));
        assert!(choose_variant_blocking(&sid2, "60fps").is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn no_root_is_link_only() {
        let (root, ry) = ryu("no_root");
        let (sid, x) = extracted(&ry, &[("readme.txt", "r"), ("data/romfslite/a.bin", "x")]);
        match finish_from_extracted(&ry, TID, gb_base(), &x, None, None).unwrap() {
            InstallStep::LinkOnly { reason, source_url } => {
                assert_eq!(reason, "no_root");
                assert_eq!(source_url.as_deref(), Some("https://gamebanana.com/mods/1"));
            }
            _ => panic!("lien seulement attendu"),
        }
        assert!(staging_entries(&ry).is_empty());
        assert!(!pending(&sid));
        assert!(ry.installed(TID).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn archive_cheats_are_installed_unchecked() {
        let (root, ry) = ryu("archive_cheats");
        let cheats = "[Inf HP]\n04000000 00000000 00000001\n[Moon Jump]\n04000000 00000004 00000002\n";
        let (_, x) = extracted(
            &ry,
            &[
                ("Pack/cheats/0123456789abcdef.txt", cheats),
                ("Pack/cheats/broken.txt", "pas un cheat"),
                ("Pack/romfs/a.txt", "a"),
            ],
        );
        let installed = installed_of(finish_from_extracted(&ry, TID, gb_base(), &x, None, None).unwrap());
        let names: Vec<(String, bool)> = installed.cheats.iter().map(|c| (c.name.clone(), c.enabled)).collect();
        assert_eq!(names, vec![("Inf HP".to_string(), false), ("Moon Jump".to_string(), false)]);
        let lines: Vec<String> = installed.manifest.unwrap().cheats.into_iter().map(|c| c.enabled_line).collect();
        assert_eq!(lines, vec!["0123456789ABCDEF-<Inf HP Cheat>".to_string(), "0123456789ABCDEF-<Moon Jump Cheat>".to_string()]);
        let enabled = fs::read_to_string(ry.enabled_txt(TID)).unwrap_or_default();
        assert!(enabled.trim().is_empty(), "aucun cheat ne doit être coché : {enabled:?}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn staging_is_removed_after_error() {
        let (root, ry) = ryu("staging_error");
        // Archive d'un autre jeu.
        let (sid, x) = extracted(&ry, &[("contents/0100000000010000/romfs/a.txt", "a")]);
        assert!(finish_from_extracted(&ry, TID, gb_base(), &x, None, None).is_err());
        assert!(staging_entries(&ry).is_empty(), "préparation restante : {:?}", staging_entries(&ry));
        assert!(!pending(&sid));

        // Un dossier fait à la main porte déjà ce nom : refus, rien n'est touché.
        let hand = ry.contents_dir(TID).join(ryubing::folder_name("Big Mod", "gb-1"));
        write_tree(&hand, &[("romfs/mine.txt", "mine")]);
        let (_, x) = extracted(&ry, &[("romfs/a.txt", "a")]);
        assert!(finish_from_extracted(&ry, TID, gb_base(), &x, None, None).is_err());
        assert_eq!(fs::read_to_string(hand.join("romfs").join("mine.txt")).unwrap(), "mine");
        assert!(staging_entries(&ry).is_empty(), "préparation restante : {:?}", staging_entries(&ry));

        // Variante inconnue choisie.
        let (sid, x) = extracted(&ry, &[("A/romfs/a.txt", "a"), ("B/romfs/a.txt", "b")]);
        assert!(matches!(finish_from_extracted(&ry, TID, gb_base(), &x, None, None), Ok(InstallStep::ChooseVariant { .. })));
        assert!(choose_variant_blocking(&sid, "C").is_err());
        assert!(!pending(&sid));
        assert!(staging_entries(&ry).is_empty(), "préparation restante : {:?}", staging_entries(&ry));

        // Un dossier d'extraction hors de la préparation n'est jamais supprimé.
        let outside = root.join("ailleurs").join("x");
        write_tree(&outside, &[("romfs/a.txt", "a")]);
        assert!(finish_from_extracted(&ry, TID, gb_base(), &outside, None, None).is_err());
        assert!(outside.join("romfs").join("a.txt").is_file());
        let _ = fs::remove_dir_all(&root);
    }

    fn builds(json: &str) -> Vec<GithubBuild> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn github_build_with_bad_id_is_skipped() {
        let (root, _) = ryu("gh_bad_id");
        let dl = root.join("dl");
        write_tree(&dl, &[("p1", "@nsobid-ABCDEF0123456789\n@enabled\n"), ("p2", "IPS32EEOF")]);
        let downloaded: HashMap<String, PathBuf> = [("p1".to_string(), dl.join("p1")), ("p2".to_string(), dl.join("p2"))].into();
        let ready = root.join("ready");
        fs::create_dir_all(&ready).unwrap();
        let bs = builds(
            r#"[{"id":"../../evil00000000000000","download":{"path":"p2","size_bytes":1,"sha256":"00","kind":"ips"}},
                {"id":"ABCDEF0123456789","download":{"path":"p1","size_bytes":1,"sha256":"00","kind":"pchtxt"}},
                {"id":"1111111111111111","download":{"path":"p1","size_bytes":1,"sha256":"00","kind":"pchtxt"}}]"#,
        );
        let (files, cheats) = github_stage(&ready, &bs, &downloaded).unwrap();
        // Le pchtxt ne vise que ABCDEF… : la build 1111… est ignorée aussi.
        assert_eq!(files, vec!["exefs/ABCDEF0123456789.pchtxt".to_string()]);
        assert!(cheats.is_empty());
        let all: Vec<_> = walkdir::WalkDir::new(&root).into_iter().flatten().filter(|e| e.file_type().is_file()).map(|e| e.into_path()).collect();
        assert_eq!(all.len(), 3, "{all:?}");
        // Aucune build utilisable → erreur.
        let ready2 = root.join("ready2");
        fs::create_dir_all(&ready2).unwrap();
        assert!(github_stage(&ready2, &bs[..1], &downloaded).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn github_patch_inside_zip_reads_only_member() {
        let (root, _) = ryu("gh_zip");
        let zip_path = root.join("pack.zip");
        {
            let mut w = zip::ZipWriter::new(fs::File::create(&zip_path).unwrap());
            let opts = zip::write::SimpleFileOptions::default();
            w.start_file("Game/exefs/2.0.pchtxt", opts).unwrap();
            w.write_all(b"@nsobid-ABCDEF0123456789\n").unwrap();
            w.start_file("Game/exefs/other.pchtxt", opts).unwrap();
            w.write_all(b"@nsobid-2222222222222222\n").unwrap();
            w.finish().unwrap();
        }
        let downloaded: HashMap<String, PathBuf> = [("pack.zip".to_string(), zip_path)].into();
        let ready = root.join("ready");
        fs::create_dir_all(&ready).unwrap();
        let bs = builds(
            r#"[{"id":"ABCDEF0123456789","download":{"path":"pack.zip","size_bytes":1,"sha256":"00","kind":"pchtxt","member":"Game/exefs/2.0.pchtxt"}},
                {"id":"3333333333333333","download":{"path":"pack.zip","size_bytes":1,"sha256":"00","kind":"pchtxt","member":"absent.pchtxt"}}]"#,
        );
        let (files, _) = github_stage(&ready, &bs, &downloaded).unwrap();
        assert_eq!(files, vec!["exefs/ABCDEF0123456789.pchtxt".to_string()]);
        assert_eq!(
            fs::read_to_string(ready.join("exefs").join("ABCDEF0123456789.pchtxt")).unwrap(),
            "@nsobid-ABCDEF0123456789\n"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn github_cheats_are_installed_checked_and_toggled_by_name() {
        let (root, ry) = ryu("gh_cheats");
        let d = detail(include_str!("testdata/detail_github_cheat.json"));
        let meta = d.github.clone().unwrap();
        let dl = root.join("dl");
        let text = "[30 FPS]\n04000000 00000000 00000001\n";
        let mut downloaded = HashMap::new();
        for (i, b) in meta.builds.iter().enumerate() {
            let p = dl.join(i.to_string());
            write_tree(&dl, &[(&i.to_string(), text)]);
            downloaded.insert(b.download.as_ref().unwrap().path.clone(), p);
        }
        let base = base_manifest(&d, TID, manifest::github_version(&meta));
        assert_eq!(base.source, "github");
        assert_eq!(base.mod_id, d.summary.id);
        let sid = new_staging_id(&d.summary.id);
        let installed = installed_of(finish_github(&ry, TID, base.clone(), &sid, &meta.builds, &downloaded).unwrap());
        let folder = installed.folder.clone();
        // Deux builds, une seule case « 30 FPS », cochée.
        assert_eq!(installed.cheats.len(), 1);
        assert!(installed.cheats[0].enabled);
        let enabled = fs::read_to_string(ry.enabled_txt(TID)).unwrap();
        assert!(enabled.contains("03FE981064A8E44F-<30 FPS Cheat>"));
        assert!(enabled.contains("D02CD50295124A48-<30 FPS Cheat>"));
        assert!(staging_entries(&ry).is_empty(), "préparation restante : {:?}", staging_entries(&ry));

        // Décocher retire toutes les lignes de ce nom.
        set_cheat_in(&ry, TID, &folder, "30 FPS", false).unwrap();
        assert!(fs::read_to_string(ry.enabled_txt(TID)).unwrap().trim().is_empty());
        assert!(set_cheat_in(&ry, TID, &folder, "Inconnu", true).is_err());

        // Une mise à jour ne recoche pas ce que le joueur a décoché.
        let sid = new_staging_id(&d.summary.id);
        let installed = installed_of(finish_github(&ry, TID, base, &sid, &meta.builds, &downloaded).unwrap());
        assert!(!installed.cheats[0].enabled);

        // Activer / désactiver passe par mods.json.
        set_enabled_in(&ry, TID, &folder, false).unwrap();
        assert!(!ry.installed(TID).iter().find(|m| m.folder == folder).unwrap().enabled);

        // Dossier fait à la main : aucune modification.
        write_tree(&ry.contents_dir(TID).join("Hand"), &[("romfs/a.txt", "a")]);
        assert!(set_enabled_in(&ry, TID, "Hand", false).is_err());
        assert!(set_cheat_in(&ry, TID, "Hand", "30 FPS", true).is_err());
        assert!(set_enabled_in(&ry, TID, "Absent", false).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn stale_staging_is_swept_but_not_pending_in_flight_or_uninstall_trash() {
        let (root, ry) = ryu("sweep");
        let staging = ry.staging_dir();
        for name in ["install-old-1", "install-old-1-ready", "uninstall-1-2", "autre"] {
            fs::create_dir_all(staging.join(name)).unwrap();
        }
        let (waiting, x) = extracted(&ry, &[("A/romfs/a.txt", "a"), ("B/romfs/a.txt", "b")]);
        assert!(matches!(finish_from_extracted(&ry, TID, gb_base(), &x, None, None), Ok(InstallStep::ChooseVariant { .. })));
        let flying = new_staging_id("gh-x");
        fs::create_dir_all(staging.join(&flying)).unwrap();
        let guard = InFlight::new(&flying);
        sweep_stale(&ry);
        let mut want = vec!["autre".to_string(), "uninstall-1-2".to_string(), waiting.clone(), flying.clone()];
        want.sort();
        assert_eq!(staging_entries(&ry), want);
        drop(guard);
        cancel_install_blocking(&waiting);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn install_step_and_progress_have_the_ui_shape() {
        let v = serde_json::to_value(InstallStep::ChooseVariant {
            staging_id: "install-x-1-0".into(),
            variants: vec!["A".into()],
            preselected: None,
        })
        .unwrap();
        assert_eq!(v, serde_json::json!({"status":"choose_variant","staging_id":"install-x-1-0","variants":["A"],"preselected":null}));
        let v = serde_json::to_value(link_only("no_root", None)).unwrap();
        assert_eq!(v, serde_json::json!({"status":"link_only","reason":"no_root","source_url":null}));
        let (root, ry) = ryu("shape");
        let (_, x) = extracted(&ry, &[("romfs/a.txt", "a")]);
        let v = serde_json::to_value(finish_from_extracted(&ry, TID, gb_base(), &x, None, None).unwrap()).unwrap();
        assert_eq!(v["status"], "installed");
        assert_eq!(v["installed"]["folder"], ryubing::folder_name("Big Mod", "gb-1"));
        let p = serde_json::to_value(Progress { mod_id: "gb-1".into(), stage: "download", done: 5, total: 10 }).unwrap();
        assert_eq!(p, serde_json::json!({"mod_id":"gb-1","stage":"download","done":5,"total":10}));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn game_search_matches_names_ignoring_case_and_is_capped() {
        let games: Vec<CatalogGame> = (0..40)
            .map(|i| CatalogGame { title_id: format!("{:016X}", i), name: format!("Zelda {i}"), mod_count: 1 })
            .chain([CatalogGame { title_id: "0100000000010000".into(), name: "Mario".into(), mod_count: 1 }])
            .collect();
        assert_eq!(filter_games(games.clone(), "zELDa").len(), 30);
        let mario = filter_games(games.clone(), "  mar ");
        assert_eq!(mario.len(), 1);
        assert_eq!(mario[0].name, "Mario");
        assert!(filter_games(games, "   ").is_empty());
    }
}
