//! Client du catalogue Lichii Mod Store : liste/détail des fiches, cache disque
//! avec ETag, nouvelles tentatives bornées. Appels toujours séquentiels.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

pub const API: &str = "https://lichii-api.zortos.me/api/v1";
const FEATURES_HEADER: &str = "X-Lichii-Catalog-Features";
const FEATURES_VALUE: &str = "github-v1";
const FRESH_SECS: i64 = 300;
const MAX_ATTEMPTS: u32 = 3;
const MAX_PAGES: usize = 200;
/// Taille maximale d'une réponse du catalogue (une page fait quelques dizaines de Kio).
const MAX_BODY: usize = 8 * 1024 * 1024;

/// Title ID Switch : 16 chiffres hexadécimaux.
pub fn is_valid_title_id(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CatalogGame {
    pub title_id: String,
    pub name: String,
    #[serde(default)]
    pub mod_count: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ModSummary {
    pub id: String,
    #[serde(default)]
    pub title_ids: Vec<String>,
    pub name: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub demo: bool,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub preview_url: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ModDetail {
    #[serde(flatten)]
    pub summary: ModSummary,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub external: Option<GameBananaMeta>,
    #[serde(default)]
    pub github: Option<GithubMeta>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GameBananaMeta {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub credits: Vec<Credit>,
    #[serde(default)]
    pub preview_urls: Vec<String>,
    #[serde(default)]
    pub files: Vec<GbFile>,
    #[serde(default)]
    pub compatibility: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Credit {
    pub name: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GbFile {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub uploaded_at: Option<String>,
    pub download_url: String,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub ambiguous_layout: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GithubMeta {
    pub repository: String,
    pub commit: String,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub builds: Vec<GithubBuild>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GithubBuild {
    pub id: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub download: Option<GithubDownload>,
}

/// `kind` vu sur l'API réelle : "cheat" (fichier .txt de cheats, nom de la
/// section dans `tag`) et "pchtxt" (patch exefs, éventuellement dans un ZIP via `member`).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GithubDownload {
    pub path: String,
    #[serde(default)]
    pub size_bytes: u64,
    pub sha256: String,
    pub kind: String,
    #[serde(default)]
    pub member: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CacheEntry {
    pub etag: Option<String>,
    pub fetched_at: i64,
    pub body: String,
}

impl CacheEntry {
    pub fn is_fresh(&self, now: i64) -> bool {
        now - self.fetched_at < FRESH_SECS
    }
}

/// Délai avant la prochaine tentative ; `None` = ne pas réessayer.
/// `attempt` = nombre de nouvelles tentatives déjà faites.
pub fn retry_delay(status: u16, retry_after: Option<&str>, attempt: u32) -> Option<Duration> {
    if status != 429 && !(500..600).contains(&status) {
        return None;
    }
    if attempt >= MAX_ATTEMPTS {
        return None;
    }
    if let Some(secs) = retry_after.and_then(|v| v.trim().parse::<u64>().ok()) {
        return Some(Duration::from_secs(secs.min(30)));
    }
    Some(Duration::from_secs((1u64 << attempt).min(30)))
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(format!("EmuWorld/{} ModStore", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(20))
            .build()
            .expect("client HTTP du catalogue")
    })
}

fn cache_path(url: &str) -> PathBuf {
    let hash: String = Sha256::digest(url.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    crate::emuworld_base_dir().join("Cache").join("mods-catalog").join(format!("{hash}.json"))
}

fn read_cache(url: &str) -> Option<CacheEntry> {
    serde_json::from_slice(&std::fs::read(cache_path(url)).ok()?).ok()
}

fn write_cache(url: &str, entry: &CacheEntry) {
    let path = cache_path(url);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(bytes) = serde_json::to_vec(entry) {
        if let Err(e) = crate::atomic_file::write(&path, &bytes) {
            crate::push_log("WARN", &format!("Mods : cache du catalogue non écrit ({e})"));
        }
    }
}

/// GET d'une URL du catalogue, avec cache ETag. `force_revalidate` ignore la fraîcheur.
async fn get_json(url: &str, force_revalidate: bool) -> Result<String, String> {
    let cached = read_cache(url);
    if let Some(c) = &cached {
        if !force_revalidate && c.is_fresh(now_secs()) {
            return Ok(c.body.clone());
        }
    }
    let mut attempt = 0u32;
    loop {
        let mut req = client().get(url).header(FEATURES_HEADER, FEATURES_VALUE);
        if let Some(etag) = cached.as_ref().and_then(|c| c.etag.as_deref()) {
            req = req.header(reqwest::header::IF_NONE_MATCH, etag);
        }
        let resp = req.send().await.map_err(|e| {
            let msg = format!("catalogue injoignable ({e})");
            crate::push_log("ERROR", &format!("Mods : {msg}"));
            msg
        })?;
        let status = resp.status().as_u16();
        if status == 304 {
            if let Some(mut c) = cached {
                c.fetched_at = now_secs();
                write_cache(url, &c);
                return Ok(c.body);
            }
            return Err("réponse 304 sans cache".into());
        }
        if status == 200 {
            let etag = resp
                .headers()
                .get(reqwest::header::ETAG)
                .and_then(|v| v.to_str().ok())
                .map(String::from);
            let body = read_capped(resp, MAX_BODY).await?;
            write_cache(url, &CacheEntry { etag, fetched_at: now_secs(), body: body.clone() });
            return Ok(body);
        }
        let retry_after = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        match retry_delay(status, retry_after.as_deref(), attempt) {
            Some(delay) if attempt + 1 < MAX_ATTEMPTS => {
                crate::push_log("WARN", &format!("Mods : catalogue HTTP {status}, nouvel essai dans {}s", delay.as_secs()));
                tokio::time::sleep(delay).await;
                attempt += 1;
            }
            _ => {
                let msg = format!("catalogue HTTP {status}");
                crate::push_log("ERROR", &format!("Mods : {msg}"));
                return Err(msg);
            }
        }
    }
}

/// Corps d'une réponse, `max` octets au plus.
/// Trop gros → erreur, que l'interface affiche comme « catalogue indisponible ».
async fn read_capped(mut resp: reqwest::Response, max: usize) -> Result<String, String> {
    let too_big = || {
        let msg = format!("réponse du catalogue trop grosse (> {} Mio)", max / (1024 * 1024));
        crate::push_log("ERROR", &format!("Mods : {msg}"));
        msg
    };
    if resp.content_length().is_some_and(|n| n > max as u64) {
        return Err(too_big());
    }
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("lecture du catalogue ({})", e.without_url()))? {
        if body.len() + chunk.len() > max {
            return Err(too_big());
        }
        body.extend_from_slice(&chunk);
    }
    String::from_utf8(body).map_err(|_| "réponse du catalogue illisible (UTF-8)".to_string())
}

#[derive(Deserialize)]
struct Page<T> {
    #[serde(alias = "mods", alias = "games")]
    items: Vec<T>,
    #[serde(default)]
    next_offset: Option<u64>,
}

pub async fn mods_for_title(title_id: &str) -> Result<Vec<ModSummary>, String> {
    if !is_valid_title_id(title_id) {
        return Err("Title ID invalide".into());
    }
    let tid = title_id.to_ascii_uppercase();
    let mut out: Vec<ModSummary> = Vec::new();
    let mut offset = 0u64;
    for _ in 0..MAX_PAGES {
        let url = format!("{API}/mods?title_id={tid}&limit=100&offset={offset}");
        let page: Page<ModSummary> =
            serde_json::from_str(&get_json(&url, false).await?).map_err(|e| format!("réponse du catalogue illisible ({e})"))?;
        for m in page.items {
            if !out.iter().any(|x| x.id == m.id) {
                out.push(m);
            }
        }
        match page.next_offset {
            Some(n) if n > offset => offset = n,
            _ => break,
        }
    }
    crate::push_log("INFO", &format!("Mods : {} fiches pour {tid}", out.len()));
    Ok(out)
}

/// Fraîcheur voulue pour une fiche.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freshness {
    /// Toujours revalidée auprès du serveur (avant une installation, fiche ouverte).
    Revalidate,
    /// Cache de 5 minutes accepté (vérification des mises à jour de la liste).
    Cached,
}

/// Détail d'une fiche.
pub async fn detail(mod_id: &str, freshness: Freshness) -> Result<ModDetail, String> {
    if mod_id.is_empty() || !mod_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err("identifiant de mod invalide".into());
    }
    let url = format!("{API}/mods/{mod_id}");
    let d: ModDetail =
        serde_json::from_str(&get_json(&url, freshness == Freshness::Revalidate).await?).map_err(|e| format!("fiche illisible ({e})"))?;
    crate::push_log("INFO", &format!("Mods : fiche {mod_id} chargée"));
    Ok(d)
}

pub async fn all_games() -> Result<Vec<CatalogGame>, String> {
    let mut out: Vec<CatalogGame> = Vec::new();
    let mut offset = 0u64;
    for _ in 0..MAX_PAGES {
        let url = format!("{API}/games?limit=100&offset={offset}");
        let page: Page<CatalogGame> =
            serde_json::from_str(&get_json(&url, false).await?).map_err(|e| format!("réponse du catalogue illisible ({e})"))?;
        for g in page.items {
            if !out.iter().any(|x| x.title_id == g.title_id) {
                out.push(g);
            }
        }
        match page.next_offset {
            Some(n) if n > offset => offset = n,
            _ => break,
        }
    }
    crate::push_log("INFO", &format!("Mods : {} jeux au catalogue", out.len()));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_details() {
        let gh: ModDetail = serde_json::from_str(include_str!("testdata/detail_github_cheat.json")).unwrap();
        let build = &gh.github.unwrap().builds[0];
        let dl = build.download.as_ref().unwrap();
        assert_eq!(dl.kind, "cheat");
        assert!(dl.tag.is_some());
        let gb: ModDetail = serde_json::from_str(include_str!("testdata/detail_gamebanana.json")).unwrap();
        assert!(gb.external.unwrap().files.len() >= 1);
    }

    #[test]
    fn unknown_fields_and_sources_are_tolerated() {
        let j = r#"{"id":"x-1","name":"N","type":"fps","source":"newsource","foo":1,"github":null}"#;
        let d: ModDetail = serde_json::from_str(j).unwrap();
        assert_eq!(d.summary.source, "newsource");
        assert!(d.github.is_none());
    }

    #[test]
    fn list_pages_use_mods_and_games_keys() {
        let p: Page<ModSummary> = serde_json::from_str(r#"{"mods":[{"id":"a","name":"A"}],"next_offset":null}"#).unwrap();
        assert_eq!(p.items.len(), 1);
        assert!(p.next_offset.is_none());
        let g: Page<CatalogGame> =
            serde_json::from_str(r#"{"games":[{"title_id":"0100152000022000","name":"G","mod_count":2}],"next_offset":50}"#).unwrap();
        assert_eq!(g.next_offset, Some(50));
    }

    #[test]
    fn title_id_validation() {
        assert!(is_valid_title_id("0100152000022000"));
        assert!(!is_valid_title_id("123"));
        assert!(!is_valid_title_id("0100152000022G00"));
    }

    #[test]
    fn cache_freshness() {
        let c = CacheEntry { etag: None, fetched_at: 1000, body: String::new() };
        assert!(c.is_fresh(1299));
        assert!(!c.is_fresh(1300));
    }

    /// Répond une fois `body` (avec ou sans Content-Length) sur 127.0.0.1.
    fn serve_once(body: Vec<u8>, with_len: bool) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                let mut req = Vec::new();
                let mut buf = [0u8; 1024];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => req.extend_from_slice(&buf[..n]),
                    }
                }
                let head = if with_len {
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())
                } else {
                    "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_string()
                };
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
                let _ = s.flush();
            }
        });
        format!("http://{addr}/api")
    }

    #[tokio::test]
    async fn oversized_catalog_responses_are_refused() {
        let get = |url: String| async move { reqwest::Client::new().get(url).send().await.unwrap() };
        // Annoncée trop grosse, ou trop grosse à la lecture (sans Content-Length).
        for with_len in [true, false] {
            let resp = get(serve_once(vec![b'x'; 64], with_len)).await;
            let err = read_capped(resp, 16).await.unwrap_err();
            assert!(err.starts_with("réponse du catalogue trop grosse"), "{err}");
        }
        let resp = get(serve_once(b"{\"mods\":[]}".to_vec(), false)).await;
        assert_eq!(read_capped(resp, 16).await.unwrap(), "{\"mods\":[]}");
        // Code d'erreur que l'interface sait déjà traduire.
        assert_eq!(crate::mods::catalog_error_code("réponse du catalogue trop grosse (> 8 Mio)"), "unavailable");
    }

    #[test]
    fn retry_policy() {
        let s = Duration::from_secs;
        assert_eq!(retry_delay(429, Some("7"), 0), Some(s(7)));
        assert_eq!(retry_delay(503, None, 1), Some(s(2)));
        assert_eq!(retry_delay(503, None, 3), None);
        assert_eq!(retry_delay(429, Some("999"), 0), Some(s(30)));
        assert_eq!(retry_delay(400, None, 0), None);
        assert_eq!(retry_delay(404, None, 0), None);
    }
}
