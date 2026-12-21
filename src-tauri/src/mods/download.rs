//! Téléchargement vérifié d'un mod : origine contrôlée, redirections limitées,
//! taille exacte et SHA-256. Le fichier est supprimé sur toute erreur.
// Les tâches suivantes (installation) consomment ces éléments.
#![allow(dead_code)]
use futures::StreamExt;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

use crate::push_log;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Github,
    GameBanana,
}

pub fn source_url_allowed(origin: &Origin, url: &str) -> bool {
    let prefix = match origin {
        Origin::Github => "https://raw.githubusercontent.com/",
        Origin::GameBanana => "https://gamebanana.com/dl/",
    };
    url.starts_with(prefix)
}

/// Redirection autorisée ? GitHub : jamais. GameBanana : HTTPS vers
/// `gamebanana.com` ou `*.gamebanana.com` uniquement.
pub fn redirect_allowed(origin: &Origin, url: &reqwest::Url) -> bool {
    match origin {
        Origin::Github => false,
        Origin::GameBanana => {
            url.scheme() == "https"
                && url.port().is_none()
                && url
                    .host_str()
                    .map(|h| h == "gamebanana.com" || h.ends_with(".gamebanana.com"))
                    .unwrap_or(false)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RedirectDecision {
    Follow,
    Stop,
    TooMany,
}

/// `followed` = redirections déjà suivies avant celle-ci ; 5 au plus sont suivies.
fn redirect_decision(origin: &Origin, next: &reqwest::Url, followed: usize) -> RedirectDecision {
    if !redirect_allowed(origin, next) {
        RedirectDecision::Stop
    } else if followed >= 5 {
        RedirectDecision::TooMany
    } else {
        RedirectDecision::Follow
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Vérifie la taille puis le SHA-256 (si donné). Renvoie le SHA-256 calculé.
pub fn verify_file(path: &Path, size: u64, sha256: Option<&str>) -> Result<String, String> {
    let actual = std::fs::metadata(path).map_err(|e| format!("fichier illisible : {e}"))?.len();
    if actual != size {
        return Err(format!("taille inattendue : {actual} octets au lieu de {size}"));
    }
    let mut f = std::fs::File::open(path).map_err(|e| format!("fichier illisible : {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("lecture impossible : {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let got = hex(&hasher.finalize());
    if let Some(want) = sha256 {
        if !want.trim().eq_ignore_ascii_case(&got) {
            return Err("SHA-256 différent de celui du catalogue".to_string());
        }
    }
    Ok(got)
}

fn build_client(origin: Origin) -> Result<reqwest::Client, String> {
    let policy = reqwest::redirect::Policy::custom(move |attempt| {
        // `previous()` contient aussi l'URL de départ.
        let followed = attempt.previous().len().saturating_sub(1);
        match redirect_decision(&origin, attempt.url(), followed) {
            RedirectDecision::Follow => attempt.follow(),
            RedirectDecision::Stop => attempt.stop(),
            RedirectDecision::TooMany => attempt.error("trop de redirections"),
        }
    });
    reqwest::Client::builder()
        .user_agent(format!("EmuWorld/{} ModStore", env!("CARGO_PKG_VERSION")))
        .redirect(policy)
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("client HTTP : {e}"))
}

/// Hôte seul : l'URL complète d'un téléchargement GameBanana peut être signée.
fn host_of(url: &str) -> String {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| "?".to_string())
}

async fn stream_to_file(
    client: &reqwest::Client,
    url: &str,
    size: u64,
    dest: &Path,
    on_progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> Result<(), String> {
    let resp = client.get(url).send().await.map_err(|e| format!("requête impossible : {}", e.without_url()))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("réponse HTTP {status}"));
    }
    if let Some(len) = resp.content_length() {
        if len > size {
            return Err(format!("le serveur annonce {len} octets, le catalogue {size}"));
        }
    }
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|e| format!("dossier non créé : {e}"))?;
    }
    let mut file = tokio::fs::File::create(dest).await.map_err(|e| format!("fichier non créé : {e}"))?;
    let mut done: u64 = 0;
    let mut last = Instant::now();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("téléchargement interrompu : {}", e.without_url()))?;
        done += chunk.len() as u64;
        if done > size {
            return Err(format!("plus de {size} octets reçus, téléchargement arrêté"));
        }
        file.write_all(&chunk).await.map_err(|e| format!("écriture impossible : {e}"))?;
        if last.elapsed() >= Duration::from_millis(100) {
            on_progress(done, size);
            last = Instant::now();
        }
    }
    file.flush().await.map_err(|e| format!("écriture impossible : {e}"))?;
    drop(file);
    on_progress(done, size);
    Ok(())
}

/// Télécharge, vérifie taille + SHA-256 ; supprime `dest` sur toute erreur.
async fn fetch_with_client(
    client: &reqwest::Client,
    url: &str,
    size: u64,
    sha256: Option<&str>,
    dest: &Path,
    on_progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> Result<String, String> {
    let res = match stream_to_file(client, url, size, dest, on_progress).await {
        Ok(()) => verify_file(dest, size, sha256),
        Err(e) => Err(e),
    };
    if res.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    res
}

pub async fn fetch_verified(
    url: &str,
    origin: Origin,
    size: u64,
    sha256: Option<&str>,
    dest: &Path,
    on_progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> Result<String, String> {
    let host = host_of(url);
    push_log("INFO", &format!("Mods : téléchargement depuis {host} ({size} octets attendus)"));
    if !source_url_allowed(&origin, url) {
        let msg = format!("origine non autorisée ({host})");
        push_log("ERROR", &format!("Mods : {msg}"));
        return Err(msg);
    }
    let started = Instant::now();
    let client = build_client(origin)?;
    match fetch_with_client(&client, url, size, sha256, dest, on_progress).await {
        Ok(sha) => {
            push_log(
                "INFO",
                &format!("Mods : téléchargement terminé ({size} octets, {} ms)", started.elapsed().as_millis()),
            );
            Ok(sha)
        }
        Err(e) => {
            push_log("ERROR", &format!("Mods : téléchargement depuis {host} échoué : {e}"));
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::Arc;

    fn u(s: &str) -> reqwest::Url {
        reqwest::Url::parse(s).unwrap()
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("emuworld-dl-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn github_never_redirects() {
        assert!(!redirect_allowed(&Origin::Github, &u("https://raw.githubusercontent.com/a/b")));
        assert!(!redirect_allowed(&Origin::Github, &u("https://gamebanana.com/x")));
    }

    #[test]
    fn gamebanana_redirects_only_to_its_hosts() {
        let o = Origin::GameBanana;
        assert!(redirect_allowed(&o, &u("https://files.gamebanana.com/x")));
        assert!(redirect_allowed(&o, &u("https://gamebanana.com/x")));
        assert!(!redirect_allowed(&o, &u("http://files.gamebanana.com/x")));
        assert!(!redirect_allowed(&o, &u("https://evilgamebanana.com/x")));
        assert!(!redirect_allowed(&o, &u("https://gamebanana.com.evil.io/x")));
    }

    #[test]
    fn source_urls_are_checked() {
        assert!(source_url_allowed(&Origin::Github, "https://raw.githubusercontent.com/o/r/c/p"));
        assert!(!source_url_allowed(&Origin::Github, "https://gamebanana.com/dl/1"));
        assert!(!source_url_allowed(&Origin::Github, "http://raw.githubusercontent.com/o/r"));
        assert!(source_url_allowed(&Origin::GameBanana, "https://gamebanana.com/dl/123"));
        assert!(!source_url_allowed(&Origin::GameBanana, "https://gamebanana.com/mods/123"));
        assert!(!source_url_allowed(&Origin::GameBanana, "https://files.gamebanana.com/dl/1"));
    }

    #[test]
    fn verify_checks_size_then_sha() {
        let d = temp_dir("verify");
        let f = d.join("a.bin");
        std::fs::write(&f, b"abc").unwrap();
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(verify_file(&f, 3, Some(sha)).unwrap(), sha);
        assert_eq!(verify_file(&f, 3, Some(&sha.to_uppercase())).unwrap(), sha);
        assert_eq!(verify_file(&f, 3, None).unwrap(), sha);
        assert!(verify_file(&f, 3, Some(&"0".repeat(64))).is_err());
        assert!(verify_file(&f, 4, Some(sha)).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Mini serveur HTTP : lit la requête jusqu'à `\r\n\r\n`, répond une
    /// fois avec `raw` (réponse brute complète), puis s'arrête.
    fn serve_raw(raw: Vec<u8>) -> String {
        serve_raw_counting(raw, std::sync::Arc::new(AtomicUsize::new(0)))
    }

    fn serve_raw_counting(raw: Vec<u8>, hits: std::sync::Arc<AtomicUsize>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                hits.fetch_add(1, Ordering::SeqCst);
                let t = Some(Duration::from_secs(5));
                let _ = s.set_read_timeout(t);
                let _ = s.set_write_timeout(t);
                let mut req = Vec::new();
                let mut buf = [0u8; 1024];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => req.extend_from_slice(&buf[..n]),
                    }
                }
                let _ = s.write_all(&raw);
                let _ = s.flush();
            }
        });
        format!("http://{addr}/f")
    }

    fn serve_once(body: Vec<u8>, with_len: bool) -> String {
        let head = if with_len {
            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())
        } else {
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_string()
        };
        let mut raw = head.into_bytes();
        raw.extend_from_slice(&body);
        serve_raw(raw)
    }

    fn serve_redirect(location: &str) -> String {
        serve_raw(
            format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .into_bytes(),
        )
    }

    fn plain_client() -> reqwest::Client {
        reqwest::Client::new()
    }

    #[tokio::test]
    async fn fetch_ok_reports_progress_and_sha() {
        let d = temp_dir("ok");
        let dest = d.join("m.zip");
        let url = serve_once(b"abc".to_vec(), true);
        let seen = AtomicU64::new(0);
        let cb = |done: u64, _t: u64| seen.store(done, Ordering::SeqCst);
        let sha = fetch_with_client(&plain_client(), &url, 3, None, &dest, &cb).await.unwrap();
        assert_eq!(sha, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(seen.load(Ordering::SeqCst), 3);
        assert!(dest.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[tokio::test]
    async fn fetch_stops_on_overflow_and_deletes_file() {
        let d = temp_dir("overflow");
        let dest = d.join("m.zip");
        // Sans Content-Length : seul le comptage des octets peut arrêter.
        let url = serve_once(vec![7u8; 5000], false);
        let r = fetch_with_client(&plain_client(), &url, 100, None, &dest, &|_, _| {}).await;
        assert!(r.is_err());
        assert!(!dest.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[tokio::test]
    async fn fetch_rejects_short_download_and_bad_sha() {
        let d = temp_dir("bad");
        let dest = d.join("m.zip");
        let url = serve_once(b"ab".to_vec(), true);
        assert!(fetch_with_client(&plain_client(), &url, 3, None, &dest, &|_, _| {}).await.is_err());
        assert!(!dest.exists());
        let url = serve_once(b"abc".to_vec(), true);
        let bad = "0".repeat(64);
        assert!(fetch_with_client(&plain_client(), &url, 3, Some(&bad), &dest, &|_, _| {}).await.is_err());
        assert!(!dest.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[tokio::test]
    async fn fetch_verified_refuses_foreign_url() {
        let d = temp_dir("foreign");
        let dest = d.join("m.zip");
        let r = fetch_verified("http://127.0.0.1:1/x", Origin::GameBanana, 3, None, &dest, &|_, _| {}).await;
        assert!(r.is_err());
        assert!(!dest.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn redirect_hop_limit_is_five_followed_redirects() {
        let gb = Origin::GameBanana;
        let ok = u("https://files.gamebanana.com/x");
        // `followed` = redirections déjà suivies avant celle-ci.
        assert_eq!(redirect_decision(&gb, &ok, 0), RedirectDecision::Follow);
        assert_eq!(redirect_decision(&gb, &ok, 4), RedirectDecision::Follow); // 5e
        assert_eq!(redirect_decision(&gb, &ok, 5), RedirectDecision::TooMany); // 6e
        assert_eq!(redirect_decision(&gb, &u("https://evil.io/x"), 0), RedirectDecision::Stop);
        assert_eq!(redirect_decision(&Origin::Github, &ok, 0), RedirectDecision::Stop);
    }

    #[test]
    fn gamebanana_redirect_rejects_custom_port() {
        assert!(!redirect_allowed(&Origin::GameBanana, &u("https://gamebanana.com:8443/x")));
        assert!(redirect_allowed(&Origin::GameBanana, &u("https://gamebanana.com:443/x")));
    }

    /// Cible de redirection qui répondrait 200 avec exactement le contenu
    /// attendu : si la politique la laissait passer, le téléchargement réussirait.
    async fn assert_redirect_refused(origin: Origin, name: &str) {
        let d = temp_dir(name);
        let dest = d.join("m.zip");
        let hits = Arc::new(AtomicUsize::new(0));
        let target = serve_raw_counting(
            b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc".to_vec(),
            hits.clone(),
        );
        let url = serve_redirect(&target);
        let client = build_client(origin).unwrap();
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let r = fetch_with_client(&client, &url, 3, Some(sha), &dest, &|_, _| {}).await;
        assert!(r.is_err(), "la redirection doit être refusée");
        assert!(!dest.exists());
        assert_eq!(hits.load(Ordering::SeqCst), 0, "la cible de la redirection a été jointe");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[tokio::test]
    async fn github_client_refuses_any_redirect_and_leaves_no_file() {
        assert_redirect_refused(Origin::Github, "gh302").await;
    }

    #[tokio::test]
    async fn gamebanana_client_refuses_redirect_to_foreign_host() {
        assert_redirect_refused(Origin::GameBanana, "gb302").await;
    }
}
