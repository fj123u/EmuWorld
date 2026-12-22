//! Manifeste `.emuworld-mod.json` : reconnaît les mods installés par EmuWorld
//! (on ne touche jamais à un dossier sans manifeste), se souvient de ce qui a
//! été installé et détecte les mises à jour.

use super::catalog::{GbFile, GithubMeta, ModDetail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

pub const FILE: &str = ".emuworld-mod.json";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CheatEntry {
    pub name: String,
    pub enabled_line: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Manifest {
    /// "github" ou "gamebanana".
    pub source: String,
    pub mod_id: String,
    pub title_id: String,
    pub name: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub source_url: Option<String>,
    pub version: String,
    #[serde(default)]
    pub file_id: Option<u64>,
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub file_uploaded_at: Option<String>,
    /// GameBanana : date du fichier le plus récent de la fiche à l'installation.
    /// Un fichier plus récent que celle-ci donne le badge de mise à jour.
    #[serde(default)]
    pub page_newest_uploaded_at: Option<String>,
    #[serde(default)]
    pub variant: Option<String>,
    #[serde(default)]
    pub cheats: Vec<CheatEntry>,
    pub installed_at: String,
    #[serde(default)]
    pub files: Vec<String>,
}

/// Manifeste du dossier ; absent, illisible ou mal formé → `None`.
pub fn read(dir: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(dir.join(FILE)).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

/// Écrit dans un fichier temporaire du même dossier puis renomme : un arrêt
/// en cours d'écriture ne laisse jamais un manifeste à moitié écrit.
pub fn write(dir: &Path, m: &Manifest) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(m).map_err(std::io::Error::other)?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, dir.join(FILE)).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 hex de `commit` puis, pour chaque build avec téléchargement trié
/// par id, `id|path|member|tag`.
pub fn github_version(meta: &GithubMeta) -> String {
    let mut builds: Vec<_> = meta.builds.iter().filter(|b| b.download.is_some()).collect();
    builds.sort_by(|a, b| a.id.cmp(&b.id));
    let mut h = Sha256::new();
    h.update(meta.commit.as_bytes());
    for b in builds {
        let d = b.download.as_ref().unwrap();
        h.update(b"\n");
        h.update(
            format!("{}|{}|{}|{}", b.id, d.path, d.member.as_deref().unwrap_or(""), d.tag.as_deref().unwrap_or("")).as_bytes(),
        );
    }
    hex(&h.finalize())
}

/// `"{file_id}-{16 premiers caractères du SHA-256}"`.
pub fn gamebanana_version(file_id: u64, sha_hex: &str) -> String {
    format!("{file_id}-{}", sha_hex.chars().take(16).collect::<String>())
}

fn instant(s: &Option<String>) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    chrono::DateTime::parse_from_rfc3339(s.as_deref()?).ok()
}

/// Date (`uploaded_at`) du fichier le plus récent d'une fiche GameBanana.
pub fn newest_upload(files: &[GbFile]) -> Option<String> {
    files
        .iter()
        .filter_map(|f| instant(&f.uploaded_at).map(|t| (t, f.uploaded_at.clone())))
        .max_by_key(|(t, _)| *t)
        .and_then(|(_, s)| s)
}

/// Une mise à jour existe-t-elle ? Source différente → `false`. GameBanana :
/// fichier installé retiré de la fiche, ou fichier plus récent que le plus
/// récent vu à l'installation (`page_newest_uploaded_at`).
pub fn update_available(m: &Manifest, d: &ModDetail) -> bool {
    match m.source.as_str() {
        "github" => d.github.as_ref().is_some_and(|g| github_version(g) != m.version),
        "gamebanana" => {
            let Some(ext) = d.external.as_ref() else { return false };
            let Some(file_id) = m.file_id else { return false };
            if !ext.files.iter().any(|f| f.id == file_id) {
                return true;
            }
            // Comparé au fichier le plus récent vu sur la fiche à l'installation :
            // un fichier plus ancien choisi exprès ne donne pas de badge permanent.
            // Ancien manifeste sans cette date : la date du fichier installé.
            let since = instant(&m.page_newest_uploaded_at).or_else(|| instant(&m.file_uploaded_at));
            let Some(since) = since else { return false };
            ext.files.iter().any(|f| instant(&f.uploaded_at).is_some_and(|t| t > since))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gh() -> ModDetail {
        serde_json::from_str(include_str!("testdata/detail_github_cheat.json")).unwrap()
    }
    fn gb() -> ModDetail {
        serde_json::from_str(include_str!("testdata/detail_gamebanana.json")).unwrap()
    }
    fn base(source: &str) -> Manifest {
        Manifest {
            source: source.into(),
            mod_id: "id".into(),
            title_id: "0100A5C00D162000".into(),
            name: "30 FPS".into(),
            author: Some("a".into()),
            source_url: Some("https://x".into()),
            version: String::new(),
            file_id: None,
            file_name: None,
            file_uploaded_at: None,
            page_newest_uploaded_at: None,
            variant: None,
            cheats: vec![CheatEntry { name: "30 FPS".into(), enabled_line: "03FE981064A8E44F-<30 FPS Cheat>".into() }],
            installed_at: "2026-12-21T10:00:00Z".into(),
            files: vec!["cheats/x.txt".into()],
        }
    }
    fn gb_manifest(file_id: u64, uploaded: Option<&str>) -> Manifest {
        let mut m = base("gamebanana");
        m.file_id = Some(file_id);
        m.file_uploaded_at = uploaded.map(String::from);
        m
    }

    #[test]
    fn github_version_changes_with_commit_member_or_tag() {
        let d = gh();
        let v0 = github_version(d.github.as_ref().unwrap());
        assert_eq!(v0.len(), 64);
        assert_eq!(v0, github_version(d.github.as_ref().unwrap()));

        let mut g = d.github.clone().unwrap();
        g.commit = "b".repeat(40);
        assert_ne!(v0, github_version(&g));

        let mut g = d.github.clone().unwrap();
        g.builds[0].download.as_mut().unwrap().member = Some("a.pchtxt".into());
        assert_ne!(v0, github_version(&g));

        let mut g = d.github.clone().unwrap();
        g.builds[1].download.as_mut().unwrap().tag = Some("autre".into());
        assert_ne!(v0, github_version(&g));

        // L'ordre des builds ne compte pas.
        let mut g = d.github.clone().unwrap();
        g.builds.reverse();
        assert_eq!(v0, github_version(&g));
    }

    #[test]
    fn github_update_when_version_differs() {
        let d = gh();
        let mut m = base("github");
        m.version = github_version(d.github.as_ref().unwrap());
        assert!(!update_available(&m, &d));
        m.version = "ancienne".into();
        assert!(update_available(&m, &d));
        // Source différente : jamais de panique, jamais de badge.
        assert!(!update_available(&m, &gb()));
        assert!(!update_available(&gb_manifest(1, None), &gh()));
    }

    #[test]
    fn gamebanana_update_when_file_removed() {
        assert!(update_available(&gb_manifest(999, Some("2026-10-12T21:25:58Z")), &gb()));
    }

    #[test]
    fn gamebanana_update_when_newer_file() {
        // Le fichier 1846602 a été mis en ligne le 2026-10-12T21:25:58Z.
        assert!(update_available(&gb_manifest(1846602, Some("2026-10-12T21:25:57Z")), &gb()));
        // Même instant écrit avec un autre fuseau : pas plus récent.
        assert!(!update_available(&gb_manifest(1846602, Some("2026-10-12T23:25:58+02:00")), &gb()));
    }

    #[test]
    fn gamebanana_no_update_when_same_file() {
        assert!(!update_available(&gb_manifest(1846602, Some("2026-10-12T21:25:58Z")), &gb()));
        // Dates absentes ou illisibles : pas de faux badge.
        assert!(!update_available(&gb_manifest(1846602, None), &gb()));
        assert!(!update_available(&gb_manifest(1846602, Some("pas une date")), &gb()));
    }

    /// Fiche à deux fichiers : 30 FPS (janvier) et 60 FPS (juin).
    fn gb_two_files() -> ModDetail {
        let mut d = gb();
        let f = d.external.as_ref().unwrap().files[0].clone();
        let at = |id: u64, name: &str, date: &str| GbFile { id, name: name.into(), uploaded_at: Some(date.into()), ..f.clone() };
        d.external.as_mut().unwrap().files =
            vec![at(1, "30fps.zip", "2026-01-01T00:00:00Z"), at(2, "60fps.zip", "2026-06-01T00:00:00Z")];
        d
    }

    #[test]
    fn newest_upload_is_the_latest_date_of_the_page() {
        let d = gb_two_files();
        assert_eq!(newest_upload(&d.external.as_ref().unwrap().files).as_deref(), Some("2026-06-01T00:00:00Z"));
        assert_eq!(newest_upload(&[]), None);
    }

    #[test]
    fn gamebanana_older_alternative_file_picked_on_purpose_has_no_badge() {
        let d = gb_two_files();
        let mut m = gb_manifest(1, Some("2026-01-01T00:00:00Z"));
        m.page_newest_uploaded_at = Some("2026-06-01T00:00:00Z".into());
        assert!(!update_available(&m, &d));

        // Un fichier ajouté ensuite, plus récent que tout ce qui était sur la fiche : badge.
        let mut later = d.clone();
        let mut f = later.external.as_ref().unwrap().files[1].clone();
        f.id = 3;
        f.uploaded_at = Some("2026-09-01T00:00:00Z".into());
        later.external.as_mut().unwrap().files.push(f);
        assert!(update_available(&m, &later));

        // Le fichier installé a disparu de la fiche : badge.
        let mut gone = d.clone();
        gone.external.as_mut().unwrap().files.remove(0);
        assert!(update_available(&m, &gone));
    }

    #[test]
    fn gamebanana_version_uses_first_16_hex() {
        assert_eq!(gamebanana_version(42, "0123456789abcdef0123"), "42-0123456789abcdef");
    }

    #[test]
    fn manifest_roundtrip() {
        let dir = std::env::temp_dir().join(format!("emuworld_manifest_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(read(&dir).is_none());
        let m = base("github");
        write(&dir, &m).unwrap();
        assert_eq!(read(&dir), Some(m.clone()));
        assert!(!dir.join(format!("{FILE}.tmp")).exists());
        // Réécriture : remplace l'ancien.
        let mut m2 = m.clone();
        m2.version = "v2".into();
        write(&dir, &m2).unwrap();
        assert_eq!(read(&dir), Some(m2));
        // Mal formé → None ; ancien manifeste sans champs optionnels → chargé.
        std::fs::write(dir.join(FILE), "{ pas du json").unwrap();
        assert!(read(&dir).is_none());
        std::fs::write(
            dir.join(FILE),
            r#"{"source":"github","mod_id":"i","title_id":"t","name":"n","version":"v","installed_at":"x"}"#,
        )
        .unwrap();
        let old = read(&dir).unwrap();
        assert!(old.cheats.is_empty() && old.files.is_empty() && old.file_id.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
