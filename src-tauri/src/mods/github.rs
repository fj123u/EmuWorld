//! Patchs et cheats du dépôt GitHub du catalogue, au format lu par Ryubing.
//!
//! - `.ips` : Ryubing compare le nom du fichier (sans extension) à l'id de build
//!   en MAJUSCULES → le fichier doit porter l'id en majuscules.
//! - `.pchtxt` : Ryubing lit la ligne `@nsobid-` ; le nom du fichier est libre.
//! - cheats : `cheats/<16 premiers caractères de l'id>.txt`, sections `[Nom]`,
//!   activées par `<ID16>-<<Nom> Cheat>` dans `cheats/enabled.txt`.
// Les tâches suivantes (installation) consomment ces éléments.
#![allow(dead_code)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchKind {
    Pchtxt,
    Ips,
    Cheat,
}

/// `kind` d'un téléchargement GitHub du catalogue ; inconnu → `None` (lien seulement).
pub fn patch_kind(kind: &str) -> Option<PatchKind> {
    match kind {
        "pchtxt" => Some(PatchKind::Pchtxt),
        "ips" | "ips32" => Some(PatchKind::Ips),
        "cheat" => Some(PatchKind::Cheat),
        _ => None,
    }
}

/// `https://raw.githubusercontent.com/<repository>/<commit>/<path>`, chaque
/// segment du chemin encodé séparément (le `/` entre segments reste tel quel).
pub fn raw_url(repository: &str, commit: &str, path: &str) -> String {
    let encoded: Vec<String> = path.split('/').map(|s| urlencoding::encode(s).into_owned()).collect();
    format!("https://raw.githubusercontent.com/{}/{}/{}", repository, commit, encoded.join("/"))
}

fn build16(build_id: &str) -> String {
    build_id.chars().take(16).collect::<String>().to_uppercase()
}

/// Id de build venant de l'API : 16 à 64 chiffres hexadécimaux, rien d'autre
/// (il entre tel quel dans un nom de fichier).
pub fn check_build_id(id: &str) -> Result<(), String> {
    if (16..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err("build id invalide".to_string())
    }
}

/// Chemin relatif dans le dossier du mod.
pub fn target_path(build_id: &str, kind: &PatchKind) -> String {
    match kind {
        PatchKind::Pchtxt => format!("exefs/{}.pchtxt", build_id.to_uppercase()),
        PatchKind::Ips => format!("exefs/{}.ips", build_id.to_uppercase()),
        PatchKind::Cheat => format!("cheats/{}.txt", build16(build_id)),
    }
}

/// Une section de cheat : (nom, texte avec son en-tête).
type Section = (String, String);

fn valid_word(w: &str) -> bool {
    w.len() == 8 && w.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Découpe un fichier de cheats en sections, en validant : pas de doublon,
/// pas de section `{Master}`, chaque mot = 8 chiffres hexadécimaux.
fn parse_sections(text: &str) -> Result<Vec<Section>, String> {
    let mut sections: Vec<(String, Vec<&str>)> = Vec::new();
    // Ryubing (.NET) ignore un BOM UTF-8 en tête de fichier.
    for raw in text.strip_prefix('\u{feff}').unwrap_or(text).lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('{') {
            return Err("section {Master} non prise en charge".to_string());
        }
        if let Some(rest) = line.strip_prefix('[') {
            let name = rest.strip_suffix(']').ok_or_else(|| format!("en-tête invalide : {line}"))?.trim();
            if name.is_empty() {
                return Err("section sans nom".to_string());
            }
            if sections.iter().any(|(n, _)| n == name) {
                return Err(format!("section en double : {name}"));
            }
            sections.push((name.to_string(), vec![raw.trim_end()]));
            continue;
        }
        let Some((_, lines)) = sections.last_mut() else {
            return Err("code de cheat avant la première section".to_string());
        };
        if let Some(bad) = line.split_whitespace().find(|w| !valid_word(w)) {
            return Err(format!("mot invalide : {bad}"));
        }
        lines.push(raw.trim_end());
    }
    Ok(sections.into_iter().map(|(n, l)| (n, l.join("\n") + "\n")).collect())
}

/// Noms de toutes les sections d'un fichier de cheats (mêmes validations que
/// `select_cheat_section`).
pub fn section_names(text: &str) -> Result<Vec<String>, String> {
    Ok(parse_sections(text)?.into_iter().map(|(n, _)| n).collect())
}

/// La section voulue : celle nommée `tag`, ou l'unique section si pas de tag.
pub fn select_cheat_section(text: &str, tag: Option<&str>) -> Result<(String, String), String> {
    let mut sections = parse_sections(text)?;
    match tag {
        Some(tag) => {
            let tag = tag.trim();
            sections.into_iter().find(|(n, _)| n == tag).ok_or_else(|| format!("section introuvable : {tag}"))
        }
        None if sections.len() == 1 => Ok(sections.remove(0)),
        None if sections.is_empty() => Err("aucune section de cheat".to_string()),
        None => Err("plusieurs sections et aucune étiquette".to_string()),
    }
}

fn trim_zeros(s: &str) -> String {
    s.to_uppercase().trim_end_matches('0').to_string()
}

/// Le pchtxt cible-t-il ce build ? (`@nsobid-<id>`, majuscules, zéros finaux ignorés.)
pub fn pchtxt_matches(text: &str, build_id: &str) -> bool {
    let want = trim_zeros(build_id);
    if want.is_empty() {
        return false;
    }
    text.strip_prefix('\u{feff}').unwrap_or(text).lines().any(|l| {
        l.trim()
            .strip_prefix("@nsobid-")
            .map(|id| trim_zeros(id.trim()) == want)
            .unwrap_or(false)
    })
}

/// Ligne de `cheats/enabled.txt` pour une section.
pub fn enabled_line(build_id: &str, section: &str) -> String {
    format!("{}-<{} Cheat>", build16(build_id), section)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "646761f643afebb379edd5e6a5151af2cef93dc1000000000000000000000000";

    #[test]
    fn raw_url_encodes_each_segment() {
        assert_eq!(
            raw_url("Kenji-NX/switch-pchtxt-mods", "13f0e65", "Metroid Dread/010093801237C000/1008p/exefs/2.1.0.pchtxt"),
            "https://raw.githubusercontent.com/Kenji-NX/switch-pchtxt-mods/13f0e65/Metroid%20Dread/010093801237C000/1008p/exefs/2.1.0.pchtxt"
        );
    }

    #[test]
    fn target_paths() {
        assert_eq!(
            target_path(ID, &PatchKind::Ips),
            "exefs/646761F643AFEBB379EDD5E6A5151AF2CEF93DC1000000000000000000000000.ips"
        );
        assert_eq!(target_path(ID, &PatchKind::Pchtxt), format!("exefs/{}.pchtxt", ID.to_uppercase()));
        assert_eq!(target_path(ID, &PatchKind::Cheat), "cheats/646761F643AFEBB3.txt");
    }

    #[test]
    fn patch_kinds() {
        assert_eq!(patch_kind("pchtxt"), Some(PatchKind::Pchtxt));
        assert_eq!(patch_kind("cheat"), Some(PatchKind::Cheat));
        assert_eq!(patch_kind("ips"), Some(PatchKind::Ips));
        assert_eq!(patch_kind("ips32"), Some(PatchKind::Ips));
        assert_eq!(patch_kind("zip"), None);
    }

    const TWO: &str = "[Speed]\n04000000 01234567 00000001\n\n[Jump]\n04000000 0123ABCD 00000002\n";

    #[test]
    fn cheat_section_by_tag() {
        let (name, text) = select_cheat_section(TWO, Some("Jump")).unwrap();
        assert_eq!(name, "Jump");
        assert_eq!(text, "[Jump]\n04000000 0123ABCD 00000002\n");
    }

    #[test]
    fn cheat_without_tag_needs_one_section() {
        assert!(select_cheat_section(TWO, None).is_err());
        let (name, text) = select_cheat_section("[Only]\n04000000 01234567 00000001\n", None).unwrap();
        assert_eq!(name, "Only");
        assert!(text.starts_with("[Only]\n"));
        assert!(select_cheat_section(TWO, Some("Missing")).is_err());
    }

    #[test]
    fn cheat_rejects_duplicates_master_and_bad_words() {
        assert!(select_cheat_section("[A]\n04000000 01234567 00000001\n[A]\n04000000 01234567 00000002\n", Some("A")).is_err());
        assert!(select_cheat_section("{Master}\n04000000 01234567 00000001\n[A]\n04000000 01234567 00000001\n", Some("A")).is_err());
        assert!(select_cheat_section("[A]\n0400000G 01234567 00000001\n", Some("A")).is_err());
    }

    #[test]
    fn section_names_lists_all_and_validates() {
        assert_eq!(section_names(TWO).unwrap(), vec!["Speed".to_string(), "Jump".to_string()]);
        assert!(section_names("[A]\n04000000 01234567 00000001\n[A]\n").is_err());
        assert!(section_names("[A]\n0400000G\n").is_err());
        assert!(section_names("{Master}\n04000000 01234567 00000001\n").is_err());
    }

    #[test]
    fn pchtxt_build_check() {
        let text = "@nsobid-646761F643AFEBB379EDD5E6A5151AF2CEF93DC1\n@enabled\n";
        assert!(pchtxt_matches(text, ID));
        assert!(!pchtxt_matches(text, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa00000000000000000000000000000000"));
    }

    #[test]
    fn bom_is_accepted_like_ryubing() {
        let cheat = "\u{feff}[A]\n04000000 01234567 00000001\n";
        assert_eq!(section_names(cheat).unwrap(), vec!["A".to_string()]);
        let pch = "\u{feff}@nsobid-646761F643AFEBB379EDD5E6A5151AF2CEF93DC1\n";
        assert!(pchtxt_matches(pch, ID));
    }

    #[test]
    fn pchtxt_empty_wanted_id_never_matches() {
        assert!(!pchtxt_matches("@nsobid-0000\n", "0000"));
        assert!(!pchtxt_matches("@nsobid-\n", ""));
    }

    #[test]
    fn check_build_id_rejects_bad_ids() {
        assert!(check_build_id(ID).is_ok());
        assert!(check_build_id("a71ec0b9ff4f54cb").is_ok());
        for bad in ["", "a71ec0b9ff4f54c", &"a".repeat(65), "../x", "ABCDEF0123456789/..", "zzzzzzzzzzzzzzzz"] {
            assert!(check_build_id(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn enabled_line_matches_ryubing() {
        assert_eq!(enabled_line("a71ec0b9ff4f54cb", "Increase Speed"), "A71EC0B9FF4F54CB-<Increase Speed Cheat>");
    }
}
