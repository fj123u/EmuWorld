//! Title ID d'un jeu Switch : nom du fichier, ticket d'un .nsp, ou lien choisi par le joueur.
#![allow(dead_code)] // à retirer quand les commandes l'utilisent (Tâche 9)
use std::collections::HashMap;
use std::path::Path;
use std::fs::File;
use std::io::Read;

use crate::mods::catalog::is_valid_title_id;
use crate::{emuworld_base_dir, push_log};

const MAX_FILES: u32 = 1024;
const MAX_STRING_TABLE: u32 = 64 * 1024;

fn file_label(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Ramène un id de mise à jour (+0x800) ou de DLC (+0x1000+n) au jeu de base (ids de base alignés sur 0x2000).
/// Un id qui n'a pas 16 hexa est rendu tel quel.
pub(crate) fn to_base(id: &str) -> String {
    match (id.len() == 16).then(|| u64::from_str_radix(id, 16).ok()).flatten() {
        Some(v) => format!("{:016X}", v & 0xFFFF_FFFF_FFFF_E000),
        None => id.to_string(),
    }
}

/// Clé d'une ROM dans le fichier des liens : `\` → `/`, minuscules sous Windows.
pub(crate) fn link_key(path: &str) -> String {
    let p = path.replace('\\', "/");
    if cfg!(windows) { p.to_lowercase() } else { p }
}

/// Un Title ID de jeu Switch : 16 hexa, commence par « 01 ».
fn accept(id: &str) -> Option<String> {
    (is_valid_title_id(id) && id.starts_with("01")).then(|| id.to_uppercase())
}

/// Lit le Title ID dans le ticket (`<rightsId>.tik`) d'un .nsp (conteneur PFS0), sans rien déchiffrer.
/// Ne lit que l'en-tête et la table des noms. Une mise à jour (`…800`) est ramenée au jeu de base.
pub fn from_nsp(path: &Path) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let mut head = [0u8; 16];
    f.read_exact(&mut head).ok()?;
    if &head[0..4] != b"PFS0" {
        return None;
    }
    let count = u32::from_le_bytes(head[4..8].try_into().ok()?);
    let strings_len = u32::from_le_bytes(head[8..12].try_into().ok()?);
    if count == 0 || count > MAX_FILES || strings_len > MAX_STRING_TABLE {
        return None;
    }
    let mut entries = vec![0u8; count as usize * 0x18];
    f.read_exact(&mut entries).ok()?;
    let mut strings = vec![0u8; strings_len as usize];
    f.read_exact(&mut strings).ok()?;
    for e in entries.chunks_exact(0x18) {
        let off = u32::from_le_bytes(e[0x10..0x14].try_into().ok()?) as usize;
        if off >= strings.len() {
            continue;
        }
        let rest = &strings[off..];
        let end = rest.iter().position(|&b| b == 0)?;
        let name = std::str::from_utf8(&rest[..end]).ok()?;
        let lower = name.to_ascii_lowercase();
        if !lower.ends_with(".tik") || name.len() < 16 || !name.is_char_boundary(16) {
            continue;
        }
        let id = &name[..16];
        if !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        return Some(to_base(id));
    }
    None
}

/// Title ID d'une ROM : lien mémorisé, puis nom du fichier, puis liste connue, puis ticket du .nsp.
pub fn for_rom(path: &str, name: &str, links: &HashMap<String, String>) -> Option<String> {
    if let Some(id) = links.get(&link_key(path)).or_else(|| links.get(path)).and_then(|l| accept(l)) {
        push_log("INFO", &format!("Mods : Title ID {} repris du lien mémorisé pour {}", id, file_label(path)));
        return Some(id);
    }
    if let Some(id) = crate::extract_title_id(name).and_then(|i| accept(&to_base(&i))) {
        return Some(id);
    }
    if let Some(id) = crate::resolve_title_id(name).and_then(|i| accept(&to_base(&i))) {
        return Some(id);
    }
    let is_nsp = Path::new(path).extension().map(|e| e.eq_ignore_ascii_case("nsp")).unwrap_or(false);
    if is_nsp {
        if let Some(id) = from_nsp(Path::new(path)).and_then(|i| accept(&to_base(&i))) {
            push_log("INFO", &format!("Mods : Title ID {} lu dans le ticket de {}", id, file_label(path)));
            return Some(id);
        }
    }
    None
}

fn links_file() -> std::path::PathBuf {
    emuworld_base_dir().join("mods-title-links.json")
}

pub fn load_links() -> HashMap<String, String> {
    load_links_from(&links_file())
}

pub fn save_link(rom_path: &str, title_id: &str) -> Result<(), String> {
    let r = save_link_to(&links_file(), rom_path, title_id);
    match &r {
        Ok(()) => push_log("INFO", &format!("Mods : Title ID {} associé à {}", title_id.to_uppercase(), file_label(rom_path))),
        Err(e) => push_log("WARN", &format!("Mods : association Title ID impossible pour {} : {}", file_label(rom_path), e)),
    }
    r
}

/// Fichier absent, illisible ou mal formé → table vide.
pub(crate) fn load_links_from(file: &Path) -> HashMap<String, String> {
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub(crate) fn save_link_to(file: &Path, rom_path: &str, title_id: &str) -> Result<(), String> {
    let id = accept(title_id).ok_or_else(|| "Title ID invalide".to_string())?;
    if rom_path.is_empty() {
        return Err("chemin de ROM vide".into());
    }
    let mut links: HashMap<String, String> = match std::fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| "fichier des associations illisible, il n'est pas modifié".to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
        Err(e) => return Err(e.to_string()),
    };
    let key = link_key(rom_path);
    links.retain(|k, _| link_key(k) != key);
    links.insert(key, id);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_vec_pretty(&links).map_err(|e| e.to_string())?;
    crate::atomic_file::write(file, &json).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("emuworld-tid-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Construit un PFS0 avec les fichiers donnés (noms, contenu).
    fn pfs0(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut strings = Vec::new();
        let mut name_offs = Vec::new();
        for (n, _) in files {
            name_offs.push(strings.len() as u32);
            strings.extend_from_slice(n.as_bytes());
            strings.push(0);
        }
        let mut out = b"PFS0".to_vec();
        out.extend_from_slice(&(files.len() as u32).to_le_bytes());
        out.extend_from_slice(&(strings.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        let mut off = 0u64;
        for (i, (_, data)) in files.iter().enumerate() {
            out.extend_from_slice(&off.to_le_bytes());
            out.extend_from_slice(&(data.len() as u64).to_le_bytes());
            out.extend_from_slice(&name_offs[i].to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            off += data.len() as u64;
        }
        out.extend_from_slice(&strings);
        for (_, d) in files { out.extend_from_slice(d); }
        out
    }

    #[test]
    fn reads_title_id_from_nsp_ticket() {
        let d = tmp("tik");
        let f = d.join("game.nsp");
        std::fs::write(&f, pfs0(&[("a.nca", b"xx"), ("0100152000022000000000000000000a.tik", b"tik")])).unwrap();
        assert_eq!(from_nsp(&f).as_deref(), Some("0100152000022000"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn nsp_update_id_maps_to_base_game() {
        let d = tmp("upd");
        let f = d.join("upd.nsp");
        std::fs::write(&f, pfs0(&[("0100152000022800000000000000000a.tik", b"t")])).unwrap();
        assert_eq!(from_nsp(&f).as_deref(), Some("0100152000022000"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn nsp_without_ticket_gives_none() {
        let d = tmp("notik");
        let f = d.join("x.nsp");
        std::fs::write(&f, pfs0(&[("a.nca", b"xx"), ("b.cnmt.nca", b"y")])).unwrap();
        assert_eq!(from_nsp(&f), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn garbage_file_gives_none() {
        let d = tmp("garbage");
        let f = d.join("g.nsp");
        std::fs::write(&f, b"this is not a PFS0 container at all, just text").unwrap();
        assert_eq!(from_nsp(&f), None);
        // En-tête annonçant 10^6 fichiers.
        let mut big = b"PFS0".to_vec();
        big.extend_from_slice(&1_000_000u32.to_le_bytes());
        big.extend_from_slice(&16u32.to_le_bytes());
        big.extend_from_slice(&0u32.to_le_bytes());
        std::fs::write(&f, &big).unwrap();
        assert_eq!(from_nsp(&f), None);
        // Table de chaînes trop grande.
        let mut big = b"PFS0".to_vec();
        big.extend_from_slice(&1u32.to_le_bytes());
        big.extend_from_slice(&(1u32 << 30).to_le_bytes());
        big.extend_from_slice(&0u32.to_le_bytes());
        std::fs::write(&f, &big).unwrap();
        assert_eq!(from_nsp(&f), None);
        // Offset de nom hors de la table.
        let mut bad = pfs0(&[("0100152000022000000000000000000a.tik", b"t")]);
        bad[0x10 + 0x10..0x10 + 0x14].copy_from_slice(&9999u32.to_le_bytes());
        std::fs::write(&f, &bad).unwrap();
        assert_eq!(from_nsp(&f), None);
        // Fichier absent.
        assert_eq!(from_nsp(&d.join("nope.nsp")), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn file_name_wins_over_nsp() {
        let d = tmp("wins");
        let f = d.join("Game [0100ABF008968000].nsp");
        std::fs::write(&f, pfs0(&[("0100152000022000000000000000000a.tik", b"t")])).unwrap();
        let links = HashMap::new();
        let id = for_rom(f.to_str().unwrap(), "Game [0100ABF008968000].nsp", &links);
        assert_eq!(id.as_deref(), Some("0100ABF008968000"));
        // Sans ID dans le nom : l'NSP répond.
        let g = d.join("Mystery.nsp");
        std::fs::write(&g, pfs0(&[("0100152000022000000000000000000a.tik", b"t")])).unwrap();
        assert_eq!(for_rom(g.to_str().unwrap(), "Mystery.nsp", &links).as_deref(), Some("0100152000022000"));
        // Un id Wii U est rejeté.
        assert_eq!(for_rom("x.wua", "Game [00050000101C9400].wua", &links), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn to_base_maps_updates_and_dlc_to_base_game() {
        assert_eq!(to_base("0100152000022800"), "0100152000022000");
        assert_eq!(to_base("0100152000023001"), "0100152000022000");
        assert_eq!(to_base("0100152000022000"), "0100152000022000");
        assert_eq!(to_base("0100abf008968800"), "0100ABF008968000");
    }

    #[test]
    fn update_id_in_file_name_maps_to_base() {
        let links = HashMap::new();
        assert_eq!(
            for_rom("Game [0100152000022800].nsp", "Game [0100152000022800].nsp", &links).as_deref(),
            Some("0100152000022000")
        );
    }

    #[test]
    fn nsp_with_dlc_first_ticket_gives_base() {
        let d = tmp("dlc");
        let f = d.join("dlc.nsp");
        std::fs::write(&f, pfs0(&[("0100152000023001000000000000000a.tik", b"t")])).unwrap();
        assert_eq!(from_nsp(&f).as_deref(), Some("0100152000022000"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn remembered_link_beats_file_name() {
        let mut links = HashMap::new();
        links.insert(link_key("C:\\roms\\g.xci"), "0100AAAA00000000".to_string());
        assert_eq!(
            for_rom("C:\\roms\\g.xci", "Game [0100152000022000].xci", &links).as_deref(),
            Some("0100AAAA00000000")
        );
    }

    #[test]
    fn link_keys_ignore_path_spelling() {
        let d = tmp("spelling");
        let file = d.join("l.json");
        save_link_to(&file, "C:\\Roms\\Switch\\a.xci", "0100152000022000").unwrap();
        let links = load_links_from(&file);
        assert_eq!(links.len(), 1);
        assert_eq!(for_rom("C:/Roms/Switch/a.xci", "a.xci", &links).as_deref(), Some("0100152000022000"));
        if cfg!(windows) {
            assert_eq!(for_rom("c:\\roms\\switch\\A.XCI", "a.xci", &links).as_deref(), Some("0100152000022000"));
        }
        save_link_to(&file, "C:/Roms/Switch/a.xci", "0100ABF008968000").unwrap();
        assert_eq!(load_links_from(&file).len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn links_are_remembered_per_rom_path() {
        let d = tmp("links");
        let file = d.join("mods-title-links.json");
        assert!(load_links_from(&file).is_empty());
        save_link_to(&file, "C:\\roms\\a.xci", "0100152000022000").unwrap();
        save_link_to(&file, "C:\\roms\\b.xci", "0100abf008968000").unwrap();
        let links = load_links_from(&file);
        assert_eq!(links.get(&link_key("C:\\roms\\a.xci")).map(String::as_str), Some("0100152000022000"));
        assert_eq!(links.get(&link_key("C:\\roms\\b.xci")).map(String::as_str), Some("0100ABF008968000"));
        assert_eq!(for_rom("C:\\roms\\a.xci", "a.xci", &links).as_deref(), Some("0100152000022000"));
        // Id invalide refusé.
        assert!(save_link_to(&file, "C:\\roms\\c.xci", "nope").is_err());
        assert!(save_link_to(&file, "C:\\roms\\c.xci", "0005000010101010").is_err());
        // Fichier corrompu : chargé vide, jamais écrasé.
        std::fs::write(&file, b"{ not json").unwrap();
        assert!(load_links_from(&file).is_empty());
        assert!(save_link_to(&file, "C:\\roms\\d.xci", "0100152000022000").is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"{ not json");
        let _ = std::fs::remove_dir_all(&d);
    }
}
