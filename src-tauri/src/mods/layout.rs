//! Repérage des « racines » de mod dans une archive déjà extraite.
//!
//! Une racine est un dossier qui contient `romfs/`, `exefs/` ou `cheats/`
//! (casse ignorée). Seuls ces trois dossiers sont du payload pour Ryubing :
//! `romfslite/` et `romfs_ext/` (propres à Lichii) ne sont pas chargés.
//! Le nombre de racines trouvées est le vrai signal « plusieurs variantes ».
// Les tâches suivantes (installation) consomment ces éléments.
#![allow(dead_code)]

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::push_log;

const PAYLOAD: [&str; 3] = ["romfs", "exefs", "cheats"];
const MAX_DEPTH: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModRoot {
    /// Chemin relatif (séparateur `/`) affiché au joueur ; `"."` = racine de l'archive.
    pub name: String,
    /// Dossier contenant les dossiers de payload.
    pub path: PathBuf,
}

fn is_payload(name: &str) -> bool {
    PAYLOAD.iter().any(|p| p.eq_ignore_ascii_case(name))
}

fn is_title_id(s: &str) -> bool {
    s.len() == 16 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// Sous-dossiers réels (jamais un lien symbolique) : (nom, chemin).
fn subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<(String, PathBuf)> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    v.sort();
    v
}

fn rel_name(extracted: &Path, dir: &Path) -> String {
    let rel = dir.strip_prefix(extracted).unwrap_or(dir);
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    if parts.is_empty() { ".".to_string() } else { parts.join("/") }
}

/// Si `dir` est `…/[atmosphere/]contents/<TID>`, renvoie (TID, dossier au-dessus
/// d'`atmosphere`, ou de `contents` s'il n'y a pas d'`atmosphere`).
fn contents_wrapper(extracted: &Path, dir: &Path) -> Option<(String, PathBuf)> {
    let tid = dir.file_name()?.to_string_lossy().into_owned();
    if !is_title_id(&tid) {
        return None;
    }
    let contents = dir.parent()?;
    if !contents.file_name()?.to_string_lossy().eq_ignore_ascii_case("contents") {
        return None;
    }
    let above = contents.parent()?;
    if above != extracted
        && above.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("atmosphere")).unwrap_or(false)
    {
        return Some((tid, above.parent()?.to_path_buf()));
    }
    Some((tid, above.to_path_buf()))
}

fn walk(extracted: &Path, dir: &Path, depth: usize, found: &mut Vec<ModRoot>, other_title: &mut bool, title_id: &str) {
    let subs = subdirs(dir);
    if subs.iter().any(|(n, _)| is_payload(n)) {
        match contents_wrapper(extracted, dir) {
            Some((tid, outer)) if tid.eq_ignore_ascii_case(title_id) => {
                found.push(ModRoot { name: rel_name(extracted, &outer), path: dir.to_path_buf() })
            }
            Some(_) => *other_title = true,
            None => found.push(ModRoot { name: rel_name(extracted, dir), path: dir.to_path_buf() }),
        }
        return; // jamais de racine dans le payload d'une racine
    }
    if depth >= MAX_DEPTH {
        return;
    }
    for (_, p) in subs {
        walk(extracted, &p, depth + 1, found, other_title, title_id);
    }
}

/// Trouve les racines de mod de `extracted` pour le jeu `title_id` (triées par nom).
/// `Err` si l'archive ne contient que des `contents/<TID>` d'un autre jeu.
pub fn find_mod_roots(extracted: &Path, title_id: &str) -> Result<Vec<ModRoot>, String> {
    let mut found = Vec::new();
    let mut other = false;
    walk(extracted, extracted, 0, &mut found, &mut other, title_id);
    if other {
        push_log("WARN", "Mods : archive pour un autre jeu");
        return Err("archive pour un autre jeu".to_string());
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found.dedup_by(|a, b| a.name == b.name);
    push_log("INFO", &format!("Mods : {} variante(s) trouvée(s)", found.len()));
    Ok(found)
}

fn copy_tree(src: &Path, dst: &Path, rel: &str, written: &mut Vec<String>) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for e in fs::read_dir(src)? {
        let e = e?;
        let ft = e.file_type()?;
        let name = e.file_name().to_string_lossy().into_owned();
        let rel_child = format!("{}/{}", rel, name);
        if ft.is_dir() {
            copy_tree(&e.path(), &dst.join(&name), &rel_child, written)?;
        } else if ft.is_file() {
            fs::copy(e.path(), dst.join(&name))?;
            written.push(rel_child);
        } // lien symbolique : ignoré, jamais suivi
    }
    Ok(())
}

/// Copie `romfs/`, `exefs/`, `cheats/` de `root` vers `dest` (noms en minuscules).
/// Rien d'autre n'est copié. Renvoie les chemins relatifs des fichiers écrits.
pub fn copy_payload(root: &Path, dest: &Path) -> io::Result<Vec<String>> {
    let mut written = Vec::new();
    for (name, path) in subdirs(root) {
        if is_payload(&name) {
            let lower = name.to_ascii_lowercase();
            copy_tree(&path, &dest.join(&lower), &lower, &mut written)?;
        }
    }
    written.sort();
    push_log("INFO", &format!("Mods : {} fichier(s) copié(s)", written.len()));
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TID: &str = "0100152000022000";

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("emuworld_modlayout_{}_{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn touch(root: &Path, rel: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"x").unwrap();
    }

    #[test]
    fn single_root_at_top() {
        let d = tmp("single");
        touch(&d, "romfs/a.bin");
        let r = find_mod_roots(&d, TID).unwrap();
        assert_eq!(r, vec![ModRoot { name: ".".into(), path: d.clone() }]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn layout_unwraps_outer_folder_and_atmosphere_tree() {
        let d = tmp("unwrap");
        touch(&d, "Pack/atmosphere/contents/0100152000022000/romfs/x");
        let r = find_mod_roots(&d, &TID.to_lowercase()).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].name, "Pack");
        assert_eq!(r[0].path, d.join("Pack/atmosphere/contents/0100152000022000"));
        // sans dossier extérieur : "."
        let d2 = tmp("unwrap2");
        touch(&d2, "atmosphere/contents/0100152000022000/exefs/main");
        assert_eq!(find_mod_roots(&d2, TID).unwrap()[0].name, ".");
        let _ = fs::remove_dir_all(&d);
        let _ = fs::remove_dir_all(&d2);
    }

    #[test]
    fn several_variants_are_listed() {
        let d = tmp("several");
        touch(&d, "60fps/exefs/main");
        touch(&d, "30fps/exefs/main");
        let r = find_mod_roots(&d, TID).unwrap();
        let names: Vec<&str> = r.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["30fps", "60fps"]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn payload_names_are_case_insensitive() {
        let d = tmp("case");
        touch(&d, "Mod/RomFS/sub/a.bin");
        touch(&d, "Mod/README.txt");
        let r = find_mod_roots(&d, TID).unwrap();
        assert_eq!(r.len(), 1);
        let out = tmp("case_out");
        let written = copy_payload(&r[0].path, &out).unwrap();
        assert_eq!(written, vec!["romfs/sub/a.bin".to_string()]);
        assert!(out.join("romfs/sub/a.bin").is_file());
        assert!(!out.join("README.txt").exists());
        let _ = fs::remove_dir_all(&d);
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn other_title_is_refused() {
        let d = tmp("other");
        touch(&d, "atmosphere/contents/0100000000001234/romfs/x");
        assert_eq!(find_mod_roots(&d, TID).unwrap_err(), "archive pour un autre jeu");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn mixed_titles_are_refused() {
        let d = tmp("mixed");
        touch(&d, "atmosphere/contents/0100152000022000/romfs/x");
        touch(&d, "Other/atmosphere/contents/0100000000001234/romfs/x");
        assert_eq!(find_mod_roots(&d, TID).unwrap_err(), "archive pour un autre jeu");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn no_payload_gives_empty_list() {
        let d = tmp("none");
        touch(&d, "README.txt");
        assert!(find_mod_roots(&d, TID).unwrap().is_empty());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn romfslite_is_not_a_payload() {
        let d = tmp("lite");
        touch(&d, "A/romfslite/x");
        touch(&d, "B/romfs_ext/x");
        assert!(find_mod_roots(&d, TID).unwrap().is_empty());
        let _ = fs::remove_dir_all(&d);
    }
}
