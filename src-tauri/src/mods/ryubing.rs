//! Ryubing : dossiers de mods, activation (`mods.json`), cheats, installation sûre.
//!
//! Seul module qui écrit dans les données de Ryubing, là où vivent les mods,
//! sauvegardes et clés du joueur : il ne touche jamais qu'à `contents_dir(tid)`,
//! `mods_json(tid)`, `enabled_txt(tid)` et `staging_dir()`, et jamais à un
//! dossier sans manifeste EmuWorld.
// Les tâches suivantes (commandes Tauri) consomment ces éléments.
#![allow(dead_code)]

use super::manifest::{self, Manifest};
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

fn path_string(p: &Path) -> String {
    p.to_string_lossy().to_string()
}

fn enabled_lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .map(|t| t.trim_start_matches('\u{feff}').lines().map(|l| l.trim_end().to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

impl Ryubing {
    pub fn contents_dir(&self, tid: &str) -> PathBuf {
        self.base.join("mods").join("contents").join(tid.to_lowercase())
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

    /// Active ou désactive un mod dans `mods.json`, en gardant les autres
    /// entrées et les champs inconnus. Un fichier illisible n'est jamais écrasé.
    pub fn set_mod_enabled(&self, tid: &str, mod_dir: &Path, name: &str, enabled: bool) -> io::Result<()> {
        if invalid_tid(tid) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Title ID invalide"));
        }
        push_log("INFO", &format!("Mods Ryubing : {} {} ({})", if enabled { "activation" } else { "désactivation" }, name, tid));
        let result = (|| {
            let file = self.mods_json(tid);
            let mut root = read_json_file(&file)?.unwrap_or_else(|| json!({ "Mods": [] }));
            let list = root
                .as_object_mut()
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "mods.json inattendu"))?
                .entry("Mods")
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "mods.json inattendu"))?;
            let path = path_string(mod_dir);
            match list.iter_mut().find(|e| e.get("Path").and_then(Value::as_str) == Some(path.as_str())) {
                Some(entry) => {
                    if let Some(obj) = entry.as_object_mut() {
                        obj.insert("Enabled".into(), json!(enabled));
                    }
                }
                None => list.push(json!({ "Name": name, "Path": path, "Enabled": enabled })),
            }
            if let Some(parent) = file.parent() {
                fs::create_dir_all(parent)?;
            }
            let text = serde_json::to_string_pretty(&root).map_err(io::Error::other)?;
            crate::atomic_file::write(&file, text.as_bytes())
        })();
        if let Err(e) = &result {
            push_log("ERROR", &format!("Mods Ryubing : mods.json non modifié : {e}"));
        }
        result
    }

    fn remove_mods_json_entry(&self, tid: &str, mod_dir: &Path) -> io::Result<()> {
        let file = self.mods_json(tid);
        let Some(mut root) = read_json_file(&file)? else { return Ok(()) };
        let path = path_string(mod_dir);
        let Some(list) = root.get_mut("Mods").and_then(Value::as_array_mut) else { return Ok(()) };
        let before = list.len();
        list.retain(|e| e.get("Path").and_then(Value::as_str) != Some(path.as_str()));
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
            let mut lines = enabled_lines(&file);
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
        if let Err(e) = &result {
            push_log("ERROR", &format!("Mods Ryubing : enabled.txt non modifié : {e}"));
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
            .filter(|n| !n.eq_ignore_ascii_case("cheats") && !n.to_ascii_lowercase().ends_with(".old"))
            .collect();
        names.sort();
        let mods_json = read_json_file(&self.mods_json(tid)).ok().flatten();
        let enabled_in_file = |path: &str| -> bool {
            mods_json
                .as_ref()
                .and_then(|v| v.get("Mods"))
                .and_then(Value::as_array)
                .and_then(|l| l.iter().find(|e| e.get("Path").and_then(Value::as_str) == Some(path)))
                .and_then(|e| e.get("Enabled"))
                .and_then(Value::as_bool)
                .unwrap_or(true)
        };
        let lines = enabled_lines(&self.enabled_txt(tid));
        names
            .into_iter()
            .map(|folder| {
                let path = dir.join(&folder);
                let m = manifest::read(&path);
                let cheats = m
                    .as_ref()
                    .map(|m| m.cheats.iter().map(|c| CheatState { name: c.name.clone(), enabled: lines.contains(&c.enabled_line) }).collect())
                    .unwrap_or_default();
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

    /// Met en place un mod préparé. Un mod EmuWorld de même `mod_id` déjà
    /// présent est remplacé (l'ancien est remis si ça échoue) ; un dossier sans
    /// manifeste n'est jamais touché.
    pub fn install_from_staging(&self, tid: &str, staged: &Path, folder: &str) -> Result<PathBuf, String> {
        push_log("INFO", &format!("Mods Ryubing : installation de {} ({})", folder, tid));
        let result = self.install_inner(tid, staged, folder);
        match &result {
            Ok(_) => push_log("INFO", &format!("Mods Ryubing : {} installé", folder)),
            Err(e) => {
                push_log("ERROR", &format!("Mods Ryubing : installation de {} échouée : {}", folder, e));
                // Le dossier de préparation ne sert plus ; on ne supprime que le nôtre.
                if staged.starts_with(self.staging_dir()) && staged != self.staging_dir() {
                    let _ = fs::remove_dir_all(staged);
                }
            }
        }
        result
    }

    fn install_inner(&self, tid: &str, staged: &Path, folder: &str) -> Result<PathBuf, String> {
        if invalid_tid(tid) {
            return Err("Title ID invalide".into());
        }
        if invalid_folder(folder) {
            return Err(format!("Nom de dossier refusé : {folder}"));
        }
        let new_manifest = manifest::read(staged).ok_or("Le mod préparé n'a pas de manifeste EmuWorld")?;
        let contents = self.contents_dir(tid);
        let target = contents.join(folder);
        let old = contents.join(format!("{folder}.old"));

        // Reste d'une installation interrompue : retiré seulement s'il est à nous.
        if old.exists() {
            if manifest::read(&old).is_none() {
                return Err(format!("Un dossier {folder}.old qui n'est pas d'EmuWorld bloque la mise à jour"));
            }
            fs::remove_dir_all(&old).map_err(|e| format!("Ancien dossier {folder}.old non supprimé : {e}"))?;
        }
        let previous = if target.exists() {
            let pm = manifest::read(&target).ok_or_else(|| format!("Le dossier {folder} existe déjà et n'a pas été installé par EmuWorld"))?;
            if pm.mod_id != new_manifest.mod_id {
                return Err(format!("Le dossier {folder} appartient à un autre mod"));
            }
            Some(pm)
        } else {
            None
        };

        fs::create_dir_all(&contents).map_err(|e| format!("Dossier des mods non créé : {e}"))?;
        if previous.is_some() {
            fs::rename(&target, &old).map_err(|e| format!("Ancien mod non mis de côté : {e}"))?;
        }
        if let Err(e) = fs::rename(staged, &target) {
            if previous.is_some() {
                if let Err(back) = fs::rename(&old, &target) {
                    push_log("ERROR", &format!("Mods Ryubing : ancien mod non remis en place ({back}), il reste dans {}", old.display()));
                }
            }
            return Err(format!("Installation impossible : {e}"));
        }

        if let Some(pm) = previous {
            // `mods.json` est indexé par chemin, inchangé : l'état Enabled reste.
            // Les cheats cochés le restent si le nouveau mod les propose encore.
            let lines = enabled_lines(&self.enabled_txt(tid));
            let mut add = vec![];
            let mut remove = vec![];
            for c in pm.cheats.iter().filter(|c| lines.contains(&c.enabled_line)) {
                remove.push(c.enabled_line.clone());
                if let Some(n) = new_manifest.cheats.iter().find(|n| n.name == c.name) {
                    add.push(n.enabled_line.clone());
                }
            }
            if let Err(e) = self.set_cheat_lines(tid, &add, &remove) {
                push_log("WARN", &format!("Mods Ryubing : cheats activés non reportés : {e}"));
            }
            if let Err(e) = fs::remove_dir_all(&old) {
                push_log("WARN", &format!("Mods Ryubing : {} non supprimé : {e}", old.display()));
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
        fs::remove_dir_all(&target).map_err(|e| format!("Dossier non supprimé : {e}"))?;
        self.remove_mods_json_entry(tid, &target).map_err(|e| format!("Entrée de mods.json non retirée : {e}"))?;
        let lines: Vec<String> = m.cheats.iter().map(|c| c.enabled_line.clone()).collect();
        if !lines.is_empty() {
            self.set_cheat_lines(tid, &[], &lines).map_err(|e| format!("Cheats non retirés : {e}"))?;
        }
        Ok(())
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
        std::fs::write(&file, r#"{"Mods":[{"Name":"Tiers","Path":"X:\\autre","Enabled":true,"Extra":1}],"Other":5}"#).unwrap();
        r.set_mod_enabled(TID, &dir, "30 FPS", false).unwrap();
        let v = json(&file);
        let mods = v["Mods"].as_array().unwrap();
        assert_eq!(mods.len(), 2);
        assert_eq!(mods[0]["Path"], "X:\\autre");
        assert_eq!(mods[0]["Extra"], 1);
        assert_eq!(v["Other"], 5);
        let path = mods[1]["Path"].as_str().unwrap();
        assert_eq!(path, dir.to_string_lossy());
        assert!(!path.starts_with(r"\\?\"));
        assert!(!path.ends_with('/') && !path.ends_with('\\'));
        assert_eq!(mods[1]["Enabled"], false);
        assert_eq!(mods[1]["Name"], "30 FPS");
        // Back on: same entry, not a second one.
        r.set_mod_enabled(TID, &dir, "30 FPS", true).unwrap();
        let v = json(&file);
        assert_eq!(v["Mods"].as_array().unwrap().len(), 2);
        assert_eq!(v["Mods"][1]["Enabled"], true);
        // A game with no mods.json yet gets one.
        let other = r.contents_dir("0100000000000001").join("M");
        r.set_mod_enabled("0100000000000001", &other, "M", false).unwrap();
        assert_eq!(json(&r.mods_json("0100000000000001"))["Mods"][0]["Enabled"], false);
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
        // Written by hand, as Ryubing does (BOM included).
        let file = r.mods_json(TID);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, format!("\u{feff}{{\"Mods\":[{{\"Name\":\"A\",\"Path\":{},\"Enabled\":false}}]}}", serde_json::to_string(&a.to_string_lossy()).unwrap())).unwrap();
        let list = r.installed(TID);
        assert_eq!(list.len(), 2, "the cheats folder is not a mod");
        assert_eq!(list[0].folder, "A");
        assert!(!list[0].enabled);
        assert_eq!(list[1].folder, "B");
        assert!(list[1].enabled, "absent from mods.json = enabled");
        assert!(list[1].manifest.is_none());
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
        assert_eq!(json(&r.mods_json(TID))["Mods"].as_array().unwrap().len(), 1);

        // Another mod with the same folder name is not an update.
        let other = stage(&r, "s3", &manifest("autre", "v1", &[]), "x");
        assert!(r.install_from_staging(TID, &other, folder).is_err());
        assert_eq!(manifest::read(&target).unwrap().mod_id, "id");

        // Uninstall removes the folder, its mods.json entry and its cheat lines only.
        r.uninstall(TID, folder).unwrap();
        assert!(!target.exists());
        assert!(json(&r.mods_json(TID))["Mods"].as_array().unwrap().is_empty());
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
