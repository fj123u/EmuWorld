//! Ryubing : dossiers de mods, activation (`mods.json`), cheats, installation sûre.
//!
//! Seul module qui écrit dans les données de Ryubing, là où vivent les mods,
//! sauvegardes et clés du joueur : il ne touche jamais qu'à `contents_dir(tid)`,
//! `mods_json(tid)`, `enabled_txt(tid)` et `staging_dir()`, et jamais à un
//! dossier sans manifeste EmuWorld.

use super::manifest::{self, CheatEntry, Manifest};
use crate::push_log;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

pub struct Ryubing {
    pub base: PathBuf,
}

#[derive(Serialize, Clone)]
pub struct CheatState {
    pub name: String,
    pub enabled: bool,
}

#[derive(Serialize, Clone)]
pub struct InstalledMod {
    pub folder: String,
    pub name: String,
    pub manifest: Option<Manifest>,
    pub enabled: bool,
    pub cheats: Vec<CheatState>,
}

/// Dossier de données de Ryubing : `portable/` à côté de l'exécutable s'il
/// existe, sinon le dossier de configuration de l'utilisateur (`%APPDATA%`).
pub fn locate(emulators_dir: &Path, executable_name: &str) -> Option<Ryubing> {
    locate_in(emulators_dir, executable_name, dirs::config_dir().as_deref())
}

pub fn locate_in(emulators_dir: &Path, executable_name: &str, config_dir: Option<&Path>) -> Option<Ryubing> {
    let install = emulators_dir.join("ryubing");
    if !install.is_dir() {
        return None;
    }
    let exe_dir = crate::executable_dir(&install, executable_name);
    let portable = exe_dir.join("portable");
    if portable.is_dir() {
        return Some(Ryubing { base: portable });
    }
    Some(Ryubing { base: config_dir?.join("Ryujinx") })
}

fn invalid_tid(tid: &str) -> bool {
    tid.len() != 16 || !tid.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Un seul nom de dossier simple : ni séparateur, ni `..`, ni le dossier des
/// cheats, ni un reste d'installation (`.old`).
fn invalid_folder(folder: &str) -> bool {
    let mut comps = Path::new(folder).components();
    let single = matches!((comps.next(), comps.next()), (Some(Component::Normal(c)), None) if c == std::ffi::OsStr::new(folder));
    !single
        || folder.contains(['/', '\\', ':'])
        || folder.ends_with(['.', ' '])
        || folder.eq_ignore_ascii_case("cheats")
        || folder.to_ascii_lowercase().ends_with(".old")
}

/// Nom de dossier sûr sous Windows et Linux, stable pour un `mod_id` donné.
pub fn folder_name(name: &str, mod_id: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    let capped: String = cleaned.trim().chars().take(48).collect();
    let capped = capped.trim_end_matches(['.', ' ']).trim_start();
    let digest = Sha256::digest(mod_id.as_bytes());
    let hash: String = digest.iter().take(4).map(|b| format!("{b:02x}")).collect();
    if capped.is_empty() {
        format!("[{hash}]")
    } else {
        format!("{capped} [{hash}]")
    }
}

fn read_json_file(path: &Path) -> io::Result<Option<Value>> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map(Some)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("mods.json illisible: {e}"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Ryubing compares with an ordinal, case-sensitive `Equals`; Windows paths
/// differ only in case for the same folder, so we match them loosely there.
fn same_path(a: &str, b: &str) -> bool {
    if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b }
}

fn path_string(p: &Path) -> String {
    p.to_string_lossy().to_string()
}

/// Lignes de `enabled.txt` ; fichier absent = vide, toute autre erreur (lecture,
/// encodage) remonte pour ne jamais réécrire le fichier à partir d'une liste vide.
fn enabled_lines(path: &Path) -> io::Result<Vec<String>> {
    match fs::read_to_string(path) {
        Ok(t) => Ok(t.trim_start_matches('\u{feff}').lines().map(|l| l.trim_end().to_string()).filter(|l| !l.is_empty()).collect()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e),
    }
}

/// Sous-dossier de `parent` dont le nom est `name` à la casse près (Ryubing
/// cherche ses dossiers ainsi) ; à défaut, `name` en minuscules.
fn existing_ci(parent: &Path, name: &str) -> PathBuf {
    if let Ok(entries) = fs::read_dir(parent) {
        let mut found: Vec<PathBuf> = entries
            .flatten()
            .filter(|e| e.path().is_dir() && e.file_name().to_string_lossy().eq_ignore_ascii_case(name))
            .map(|e| e.path())
            .collect();
        found.sort();
        if let Some(p) = found.into_iter().next() {
            return p;
        }
    }
    parent.join(name.to_lowercase())
}

impl Ryubing {
    pub fn contents_dir(&self, tid: &str) -> PathBuf {
        existing_ci(&self.base.join("mods").join("contents"), tid)
    }
    pub fn mods_json(&self, tid: &str) -> PathBuf {
        self.base.join("games").join(tid.to_lowercase()).join("mods.json")
    }
    pub fn enabled_txt(&self, tid: &str) -> PathBuf {
        self.contents_dir(tid).join("cheats").join("enabled.txt")
    }
    pub fn staging_dir(&self) -> PathBuf {
        self.base.join(".emuworld-staging")
    }

    /// Nouveau dossier `uninstall-<pid>-<nanos>-<n>` de la préparation (même
    /// volume que les mods) : ce qui y est renommé n'est plus vu par Ryubing.
    fn trash_path(&self) -> Result<PathBuf, String> {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let staging = self.staging_dir();
        fs::create_dir_all(&staging).map_err(|e| format!("Dossier de préparation non créé : {e}"))?;
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(staging.join(format!("uninstall-{}-{nanos}-{n}", std::process::id())))
    }

    /// Retire `dir` des mods en un renommage vers la préparation, puis le
    /// supprime là-bas. `Err` seulement s'il est resté dans les mods ; une
    /// suppression ratée laisse un dossier que Ryubing ne voit pas.
    fn discard(
        &self,
        dir: &Path,
        rename: &impl Fn(&Path, &Path) -> io::Result<()>,
        remove: &impl Fn(&Path) -> io::Result<()>,
    ) -> Result<(), String> {
        let trash = self.trash_path()?;
        rename(dir, &trash).map_err(|e| format!("{} non retiré des mods : {e}", dir.display()))?;
        if let Err(e) = remove(&trash) {
            push_log("WARN", &format!("Mods Ryubing : {} non supprimé (hors des mods) : {e}", trash.display()));
        }
        Ok(())
    }

    /// Active ou désactive un mod dans `mods.json`, en gardant les autres
    /// entrées et les champs inconnus. Un fichier illisible n'est jamais écrasé.
    pub fn set_mod_enabled(&self, tid: &str, mod_dir: &Path, name: &str, enabled: bool) -> io::Result<()> {
        if invalid_tid(tid) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Title ID invalide"));
        }
        push_log("INFO", &format!("Mods Ryubing : {} {} ({})", if enabled { "activation" } else { "désactivation" }, name, tid));
        let result = (|| {
            let file = self.mods_json(tid);
            let mut root = read_json_file(&file)?.unwrap_or_else(|| json!({ "mods": [] }));
            let list = root
                .as_object_mut()
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "mods.json inattendu"))?
                .entry("mods")
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "mods.json inattendu"))?;
            let path = path_string(mod_dir);
            match list.iter_mut().find(|e| e.get("path").and_then(Value::as_str).is_some_and(|p| same_path(p, &path))) {
                Some(entry) => {
                    if let Some(obj) = entry.as_object_mut() {
                        obj.insert("enabled".into(), json!(enabled));
                    }
                }
                None => list.push(json!({ "name": name, "path": path, "enabled": enabled })),
            }
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent)?;
            }
            let text = serde_json::to_string_pretty(&root).map_err(io::Error::other)?;
            crate::atomic_file::write(&file, text.as_bytes())
        })();
        match &result {
            Ok(()) => push_log("INFO", &format!("Mods Ryubing : {} {}", name, if enabled { "activé" } else { "désactivé" })),
            Err(e) => push_log("ERROR", &format!("Mods Ryubing : mods.json non modifié : {e}")),
        }
        result
    }

    fn remove_mods_json_entry(&self, tid: &str, mod_dir: &Path) -> io::Result<()> {
        let file = self.mods_json(tid);
        let Some(mut root) = read_json_file(&file)? else { return Ok(()) };
        let path = path_string(mod_dir);
        let Some(list) = root.get_mut("mods").and_then(Value::as_array_mut) else { return Ok(()) };
        let before = list.len();
        list.retain(|e| e.get("path").and_then(Value::as_str).is_none_or(|p| !same_path(p, &path)));
        if list.len() == before {
            return Ok(());
        }
        let text = serde_json::to_string_pretty(&root).map_err(io::Error::other)?;
        crate::atomic_file::write(&file, text.as_bytes())
    }

    /// Ajoute et retire des lignes de `cheats/enabled.txt` ; les autres lignes
    /// et l'absence de doublon sont préservées.
    pub fn set_cheat_lines(&self, tid: &str, add: &[String], remove: &[String]) -> io::Result<()> {
        if invalid_tid(tid) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Title ID invalide"));
        }
        push_log("INFO", &format!("Mods Ryubing : cheats {} ajoutés, {} retirés ({})", add.len(), remove.len(), tid));
        let result = (|| {
            let file = self.enabled_txt(tid);
            let mut lines = enabled_lines(&file)?;
            lines.retain(|l| !remove.contains(l));
            for l in add {
                if !lines.contains(l) {
                    lines.push(l.clone());
                }
            }
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut text = lines.join("\n");
            if !text.is_empty() {
                text.push('\n');
            }
            crate::atomic_file::write(&file, text.as_bytes())
        })();
        match &result {
            Ok(()) => push_log("INFO", &format!("Mods Ryubing : enabled.txt mis à jour ({tid})")),
            Err(e) => push_log("ERROR", &format!("Mods Ryubing : enabled.txt non modifié : {e}")),
        }
        result
    }

    /// Dossiers de `contents/<tid>` (hors `cheats`, qui n'est pas un mod). L'état
    /// vient de `mods.json`, relu à chaque appel : un changement fait dans la
    /// fenêtre de Ryubing est toujours visible.
    pub fn installed(&self, tid: &str) -> Vec<InstalledMod> {
        if invalid_tid(tid) {
            return vec![];
        }
        let dir = self.contents_dir(tid);
        let Ok(entries) = fs::read_dir(&dir) else { return vec![] };
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| !n.eq_ignore_ascii_case("cheats"))
            .filter(|n| !(n.to_ascii_lowercase().ends_with(".old") && manifest::read(&dir.join(n)).is_some()))
            .collect();
        names.sort();
        let mods_json = read_json_file(&self.mods_json(tid)).ok().flatten();
        let enabled_in_file = |path: &str| -> bool {
            mods_json
                .as_ref()
                .and_then(|v| v.get("mods"))
                .and_then(Value::as_array)
                .and_then(|l| l.iter().find(|e| e.get("path").and_then(Value::as_str).is_some_and(|p| same_path(p, path))))
                .and_then(|e| e.get("enabled"))
                .and_then(Value::as_bool)
                .unwrap_or(true)
        };
        let lines = enabled_lines(&self.enabled_txt(tid)).unwrap_or_default();
        names
            .into_iter()
            .map(|folder| {
                let path = dir.join(&folder);
                let m = manifest::read(&path);
                // Un cheat présent pour plusieurs builds n'a qu'une case,
                // cochée si l'une de ses lignes est dans enabled.txt.
                let mut cheats: Vec<CheatState> = Vec::new();
                for c in m.as_ref().map(|m| m.cheats.as_slice()).unwrap_or_default() {
                    let on = lines.contains(&c.enabled_line);
                    match cheats.iter_mut().find(|s| s.name == c.name) {
                        Some(s) => s.enabled |= on,
                        None => cheats.push(CheatState { name: c.name.clone(), enabled: on }),
                    }
                }
                InstalledMod {
                    name: m.as_ref().map(|m| m.name.clone()).unwrap_or_else(|| folder.clone()),
                    enabled: enabled_in_file(&path_string(&path)),
                    manifest: m,
                    cheats,
                    folder,
                }
            })
            .collect()
    }

    /// `staged` doit être un enfant direct de `staging_dir()` (nom simple, aucun
    /// `..`) : on ne supprime jamais rien d'autre en cas d'échec.
    fn check_staged(&self, staged: &Path) -> Result<(), String> {
        let name = staged.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let plain = staged.components().all(|c| !matches!(c, Component::ParentDir | Component::CurDir));
        if !plain || staged.parent() != Some(self.staging_dir().as_path()) || name.is_empty() || invalid_folder(name) {
            return Err("Dossier de préparation hors du dossier d'EmuWorld : refusé".into());
        }
        Ok(())
    }

    /// Met en place un mod préparé. Un mod EmuWorld de même `mod_id` déjà
    /// présent est remplacé (l'ancien est remis si ça échoue) ; un dossier sans
    /// manifeste n'est jamais touché.
    pub fn install_from_staging(&self, tid: &str, staged: &Path, folder: &str) -> Result<PathBuf, String> {
        push_log("INFO", &format!("Mods Ryubing : installation de {} ({})", folder, tid));
        if let Err(e) = self.check_staged(staged) {
            push_log("ERROR", &format!("Mods Ryubing : installation de {} refusée : {}", folder, e));
            return Err(e);
        }
        let result = self.install_inner(tid, staged, folder);
        match &result {
            Ok(_) => push_log("INFO", &format!("Mods Ryubing : {} installé", folder)),
            Err(e) => {
                push_log("ERROR", &format!("Mods Ryubing : installation de {} échouée : {}", folder, e));
                // Le dossier de préparation ne sert plus (c'est un enfant direct, vérifié plus haut).
                let _ = fs::remove_dir_all(staged);
            }
        }
        result
    }

    fn install_inner(&self, tid: &str, staged: &Path, folder: &str) -> Result<PathBuf, String> {
        self.install_inner_with(tid, staged, folder, |a, b| fs::rename(a, b), |p| fs::remove_dir_all(p))
    }

    fn install_inner_with(
        &self,
        tid: &str,
        staged: &Path,
        folder: &str,
        rename: impl Fn(&Path, &Path) -> io::Result<()>,
        remove: impl Fn(&Path) -> io::Result<()>,
    ) -> Result<PathBuf, String> {
        if invalid_tid(tid) {
            return Err("Title ID invalide".into());
        }
        if invalid_folder(folder) {
            return Err(format!("Nom de dossier refusé : {folder}"));
        }
        let new_manifest = manifest::read(staged).ok_or("Le mod préparé n'a pas de manifeste EmuWorld")?;
        if !new_manifest.title_id.eq_ignore_ascii_case(tid) {
            return Err("Le mod préparé est pour un autre jeu".into());
        }
        let contents = self.contents_dir(tid);
        let target = contents.join(folder);
        let old = contents.join(format!("{folder}.old"));

        // Toutes les vérifications avant de toucher à quoi que ce soit.
        let target_manifest = if target.exists() {
            let pm = manifest::read(&target).ok_or_else(|| format!("Le dossier {folder} existe déjà et n'a pas été installé par EmuWorld"))?;
            if pm.mod_id != new_manifest.mod_id {
                return Err(format!("Le dossier {folder} appartient à un autre mod"));
            }
            Some(pm)
        } else {
            None
        };
        let old_manifest = if old.exists() {
            let om = manifest::read(&old).ok_or_else(|| format!("Un dossier {folder}.old qui n'est pas d'EmuWorld bloque la mise à jour"))?;
            if om.mod_id != new_manifest.mod_id {
                return Err(format!("Le dossier {folder}.old appartient à un autre mod"));
            }
            Some(om)
        } else {
            None
        };

        fs::create_dir_all(&contents).map_err(|e| format!("Dossier des mods non créé : {e}"))?;
        let previous = match (target_manifest, old_manifest) {
            (Some(pm), Some(_)) => {
                // Reste d'une mise à jour interrompue après coup : la cible est intacte.
                self.discard(&old, &rename, &remove).map_err(|e| format!("Ancien dossier {folder}.old : {e}"))?;
                Some(pm)
            }
            (Some(pm), None) => Some(pm),
            (None, Some(om)) => {
                // Arrêt entre les deux renommages : l'ancien mod est remis d'abord.
                push_log("WARN", &format!("Mods Ryubing : {folder} récupéré depuis {folder}.old"));
                rename(&old, &target).map_err(|e| format!("Ancien mod non remis en place : {e}"))?;
                Some(om)
            }
            (None, None) => None,
        };

        if previous.is_some() {
            rename(&target, &old).map_err(|e| format!("Ancien mod non mis de côté : {e}"))?;
        }
        if let Err(e) = rename(staged, &target) {
            if previous.is_some() {
                if let Err(back) = rename(&old, &target) {
                    push_log("ERROR", &format!("Mods Ryubing : ancien mod non remis en place ({back}), il reste dans {}", old.display()));
                }
            }
            return Err(format!("Installation impossible : {e}"));
        }

        if let Some(pm) = previous {
            // `mods.json` est indexé par chemin, inchangé : l'état enabled reste.
            // Les cheats cochés le restent, par nom : toutes les lignes du
            // nouveau mod portant ce nom (une par build) sont cochées.
            let carried = enabled_lines(&self.enabled_txt(tid)).and_then(|lines| {
                let ticked: Vec<&CheatEntry> = pm.cheats.iter().filter(|c| lines.contains(&c.enabled_line)).collect();
                let remove: Vec<String> = ticked.iter().map(|c| c.enabled_line.clone()).collect();
                let add: Vec<String> = new_manifest
                    .cheats
                    .iter()
                    .filter(|n| ticked.iter().any(|c| c.name == n.name))
                    .map(|n| n.enabled_line.clone())
                    .collect();
                self.set_cheat_lines(tid, &add, &remove)
            });
            if let Err(e) = carried {
                push_log("WARN", &format!("Mods Ryubing : cheats activés non reportés : {e}"));
            }
            // Jamais supprimé sur place : une copie restée dans les mods serait
            // chargée par Ryubing (active par défaut) et cachée par EmuWorld.
            if let Err(e) = self.discard(&old, &rename, &remove) {
                push_log("WARN", &format!("Mods Ryubing : {e} ; nouvel essai sur place"));
                if let Err(e) = remove(&old) {
                    push_log("ERROR", &format!("Mods Ryubing : {} non supprimé : {e}", old.display()));
                }
            }
        }
        Ok(target)
    }

    /// Désinstalle un mod EmuWorld : dossier, entrée `mods.json`, lignes de cheats.
    pub fn uninstall(&self, tid: &str, folder: &str) -> Result<(), String> {
        push_log("INFO", &format!("Mods Ryubing : désinstallation de {} ({})", folder, tid));
        let result = self.uninstall_inner(tid, folder);
        match &result {
            Ok(()) => push_log("INFO", &format!("Mods Ryubing : {} désinstallé", folder)),
            Err(e) => push_log("ERROR", &format!("Mods Ryubing : désinstallation de {} échouée : {}", folder, e)),
        }
        result
    }

    fn uninstall_inner(&self, tid: &str, folder: &str) -> Result<(), String> {
        if invalid_tid(tid) {
            return Err("Title ID invalide".into());
        }
        if invalid_folder(folder) {
            return Err(format!("Nom de dossier refusé : {folder}"));
        }
        let target = self.contents_dir(tid).join(folder);
        let m = manifest::read(&target).ok_or_else(|| format!("{folder} n'a pas été installé par EmuWorld : rien n'est supprimé"))?;
        // mods.json doit être lisible avant de toucher au dossier.
        read_json_file(&self.mods_json(tid)).map_err(|e| format!("mods.json inutilisable, rien n'est supprimé : {e}"))?;
        enabled_lines(&self.enabled_txt(tid)).map_err(|e| format!("enabled.txt illisible, rien n'est supprimé : {e}"))?;

        // Mise de côté atomique (même volume), puis suppression : un échec de
        // suppression ne laisse jamais un mod à moitié effacé dans Ryubing.
        let trash = self.trash_path()?;
        fs::rename(&target, &trash).map_err(|e| format!("Dossier non retiré : {e}"))?;

        let mut errors: Vec<String> = vec![];
        if let Err(e) = self.remove_mods_json_entry(tid, &target) {
            errors.push(format!("entrée de mods.json non retirée : {e}"));
        }
        let lines: Vec<String> = m.cheats.iter().map(|c| c.enabled_line.clone()).collect();
        if !lines.is_empty() {
            if let Err(e) = self.set_cheat_lines(tid, &[], &lines) {
                errors.push(format!("cheats non retirés : {e}"));
            }
        }
        if let Err(e) = fs::remove_dir_all(&trash) {
            errors.push(format!("dossier mis de côté non supprimé ({}) : {e}", trash.display()));
        }
        if errors.is_empty() { Ok(()) } else { Err(errors.join(" ; ")) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::manifest::{self, CheatEntry, Manifest};

    const TID: &str = "0100A5C00D162000";

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("emuworld_ryubing_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn ryu(tag: &str) -> (PathBuf, Ryubing) {
        let root = tmp(tag);
        let base = root.join("portable");
        std::fs::create_dir_all(&base).unwrap();
        (root, Ryubing { base })
    }

    fn manifest(mod_id: &str, version: &str, cheats: &[(&str, &str)]) -> Manifest {
        Manifest {
            source: "github".into(),
            mod_id: mod_id.into(),
            title_id: TID.into(),
            name: "30 FPS".into(),
            author: None,
            source_url: None,
            version: version.into(),
            file_id: None,
            file_name: None,
            file_uploaded_at: None,
            page_newest_uploaded_at: None,
            variant: None,
            cheats: cheats.iter().map(|(n, l)| CheatEntry { name: n.to_string(), enabled_line: l.to_string() }).collect(),
            installed_at: "2026-12-21T10:00:00Z".into(),
            files: vec![],
        }
    }

    fn stage(r: &Ryubing, name: &str, m: &Manifest, content: &str) -> PathBuf {
        let dir = r.staging_dir().join(name);
        std::fs::create_dir_all(dir.join("romfs")).unwrap();
        std::fs::write(dir.join("romfs").join("a.txt"), content).unwrap();
        manifest::write(&dir, m).unwrap();
        dir
    }

    fn json(p: &Path) -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    #[test]
    fn locate_prefers_portable_folder() {
        let root = tmp("locate_portable");
        let emus = root.join("emus");
        let exe_dir = emus.join("ryubing").join("ryujinx-1.3.3");
        std::fs::create_dir_all(exe_dir.join("portable")).unwrap();
        std::fs::write(exe_dir.join("Ryujinx.exe"), "x").unwrap();
        let appdata = root.join("appdata");
        let r = locate_in(&emus, "Ryujinx.exe", Some(&appdata)).unwrap();
        assert_eq!(r.base, exe_dir.join("portable"));
        // Without a portable folder: the user's config folder.
        std::fs::remove_dir_all(exe_dir.join("portable")).unwrap();
        let r = locate_in(&emus, "Ryujinx.exe", Some(&appdata)).unwrap();
        assert_eq!(r.base, appdata.join("Ryujinx"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn locate_none_when_not_installed() {
        let root = tmp("locate_none");
        assert!(locate_in(&root, "Ryujinx.exe", Some(&root.join("appdata"))).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn mods_json_path_has_ryubing_form() {
        let (root, r) = ryu("mods_json");
        let dir = r.contents_dir(TID).join("Mod [abcd1234]");
        std::fs::create_dir_all(&dir).unwrap();
        let file = r.mods_json(TID);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        // Real shape of Ryubing's file: snake_case keys.
        std::fs::write(&file, r#"{"mods":[{"name":"Tiers","path":"X:\\autre","enabled":true,"extra":1}],"other":5}"#).unwrap();
        r.set_mod_enabled(TID, &dir, "30 FPS", false).unwrap();
        let v = json(&file);
        assert!(v.get("Mods").is_none());
        let mods = v["mods"].as_array().unwrap();
        assert_eq!(mods.len(), 2);
        assert_eq!(mods[0]["path"], "X:\\autre");
        assert_eq!(mods[0]["extra"], 1);
        assert_eq!(v["other"], 5);
        let path = mods[1]["path"].as_str().unwrap();
        assert_eq!(path, dir.to_string_lossy());
        assert!(!path.starts_with(r"\\?\"));
        assert!(!path.ends_with('/') && !path.ends_with('\\'));
        assert_eq!(mods[1]["enabled"], false);
        assert_eq!(mods[1]["name"], "30 FPS");
        assert!(mods[1].get("Path").is_none());
        // Back on: same entry, not a second one.
        r.set_mod_enabled(TID, &dir, "30 FPS", true).unwrap();
        let v = json(&file);
        assert_eq!(v["mods"].as_array().unwrap().len(), 2);
        assert_eq!(v["mods"][1]["enabled"], true);
        // A game with no mods.json yet gets one.
        let other = r.contents_dir("0100000000000001").join("M");
        r.set_mod_enabled("0100000000000001", &other, "M", false).unwrap();
        assert_eq!(json(&r.mods_json("0100000000000001"))["mods"][0]["enabled"], false);
        // An unreadable mods.json is never overwritten.
        std::fs::write(&file, "{ pas du json").unwrap();
        assert!(r.set_mod_enabled(TID, &dir, "30 FPS", false).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ pas du json");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn installed_reads_enabled_state_from_ryubing() {
        let (root, r) = ryu("installed");
        let a = r.contents_dir(TID).join("A");
        let b = r.contents_dir(TID).join("B");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::create_dir_all(r.contents_dir(TID).join("cheats")).unwrap();
        // A stale `.old` that EmuWorld made is hidden; a hand-made one is listed.
        let stale = r.contents_dir(TID).join("Z.old");
        std::fs::create_dir_all(&stale).unwrap();
        manifest::write(&stale, &manifest("z", "v1", &[])).unwrap();
        std::fs::create_dir_all(r.contents_dir(TID).join("Mien.old")).unwrap();
        // Written by hand, as Ryubing does (BOM included).
        let file = r.mods_json(TID);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, format!("\u{feff}{{\"mods\":[{{\"name\":\"A\",\"path\":{},\"enabled\":false}}]}}", serde_json::to_string(&a.to_string_lossy()).unwrap())).unwrap();
        let list = r.installed(TID);
        let folders: Vec<&str> = list.iter().map(|m| m.folder.as_str()).collect();
        assert_eq!(folders, vec!["A", "B", "Mien.old"], "cheats and our own .old are not listed");
        assert!(!list[0].enabled);
        assert!(list[1].enabled, "absent from mods.json = enabled");
        assert!(list[1].manifest.is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn existing_uppercase_tid_folder_is_reused() {
        let (root, r) = ryu("upper");
        let upper = r.base.join("mods").join("contents").join(TID);
        std::fs::create_dir_all(upper.join("Existing")).unwrap();
        assert_eq!(r.contents_dir(TID), upper);
        assert_eq!(r.contents_dir(&TID.to_lowercase()), upper);
        let staged = stage(&r, "s", &manifest("id", "v1", &[]), "v1");
        let target = r.install_from_staging(&TID.to_lowercase(), &staged, "Mod").unwrap();
        assert_eq!(target, upper.join("Mod"));
        assert!(!r.base.join("mods").join("contents").join(TID.to_lowercase()).exists() || cfg!(windows));
        r.set_mod_enabled(TID, &target, "Mod", false).unwrap();
        let v = json(&r.mods_json(TID));
        assert_eq!(v["mods"][0]["path"], target.to_string_lossy().as_ref());
        assert!(v["mods"][0]["path"].as_str().unwrap().contains(TID));
        let list = r.installed(TID);
        assert_eq!(list.iter().map(|m| m.folder.as_str()).collect::<Vec<_>>(), vec!["Existing", "Mod"]);
        assert!(!list[1].enabled);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn mods_json_is_always_under_the_lowercase_tid() {
        let (root, r) = ryu("games_lower");
        std::fs::create_dir_all(r.base.join("games").join(TID)).unwrap();
        let expected = r.base.join("games").join(TID.to_lowercase()).join("mods.json");
        assert_eq!(r.mods_json(TID).to_string_lossy(), expected.to_string_lossy());
        assert_eq!(r.mods_json(&TID.to_lowercase()).to_string_lossy(), expected.to_string_lossy());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn invalid_folder_rejects_trailing_dot_or_space() {
        assert!(invalid_folder("Mod."));
        assert!(invalid_folder("Mod "));
        assert!(invalid_folder("cheats"));
        assert!(invalid_folder("Mod.old"));
        assert!(!invalid_folder("Mod [abcd1234]"));
    }

    #[test]
    fn unreadable_enabled_txt_is_never_wiped() {
        let (root, r) = ryu("enabled_err");
        let file = r.enabled_txt(TID);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, [0xffu8, 0xfe, 0x00, 0x41, 0xc3]).unwrap();
        assert!(r.set_cheat_lines(TID, &["A-<B Cheat>".into()], &[]).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), vec![0xffu8, 0xfe, 0x00, 0x41, 0xc3]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_must_be_a_direct_child_of_staging() {
        let (root, r) = ryu("escape");
        let system = r.base.join("system");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::write(system.join("prod.keys"), "keys").unwrap();
        manifest::write(&system, &manifest("id", "v1", &[])).unwrap();
        std::fs::create_dir_all(r.staging_dir()).unwrap();
        for bad in [r.staging_dir().join("..").join("system"), system.clone(), r.staging_dir().join("a").join("b"), r.staging_dir().join(".")] {
            assert!(r.install_from_staging(TID, &bad, "Mod").is_err(), "{}", bad.display());
        }
        assert_eq!(std::fs::read_to_string(system.join("prod.keys")).unwrap(), "keys");
        assert!(manifest::read(&system).is_some());
        // A staged manifest for another game is refused.
        let mut other = manifest("id", "v1", &[]);
        other.title_id = "0100000000000001".into();
        let staged = stage(&r, "s", &other, "x");
        assert!(r.install_from_staging(TID, &staged, "Mod").is_err());
        assert!(r.installed(TID).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn stale_old_is_recovered_or_removed_only_after_checks() {
        let (root, r) = ryu("stale_old");
        let folder = "Mod [abcd1234]";
        let old = r.contents_dir(TID).join(format!("{folder}.old"));
        let target = r.contents_dir(TID).join(folder);
        // Crash between the two renames: only `.old` is left. The update puts it back first.
        std::fs::create_dir_all(old.join("romfs")).unwrap();
        std::fs::write(old.join("romfs").join("a.txt"), "v1").unwrap();
        manifest::write(&old, &manifest("id", "v1", &[])).unwrap();
        let staged = stage(&r, "s1", &manifest("id", "v2", &[]), "v2");
        r.install_from_staging(TID, &staged, folder).unwrap();
        assert_eq!(manifest::read(&target).unwrap().version, "v2");
        assert!(!old.exists());
        // `.old` of another mod, target missing: nothing is deleted.
        r.uninstall(TID, folder).unwrap();
        std::fs::create_dir_all(&old).unwrap();
        manifest::write(&old, &manifest("autre", "v1", &[])).unwrap();
        let staged = stage(&r, "s2", &manifest("id", "v2", &[]), "v2");
        assert!(r.install_from_staging(TID, &staged, folder).is_err());
        assert!(manifest::read(&old).is_some() && !target.exists());
        // Failed check (staged not ours to install): a stale `.old` next to an intact target survives.
        let _ = std::fs::remove_dir_all(&old);
        let staged = stage(&r, "s3", &manifest("id", "v1", &[]), "v1");
        r.install_from_staging(TID, &staged, folder).unwrap();
        std::fs::create_dir_all(&old).unwrap();
        manifest::write(&old, &manifest("id", "v0", &[])).unwrap();
        let mut bad = manifest("id", "v2", &[]);
        bad.title_id = "0100000000000001".into();
        let staged = stage(&r, "s4", &bad, "v2");
        assert!(r.install_from_staging(TID, &staged, folder).is_err());
        assert!(old.exists(), "no check passed, nothing deleted");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rollback_puts_previous_mod_back_when_second_rename_fails() {
        let (root, r) = ryu("rollback");
        let folder = "Mod [abcd1234]";
        let first = stage(&r, "s1", &manifest("id", "v1", &[]), "v1");
        let target = r.install_from_staging(TID, &first, folder).unwrap();
        let second = stage(&r, "s2", &manifest("id", "v2", &[]), "v2");
        let calls = std::cell::Cell::new(0);
        let res = r.install_inner_with(TID, &second, folder, |a, b| {
            calls.set(calls.get() + 1);
            if calls.get() == 2 { Err(io::Error::other("disque plein")) } else { std::fs::rename(a, b) }
        }, |p| std::fs::remove_dir_all(p));
        assert!(res.is_err());
        assert_eq!(calls.get(), 3, "set aside, failed, rolled back");
        assert_eq!(std::fs::read_to_string(target.join("romfs").join("a.txt")).unwrap(), "v1");
        assert_eq!(manifest::read(&target).unwrap().version, "v1");
        assert!(!r.contents_dir(TID).join(format!("{folder}.old")).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn old_copy_that_cannot_be_deleted_never_stays_in_contents() {
        let (root, r) = ryu("old_locked");
        let folder = "Mod [abcd1234]";
        let old = r.contents_dir(TID).join(format!("{folder}.old"));
        let locked = |_: &Path| -> io::Result<()> { Err(io::Error::other("fichier verrouillé")) };
        let first = stage(&r, "s1", &manifest("id", "v1", &[]), "v1");
        let target = r.install_from_staging(TID, &first, folder).unwrap();

        // Mise à jour réussie, mais l'ancienne copie ne peut pas être supprimée
        // (antivirus, jeu ouvert) : elle quitte quand même `contents/<tid>`.
        let second = stage(&r, "s2", &manifest("id", "v2", &[]), "v2");
        r.install_inner_with(TID, &second, folder, |a, b| std::fs::rename(a, b), locked).unwrap();
        assert_eq!(manifest::read(&target).unwrap().version, "v2");
        assert!(!old.exists(), "Ryubing chargerait cette copie");
        let left: Vec<String> = std::fs::read_dir(r.contents_dir(TID)).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(!left.iter().any(|n| n.to_ascii_lowercase().ends_with(".old")), "{left:?}");
        let trash: Vec<String> = std::fs::read_dir(r.staging_dir()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(trash.len(), 1, "{trash:?}");
        assert!(trash[0].starts_with("uninstall-"), "{trash:?}");

        // Reste d'une mise à jour interrompue à côté d'une cible intacte : même chose.
        std::fs::create_dir_all(&old).unwrap();
        manifest::write(&old, &manifest("id", "v1", &[])).unwrap();
        let third = stage(&r, "s3", &manifest("id", "v3", &[]), "v3");
        r.install_inner_with(TID, &third, folder, |a, b| std::fs::rename(a, b), locked).unwrap();
        assert_eq!(manifest::read(&target).unwrap().version, "v3");
        assert!(!old.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn uninstall_is_refused_on_bad_mods_json_and_leaves_no_trash() {
        let (root, r) = ryu("uninstall");
        let staged = stage(&r, "s1", &manifest("id", "v1", &[]), "v1");
        let target = r.install_from_staging(TID, &staged, "Mod").unwrap();
        std::fs::write(r.mods_json(TID), "{ pas du json").unwrap_or_else(|_| {
            std::fs::create_dir_all(r.mods_json(TID).parent().unwrap()).unwrap();
            std::fs::write(r.mods_json(TID), "{ pas du json").unwrap();
        });
        assert!(r.uninstall(TID, "Mod").is_err());
        assert!(target.join("romfs").join("a.txt").exists(), "folder intact");
        assert_eq!(std::fs::read_to_string(r.mods_json(TID)).unwrap(), "{ pas du json");
        std::fs::remove_file(r.mods_json(TID)).unwrap();
        r.uninstall(TID, "Mod").unwrap();
        assert!(!target.exists());
        let trash: Vec<_> = std::fs::read_dir(r.staging_dir()).map(|d| d.flatten().count()).into_iter().collect();
        assert_eq!(trash, vec![0], "nothing left in staging");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cheat_lines_are_added_and_removed_without_touching_others() {
        let (root, r) = ryu("cheats");
        let file = r.enabled_txt(TID);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "AAAA-<Autre Cheat>\r\nBBBB-<Deux Cheat>\r\n").unwrap();
        r.set_cheat_lines(TID, &["CCCC-<Un Cheat>".into(), "AAAA-<Autre Cheat>".into()], &["BBBB-<Deux Cheat>".into()]).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines, vec!["AAAA-<Autre Cheat>", "CCCC-<Un Cheat>"]);
        // No file yet: created.
        r.set_cheat_lines("0100000000000001", &["X-<Y Cheat>".into()], &[]).unwrap();
        assert_eq!(std::fs::read_to_string(r.enabled_txt("0100000000000001")).unwrap().lines().collect::<Vec<_>>(), vec!["X-<Y Cheat>"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn hand_added_folder_is_listed_without_manifest_and_never_uninstalled() {
        let (root, r) = ryu("hand");
        let dir = r.contents_dir(TID).join("Mon mod");
        std::fs::create_dir_all(dir.join("romfs")).unwrap();
        std::fs::write(dir.join("romfs").join("a.txt"), "mine").unwrap();
        let list = r.installed(TID);
        assert_eq!(list.len(), 1);
        assert!(list[0].manifest.is_none());
        assert_eq!(list[0].name, "Mon mod");
        assert!(r.uninstall(TID, "Mon mod").is_err());
        assert_eq!(std::fs::read_to_string(dir.join("romfs").join("a.txt")).unwrap(), "mine");
        // Staging into a folder that is not ours is refused too.
        let staged = stage(&r, "s", &manifest("id", "v1", &[]), "new");
        assert!(r.install_from_staging(TID, &staged, "Mon mod").is_err());
        assert_eq!(std::fs::read_to_string(dir.join("romfs").join("a.txt")).unwrap(), "mine");
        assert!(!r.contents_dir(TID).join("Mon mod.old").exists());
        // Folder names that escape are refused.
        assert!(r.uninstall(TID, "..").is_err());
        assert!(r.uninstall(TID, "cheats").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn update_keeps_enabled_state_and_cheats() {
        let (root, r) = ryu("update");
        let folder = "30 FPS [abcd1234]";
        let first = stage(&r, "s1", &manifest("id", "v1", &[("30 FPS", "OLD-<30 FPS Cheat>"), ("Gone", "OLD-<Gone Cheat>"), ("Off", "OLD-<Off Cheat>")]), "v1");
        let target = r.install_from_staging(TID, &first, folder).unwrap();
        assert_eq!(target, r.contents_dir(TID).join(folder));
        assert!(!first.exists());
        r.set_mod_enabled(TID, &target, "30 FPS", false).unwrap();
        r.set_cheat_lines(TID, &["OLD-<30 FPS Cheat>".into(), "OLD-<Gone Cheat>".into(), "ZZZ-<Tiers Cheat>".into()], &[]).unwrap();

        let second = stage(&r, "s2", &manifest("id", "v2", &[("30 FPS", "NEW-<30 FPS Cheat>"), ("Off", "NEW-<Off Cheat>"), ("Added", "NEW-<Added Cheat>")]), "v2");
        r.install_from_staging(TID, &second, folder).unwrap();

        assert_eq!(std::fs::read_to_string(target.join("romfs").join("a.txt")).unwrap(), "v2");
        assert_eq!(manifest::read(&target).unwrap().version, "v2");
        assert!(!r.contents_dir(TID).join(format!("{folder}.old")).exists());
        let list = r.installed(TID);
        assert_eq!(list.len(), 1);
        assert!(!list[0].enabled, "still disabled");
        let states: Vec<(String, bool)> = list[0].cheats.iter().map(|c| (c.name.clone(), c.enabled)).collect();
        assert_eq!(states, vec![("30 FPS".into(), true), ("Off".into(), false), ("Added".into(), false)]);
        let lines = std::fs::read_to_string(r.enabled_txt(TID)).unwrap();
        let lines: Vec<&str> = lines.lines().collect();
        assert!(lines.contains(&"NEW-<30 FPS Cheat>") && lines.contains(&"ZZZ-<Tiers Cheat>"));
        assert!(!lines.iter().any(|l| l.starts_with("OLD-")));
        assert_eq!(json(&r.mods_json(TID))["mods"].as_array().unwrap().len(), 1);

        // Another mod with the same folder name is not an update.
        let other = stage(&r, "s3", &manifest("autre", "v1", &[]), "x");
        assert!(r.install_from_staging(TID, &other, folder).is_err());
        assert_eq!(manifest::read(&target).unwrap().mod_id, "id");

        // Uninstall removes the folder, its mods.json entry and its cheat lines only.
        r.uninstall(TID, folder).unwrap();
        assert!(!target.exists());
        assert!(json(&r.mods_json(TID))["mods"].as_array().unwrap().is_empty());
        let lines = std::fs::read_to_string(r.enabled_txt(TID)).unwrap();
        assert_eq!(lines.lines().collect::<Vec<_>>(), vec!["ZZZ-<Tiers Cheat>"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn failed_update_keeps_previous_mod_and_cleans_staging() {
        let (root, r) = ryu("failed");
        let folder = "Mod [abcd1234]";
        let first = stage(&r, "s1", &manifest("id", "v1", &[]), "v1");
        let target = r.install_from_staging(TID, &first, folder).unwrap();

        // Staged folder missing.
        assert!(r.install_from_staging(TID, &r.staging_dir().join("absent"), folder).is_err());
        // Staged folder without a manifest: refused, and cleaned up.
        let bad = r.staging_dir().join("bad");
        std::fs::create_dir_all(bad.join("romfs")).unwrap();
        assert!(r.install_from_staging(TID, &bad, folder).is_err());
        assert!(!bad.exists());

        assert_eq!(std::fs::read_to_string(target.join("romfs").join("a.txt")).unwrap(), "v1");
        assert_eq!(manifest::read(&target).unwrap().version, "v1");
        let leftovers: Vec<_> = std::fs::read_dir(r.contents_dir(TID)).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        assert_eq!(leftovers, vec![folder.to_string()]);

        // A stale `.old` that EmuWorld did not make blocks the update and is left alone.
        let old = r.contents_dir(TID).join(format!("{folder}.old"));
        std::fs::create_dir_all(&old).unwrap();
        let second = stage(&r, "s2", &manifest("id", "v2", &[]), "v2");
        assert!(r.install_from_staging(TID, &second, folder).is_err());
        assert_eq!(manifest::read(&target).unwrap().version, "v1");
        assert!(old.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn folder_names_are_safe() {
        let n = folder_name("A<b>:c/d\\e|f?g*\"h. ", "id");
        assert!(n.starts_with("A_b__c_d_e_f_g__h ["), "{n}");
        assert!(n.ends_with(']'));
        let suffix = &n[n.rfind('[').unwrap()..];
        assert_eq!(suffix.len(), 10);
        assert_eq!(folder_name("x", "id"), folder_name("x", "id"));
        assert_ne!(folder_name("x", "id"), folder_name("x", "id2"));
        let long = folder_name(&"é".repeat(100), "id");
        assert_eq!(long.chars().count(), 48 + 11);
        assert!(folder_name("", "id").starts_with('['));
        assert!(!folder_name("...", "id").contains(".."));
        assert!(!folder_name("a\u{7}b", "id").contains('\u{7}'));
    }
}
