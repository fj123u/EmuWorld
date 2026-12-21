//! Extraction d'archives de mods (ZIP, 7z, RAR) téléchargées depuis Internet.
//!
//! Frontière de sécurité : une archive est refusée **entière** (et `dest`
//! est vidé) si elle contient un chemin absolu, une lettre de lecteur, `..`,
//! un lien symbolique, un doublon de chemin (casse ignorée), une entrée
//! chiffrée, si elle est en plusieurs volumes ou si une limite est dépassée.
//! Une pré-passe liste toutes les entrées et applique les refus avant le
//! moindre octet écrit ; les octets décompressés sont comptés à l'écriture.
// Les tâches suivantes (installation) consomment ces éléments.
#![allow(dead_code)]

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::Path;

use crate::{archive_entry_path, push_log};

pub struct Limits {
    pub max_compressed: u64,
    pub max_expanded: u64,
    pub max_entries: usize,
}

pub const LIMITS: Limits = Limits {
    max_compressed: 64 * 1024 * 1024,
    max_expanded: 256 * 1024 * 1024,
    max_entries: 4096,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    SevenZ,
    Rar,
}

/// Format deviné d'après les octets magiques (jamais d'après l'extension).
pub fn sniff(path: &Path) -> Option<Format> {
    let mut head = [0u8; 8];
    let mut f = fs::File::open(path).ok()?;
    let n = f.read(&mut head).ok()?;
    let head = &head[..n];
    if head.starts_with(b"PK\x03\x04") {
        Some(Format::Zip)
    } else if head.starts_with(b"7z\xBC\xAF\x27\x1C") {
        Some(Format::SevenZ)
    } else if head.starts_with(b"Rar!\x1A\x07") {
        Some(Format::Rar)
    } else {
        None
    }
}

/// Une entrée telle que la pré-passe la voit.
struct Meta {
    name: String,
    size: u64,
    is_dir: bool,
}

/// Refus communs à tous les formats, avant toute écriture.
fn validate(entries: &[Meta], dest: &Path, limits: &Limits) -> Result<(), String> {
    if entries.len() > limits.max_entries {
        return Err(format!("trop d'entrées ({} > {})", entries.len(), limits.max_entries));
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut total: u64 = 0;
    for e in entries {
        // `archive_entry_path` ignore les `/` de tête : l'absolu se refuse ici.
        if e.name.starts_with(['/', '\\']) {
            return Err(format!("chemin absolu : {:?}", e.name));
        }
        let path = archive_entry_path(dest, &e.name).ok_or_else(|| format!("chemin refusé : {:?}", e.name))?;
        if !e.is_dir {
            let rel = path.strip_prefix(dest).map_err(|_| format!("chemin refusé : {:?}", e.name))?;
            let key = rel.to_string_lossy().replace('\\', "/").to_lowercase();
            if !seen.insert(key) {
                return Err(format!("chemin en double (casse ignorée) : {:?}", e.name));
            }
        }
        total = total.saturating_add(e.size);
        if total > limits.max_expanded {
            return Err(format!("archive trop volumineuse décompressée (> {} octets)", limits.max_expanded));
        }
    }
    Ok(())
}

/// Écrit `reader` dans `path` sans dépasser `*budget` octets (mis à jour).
fn write_limited(reader: &mut dyn Read, path: &Path, budget: &mut u64) -> Result<u64, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut out = fs::File::create(path).map_err(|e| e.to_string())?;
    let written = std::io::copy(&mut reader.take(budget.saturating_add(1)), &mut out).map_err(|e| e.to_string())?;
    if written > *budget {
        return Err("archive trop volumineuse décompressée".to_string());
    }
    *budget -= written;
    Ok(written)
}

fn clear_dir(dest: &Path) {
    if let Ok(rd) = fs::read_dir(dest) {
        for entry in rd.flatten() {
            let p = entry.path();
            let removed = if p.is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) };
            if let Err(e) = removed {
                push_log("ERROR", &format!("Mods : impossible de nettoyer {} : {}", p.display(), e));
            }
        }
    }
}

/// Extrait `archive` dans `dest` ; renvoie le nombre d'octets écrits.
/// En cas d'échec ou de refus, `dest` est vidé.
pub fn extract_limited(archive: &Path, dest: &Path, limits: &Limits) -> Result<u64, String> {
    push_log("INFO", &format!("Mods : extraction de {}", archive.display()));
    // `dest` doit être neuf ou vide : sur échec on le vide, donc on ne touche
    // jamais à un dossier qui contenait déjà quelque chose.
    match fs::read_dir(dest).map(|mut rd| rd.next().is_some()) {
        Ok(true) => {
            let msg = format!("dossier de destination non vide : {}", dest.display());
            push_log("WARN", &format!("Mods : extraction refusée : {}", msg));
            return Err(msg);
        }
        Ok(false) => {}
        Err(_) if !dest.exists() => {}
        Err(e) => return Err(e.to_string()),
    }
    let result = run(archive, dest, limits);
    match &result {
        Ok(n) => push_log("INFO", &format!("Mods : archive extraite ({} octets)", n)),
        Err(e) => {
            clear_dir(dest);
            push_log("WARN", &format!("Mods : archive refusée ou extraction échouée : {}", e));
        }
    }
    result
}

fn run(archive: &Path, dest: &Path, limits: &Limits) -> Result<u64, String> {
    let len = fs::metadata(archive).map_err(|e| e.to_string())?.len();
    if len > limits.max_compressed {
        return Err(format!("archive trop volumineuse ({} > {} octets)", len, limits.max_compressed));
    }
    let format = sniff(archive).ok_or_else(|| "format d'archive non reconnu".to_string())?;
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    match format {
        Format::Zip => extract_zip(archive, dest, limits),
        Format::SevenZ => extract_7z(archive, dest, limits),
        Format::Rar => extract_rar(archive, dest, limits),
    }
}

fn extract_zip(archive: &Path, dest: &Path, limits: &Limits) -> Result<u64, String> {
    let file = fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut metas = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let e = zip.by_index_raw(i).map_err(|e| e.to_string())?;
        let name = e.name().map_err(|e| e.to_string())?.to_string();
        if e.encrypted() {
            return Err(format!("entrée chiffrée : {:?}", name));
        }
        if e.is_symlink() {
            return Err(format!("lien symbolique : {:?}", name));
        }
        if e.enclosed_name().is_none() {
            return Err(format!("chemin refusé : {:?}", name));
        }
        metas.push(Meta { name, size: e.size(), is_dir: e.is_dir() });
    }
    validate(&metas, dest, limits)?;

    let mut budget = limits.max_expanded;
    let mut total = 0;
    for (i, meta) in metas.iter().enumerate() {
        let path = archive_entry_path(dest, &meta.name).ok_or("chemin refusé")?;
        if meta.is_dir {
            fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            continue;
        }
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        total += write_limited(&mut entry, &path, &mut budget)?;
    }
    Ok(total)
}

/// Refus propres à une entrée 7z (None = acceptable).
fn sevenz_refusal(name: &str, is_anti_item: bool, windows_attributes: u32) -> Option<String> {
    // Un anti-item (suppression) est quand même passé au callback d'extraction
    // et créerait/tronquerait un fichier : l'archive entière est refusée.
    if is_anti_item {
        return Some(format!("entrée anti-item : {:?}", name));
    }
    // 0x400 = FILE_ATTRIBUTE_REPARSE_POINT (lien symbolique / jonction)
    if windows_attributes & 0x400 != 0 {
        return Some(format!("point de reparse : {:?}", name));
    }
    None
}

/// Refus propres à une entrée RAR (None = acceptable).
fn rar_refusal(name: &str, is_split: bool, is_encrypted: bool, file_attr: u32) -> Option<String> {
    if is_split {
        return Some("archive en plusieurs volumes".to_string());
    }
    if is_encrypted {
        return Some(format!("entrée chiffrée : {:?}", name));
    }
    // Hôte Unix : file_attr = mode complet ; 0o120000 = lien symbolique.
    if file_attr & 0o170000 == 0o120000 {
        return Some(format!("lien symbolique : {:?}", name));
    }
    // Hôte Windows : FILE_ATTRIBUTE_REPARSE_POINT (lien symbolique / jonction).
    if file_attr & 0x400 != 0 {
        return Some(format!("point de reparse : {:?}", name));
    }
    None
}

fn extract_7z(archive: &Path, dest: &Path, limits: &Limits) -> Result<u64, String> {
    let listing = sevenz_rust::Archive::open(archive).map_err(|e| e.to_string())?;
    let mut metas = Vec::new();
    for e in &listing.files {
        if e.name().is_empty() {
            continue; // racine implicite (sevenz-rust l'écrit comme anti-item) ; le callback l'ignore
        }
        if let Some(why) = sevenz_refusal(e.name(), e.is_anti_item(), e.windows_attributes()) {
            return Err(why);
        }
        metas.push(Meta { name: e.name().to_string(), size: e.size(), is_dir: e.is_directory() });
    }
    validate(&metas, dest, limits)?;

    let mut budget = limits.max_expanded;
    let mut total = 0u64;
    sevenz_rust::decompress_file_with_extract_fn(archive, dest, |entry, reader, _| {
        if entry.name().is_empty() {
            return Ok(true); // racine implicite
        }
        let path = archive_entry_path(dest, entry.name())
            .ok_or_else(|| sevenz_rust::Error::other(format!("chemin refusé : {:?}", entry.name())))?;
        if entry.is_directory() {
            fs::create_dir_all(&path).map_err(sevenz_rust::Error::io)?;
        } else {
            total += write_limited(reader, &path, &mut budget).map_err(sevenz_rust::Error::other)?;
        }
        Ok(true)
    })
    .map_err(|e| e.to_string())?;
    Ok(total)
}

fn extract_rar(archive: &Path, dest: &Path, limits: &Limits) -> Result<u64, String> {
    let mut metas = Vec::new();
    let listing = unrar::Archive::new(archive).open_for_listing().map_err(|e| e.to_string())?;
    for header in listing {
        let h = header.map_err(|e| e.to_string())?;
        let name = h.filename.to_string_lossy().to_string();
        if let Some(why) = rar_refusal(&name, h.is_split(), h.is_encrypted(), h.file_attr) {
            return Err(why);
        }
        metas.push(Meta { name, size: h.unpacked_size, is_dir: h.is_directory() });
    }
    validate(&metas, dest, limits)?;

    let mut budget = limits.max_expanded;
    let mut total = 0u64;
    let mut open = unrar::Archive::new(archive).open_for_processing().map_err(|e| e.to_string())?;
    while let Some(header) = open.read_header().map_err(|e| e.to_string())? {
        let name = header.entry().filename.to_string_lossy().to_string();
        let path = archive_entry_path(dest, &name).ok_or_else(|| format!("chemin refusé : {:?}", name))?;
        if header.entry().is_directory() {
            fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            open = header.skip().map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        open = header.extract_to(&path).map_err(|e| e.to_string())?;
        let written = fs::metadata(&path).map_err(|e| e.to_string())?.len();
        if written > budget {
            return Err("archive trop volumineuse décompressée".to_string());
        }
        budget -= written;
        total += written;
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;

    fn tmp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("emuworld_modarch_{}_{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    /// Crée un ZIP ; chaque entrée = (nom, contenu, mode unix optionnel).
    fn make_zip(path: &Path, entries: &[(&str, &[u8], Option<u32>)]) {
        let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, data, mode) in entries {
            let opts = zip::write::SimpleFileOptions::default();
            if mode.is_some() {
                // mode `0o120777` : le contenu est la cible du lien
                w.add_symlink(*name, std::str::from_utf8(data).unwrap(), opts).unwrap();
                continue;
            }
            w.start_file(*name, opts).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();
    }

    fn is_empty(dir: &Path) -> bool {
        fs::read_dir(dir).map(|mut r| r.next().is_none()).unwrap_or(true)
    }

    fn big() -> Limits {
        Limits { max_compressed: 1 << 20, max_expanded: 1 << 20, max_entries: 100 }
    }

    #[test]
    fn zip_extracts_inside_dest() {
        let root = tmp("zip_ok");
        let ar = root.join("m.zip");
        make_zip(&ar, &[("Mod/romfs/a.txt", b"hello", None)]);
        let dest = root.join("out");
        let n = extract_limited(&ar, &dest, &LIMITS).unwrap();
        assert_eq!(n, 5);
        assert_eq!(fs::read_to_string(dest.join("Mod/romfs/a.txt")).unwrap(), "hello");
    }

    #[test]
    fn rar_fixture_extracts() {
        let root = tmp("rar_ok");
        let ar = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mods/testdata/hello.rar");
        assert_eq!(sniff(&ar), Some(Format::Rar));
        let dest = root.join("out");
        extract_limited(&ar, &dest, &LIMITS).unwrap();
        assert_eq!(fs::read_to_string(dest.join("Mod/romfs/a.txt")).unwrap(), "hello");
    }

    #[test]
    fn sevenz_extracts_inside_dest() {
        let root = tmp("7z_ok");
        let ar = root.join("m.7z");
        make_7z(&ar, &[("Mod/romfs/a.txt", b"hello", false)]);
        let dest = root.join("out");
        assert_eq!(extract_limited(&ar, &dest, &LIMITS).unwrap(), 5);
        assert_eq!(fs::read_to_string(dest.join("Mod/romfs/a.txt")).unwrap(), "hello");
    }

    #[test]
    fn refuses_parent_dir_entry() {
        let root = tmp("parent");
        let ar = root.join("m.zip");
        make_zip(&ar, &[("ok.txt", b"x", None), ("../evil.txt", b"x", None)]);
        let dest = root.join("out");
        assert!(extract_limited(&ar, &dest, &LIMITS).is_err());
        assert!(!root.join("evil.txt").exists());
        assert!(is_empty(&dest));
    }

    #[test]
    fn refuses_absolute_and_drive_paths() {
        for (tag, bad) in [("abs", "/abs.txt"), ("drive", "C:/x.txt")] {
            let root = tmp(tag);
            let ar = root.join("m.zip");
            make_zip(&ar, &[("ok.txt", b"x", None), (bad, b"x", None)]);
            let dest = root.join("out");
            assert!(extract_limited(&ar, &dest, &LIMITS).is_err(), "{bad}");
            assert!(is_empty(&dest), "{bad}");
        }
    }

    #[test]
    fn refuses_case_duplicates() {
        let root = tmp("dups");
        let ar = root.join("m.zip");
        make_zip(&ar, &[("a/B.txt", b"1", None), ("a/b.txt", b"2", None)]);
        let dest = root.join("out");
        assert!(extract_limited(&ar, &dest, &LIMITS).is_err());
        assert!(is_empty(&dest));
    }

    #[test]
    fn refuses_symlink_entry() {
        let root = tmp("symlink");
        let ar = root.join("m.zip");
        make_zip(&ar, &[("ok.txt", b"x", None), ("link", b"/etc/passwd", Some(0o120777))]);
        let dest = root.join("out");
        assert!(extract_limited(&ar, &dest, &LIMITS).is_err());
        assert!(is_empty(&dest));
    }

    #[test]
    fn refuses_too_many_entries() {
        let root = tmp("many");
        let ar = root.join("m.zip");
        make_zip(&ar, &[("a", b"1", None), ("b", b"1", None), ("c", b"1", None)]);
        let dest = root.join("out");
        let limits = Limits { max_entries: 2, ..big() };
        assert!(extract_limited(&ar, &dest, &limits).is_err());
        assert!(is_empty(&dest));
    }

    #[test]
    fn refuses_expanded_overflow() {
        let root = tmp("expanded");
        let ar = root.join("m.zip");
        make_zip(&ar, &[("a.txt", &[b'x'; 11], None)]);
        let dest = root.join("out");
        let limits = Limits { max_expanded: 10, ..big() };
        assert!(extract_limited(&ar, &dest, &limits).is_err());
        assert!(is_empty(&dest));
    }

    #[test]
    fn write_limited_counts_bytes_really_written() {
        // La taille déclarée peut mentir : seul le compte réel fait foi.
        let root = tmp("budget");
        let mut budget = 10u64;
        let mut data: &[u8] = &[b'x'; 11];
        assert!(write_limited(&mut data, &root.join("f"), &mut budget).is_err());
    }

    #[test]
    fn refuses_compressed_overflow() {
        let root = tmp("compressed");
        let ar = root.join("m.zip");
        make_zip(&ar, &[("a.txt", &[b'x'; 5000], None)]);
        let dest = root.join("out");
        let limits = Limits { max_compressed: 10, ..big() };
        assert!(extract_limited(&ar, &dest, &limits).is_err());
        assert!(is_empty(&dest));
    }

    /// Construit un 7z à la main : (nom, contenu, vide-sans-flux).
    /// Piège de sevenz-rust 0.6 : son écrivain inverse le drapeau anti-item
    /// (`has_anti |= !is_anti`), donc une entrée vide non-anti est relue comme
    /// anti-item, et c'est ce qui sert ici à fabriquer un vrai anti-item.
    fn make_7z(path: &Path, entries: &[(&str, &[u8], bool)]) {
        let mut w = sevenz_rust::SevenZWriter::create(path).unwrap();
        for (name, data, empty) in entries {
            let mut e = sevenz_rust::SevenZArchiveEntry::new();
            e.name = name.to_string();
            let reader = if *empty { None } else { Some(std::io::Cursor::new(data.to_vec())) };
            w.push_archive_entry(e, reader).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn sevenz_refuses_case_duplicates_and_parent_dir() {
        for (tag, entries) in [
            ("dup", vec![("a/B.txt", &b"1"[..], false), ("a/b.txt", &b"2"[..], false)]),
            ("parent", vec![("ok.txt", &b"1"[..], false), ("../evil.txt", &b"2"[..], false)]),
        ] {
            let root = tmp(&format!("7z_{tag}"));
            let ar = root.join("m.7z");
            make_7z(&ar, &entries);
            assert_eq!(sniff(&ar), Some(Format::SevenZ));
            let dest = root.join("out");
            assert!(extract_limited(&ar, &dest, &LIMITS).is_err(), "{tag}");
            assert!(is_empty(&dest), "{tag}");
            assert!(!root.join("evil.txt").exists());
        }
    }

    #[test]
    fn sevenz_refuses_anti_items() {
        let root = tmp("7z_anti");
        let ar = root.join("m.7z");
        make_7z(&ar, &[("real.txt", b"data", false), ("gone.txt", b"", true)]);
        let dest = root.join("out");
        assert!(extract_limited(&ar, &dest, &LIMITS).is_err());
        assert!(is_empty(&dest));
        assert!(sevenz_refusal("x", true, 0).is_some());
        assert!(sevenz_refusal("x", false, 0x400).is_some());
        assert!(sevenz_refusal("x", false, 0x20).is_none());
    }

    #[test]
    fn rar_refusal_rules() {
        assert!(rar_refusal("a", true, false, 0).is_some(), "split");
        assert!(rar_refusal("a", false, true, 0).is_some(), "encrypted");
        assert!(rar_refusal("a", false, false, 0o120777).is_some(), "unix symlink");
        assert!(rar_refusal("a", false, false, 0x400 | 0x20).is_some(), "windows reparse point");
        assert!(rar_refusal("a", false, false, 0o100644).is_none(), "unix regular file");
        assert!(rar_refusal("a", false, false, 0x20).is_none(), "windows archive attr");
    }

    #[test]
    fn mid_extraction_failure_empties_dest() {
        // Passe la pré-passe, échoue après avoir écrit `a` : `a/b.txt` ne peut
        // pas être créé sous un fichier.
        let root = tmp("midfail");
        let ar = root.join("m.zip");
        make_zip(&ar, &[("a", b"1", None), ("a/b.txt", b"2", None)]);
        let dest = root.join("out");
        assert!(extract_limited(&ar, &dest, &LIMITS).is_err());
        assert!(is_empty(&dest));
    }

    #[test]
    fn refuses_non_empty_dest_without_touching_it() {
        let root = tmp("nonempty");
        let ar = root.join("m.zip");
        make_zip(&ar, &[("a.txt", b"1", None)]);
        let dest = root.join("out");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("keep.txt"), "mine").unwrap();
        assert!(extract_limited(&ar, &dest, &LIMITS).is_err());
        assert_eq!(fs::read_to_string(dest.join("keep.txt")).unwrap(), "mine");
        assert!(!dest.join("a.txt").exists());
        // un dossier vide existant reste accepté
        let empty = root.join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert!(extract_limited(&ar, &empty, &LIMITS).is_ok());
    }

    #[test]
    fn sniff_by_magic_not_extension() {
        let root = tmp("sniff");
        let z = root.join("fake.rar");
        make_zip(&z, &[("a", b"1", None)]);
        assert_eq!(sniff(&z), Some(Format::Zip));
        let t = root.join("t.zip");
        fs::write(&t, "just text").unwrap();
        assert_eq!(sniff(&t), None);
    }
}
