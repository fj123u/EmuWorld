# Mod store Switch (Ryubing) — plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** une fenêtre « Mods » par jeu Switch qui trouve, installe (GitHub et GameBanana, ZIP/7z/RAR), active/désactive, met à jour et désinstalle les mods du catalogue Lichii directement dans le dossier de mods de Ryubing.

**Architecture:** tout le travail réseau et disque est en Rust, dans un nouveau module `src-tauri/src/mods/` découpé par responsabilité (catalogue, archives, structure des mods, patchs GitHub, téléchargement vérifié, manifeste, Ryubing, Title ID), avec des commandes Tauri `mods_*` dans `mods/mod.rs`. L'interface est un composant `src/ModsModal.tsx`, ouvert depuis les deux menus du jeu dans `App.tsx`. Les parties réseau restent fines ; la logique est dans des fonctions pures testées avec des dossiers temporaires.

**Tech Stack:** Rust (reqwest 0.12, serde_json, zip 9, sevenz-rust 0.6, **unrar 0.5** nouvelle dépendance, sha2, urlencoding), Tauri v2, React 19 + Vitest/Testing Library.

**Spec:** `docs/superpowers/specs/2026-12-21-mod-store-switch-design.md`

## Global Constraints

- API : `https://lichii-api.zortos.me/api/v1`, en-tête `X-Lichii-Catalog-Features: github-v1` sur **chaque** appel au catalogue, User-Agent `EmuWorld/<CARGO_PKG_VERSION> ModStore`, aucune donnée personnelle dans les requêtes.
- Toujours filtrer par `title_id` ; `limit=100` ; suivre `next_offset` jusqu'à `null` ; dédoublonner par `id`.
- Cache disque avec `ETag` / `If-None-Match`, fraîcheur 300 s. Pas d'appels parallèles au catalogue. 429/5xx : `Retry-After` ou backoff, 3 essais au plus ; 400/404 : jamais de nouvel essai.
- Le détail d'une fiche (`GET /mods/{id}`) est toujours revalidé auprès du serveur juste avant une installation.
- GitHub : `https://raw.githubusercontent.com/<repository>/<commit>/<path>`, segments encodés un par un, **aucune redirection**, taille exacte + SHA-256 obligatoires.
- GameBanana : `download_url` doit commencer par `https://gamebanana.com/dl/` ; redirections HTTPS suivies seulement vers `gamebanana.com` ou `*.gamebanana.com` ; taille exacte ; SHA-256 vérifié s'il est donné.
- Limites : 64 Mio compressé, 256 Mio décompressé, 4 096 entrées ; patch GitHub seul ≤ 2 Mio.
- Archive refusée entière si : chemin absolu, lettre de lecteur, `..`, lien symbolique, doublon de chemin (casse ignorée), dépassement d'une limite, archive chiffrée ou en plusieurs volumes.
- Jamais d'exécution d'un fichier téléchargé ; jamais d'écriture hors du dossier du mod ; jamais de modification d'un dossier sans manifeste EmuWorld ; un échec ne touche jamais au mod déjà installé.
- Auteur + lien `source_url` visibles sur chaque fiche ; « Catalogue : Lichii Mod Store » avec lien vers `https://lichii-mod-api.pages.dev/` en pied de fenêtre.
- Seuls `romfs/`, `exefs/`, `cheats/` comptent comme dossiers de payload pour Ryubing (correction de la spec : `romfslite/` et `romfs_ext/` sont propres à Lichii, Ryubing ne les charge pas).
- Fichier d'activation des mods : `<base>/games/<titleid minuscules>/mods.json`, `{"mods":[{"name","path","enabled"}]}` (clés en snake_case, vérifié sur un vrai fichier), `path` = chemin absolu du dossier du mod **sous la même forme que `DirectoryInfo.FullName`** (séparateurs natifs, pas de `\\?\`, pas de séparateur final : ne jamais utiliser `canonicalize` pour l'écrire). Mod absent = actif.
- Cheats activés : `<base>/mods/contents/<titleid>/cheats/enabled.txt`, ligne `<BUILDID16 MAJUSCULES>-<<Nom> Cheat>`.
- Règles du projet (`CLAUDE.md`) : `t("mods.…")` FR + EN, classe `gamepad-nav-item` sur chaque élément interactif, `push_log` / `log_action` à l'entrée, sur erreur et à la fin de chaque commande, handlers `tauriMock.ts` avec la forme Rust exacte, `npm run test:all` vert avant chaque commit, commit + push après chaque tâche, Windows et Linux.

## Review Focus

1. **Archive GameBanana « emballée »** (dossier extérieur + `atmosphere/contents/<TID>/` + `romfs/`) : une seule variante, installée directement, pas d'écran de choix. → test `layout_unwraps_outer_folder_and_atmosphere_tree` (Tâche 3).
2. **Chemin écrit dans `mods.json`** : même forme que Ryubing (pas de `\\?\`, pas de `/` final), sinon Ryubing ne reconnaît pas l'entrée et le mod reste actif malgré l'interrupteur. → test `mods_json_path_has_ryubing_form` (Tâche 7).
3. **Échec en cours d'installation ou de mise à jour** (téléchargement coupé, archive refusée) : l'ancien mod reste intact et le dossier de préparation est supprimé. → test `failed_update_keeps_previous_mod_and_cleans_staging` (Tâche 7).
4. **Mod désactivé depuis la fenêtre de Ryubing** : EmuWorld l'affiche désactivé (il relit `mods.json`, ne garde pas son propre état). → test `installed_reads_enabled_state_from_ryubing` (Tâche 7).
5. **Jeu `.xci` sans Title ID** : recherche, choix, puis réouverture de la fenêtre qui retrouve le jeu sans redemander. → tests `links_are_remembered_per_rom_path` (Tâche 8) et `missing_title_id_offers_search_and_links` (Tâche 10).

---

### Task 1: Client du catalogue Lichii

**Files:**
- Create: `src-tauri/src/mods/mod.rs` (pour l'instant seulement `pub mod catalog;`), `src-tauri/src/mods/catalog.rs`
- Modify: `src-tauri/src/lib.rs` (ajouter `mod mods;` à la liste des modules, ligne ~427)

**Interfaces:**
- Produces (dans `mods::catalog`) :
  - `pub const API: &str`, `pub fn is_valid_title_id(s: &str) -> bool` (16 chiffres hexa)
  - `#[derive(Serialize, Deserialize, Clone, Debug)]` : `CatalogGame { title_id, name, mod_count: u32 }`, `ModSummary { id, title_ids: Vec<String>, name, summary: Option<String>, author: Option<String>, #[serde(rename = "type")] kind: String, demo: bool, source: String, source_url: Option<String>, preview_url: Option<String>, updated_at: Option<String> }`, `ModDetail { #[serde(flatten)] summary: ModSummary, description: String, external: Option<GameBananaMeta>, github: Option<GithubMeta> }`, `GameBananaMeta { id: u64, credits: Vec<Credit>, preview_urls: Vec<String>, files: Vec<GbFile>, compatibility: Option<String> }`, `Credit { name, role: Option<String>, url: Option<String> }`, `GbFile { id: u64, name, size_bytes: u64, uploaded_at: Option<String>, download_url: String, sha256: Option<String>, ambiguous_layout: bool }`, `GithubMeta { repository, commit, license: Option<String>, builds: Vec<GithubBuild> }`, `GithubBuild { id: String, target: String, download: Option<GithubDownload> }`, `GithubDownload { path, size_bytes: u64, sha256: String, kind: String, member: Option<String>, tag: Option<String> }`. Tous les champs optionnels / listes en `#[serde(default)]` ; champs inconnus ignorés.
  - `pub struct CacheEntry { etag: Option<String>, fetched_at: i64, body: String }` + `fn is_fresh(&self, now: i64) -> bool` (`now - fetched_at < 300`)
  - `pub fn retry_delay(status: u16, retry_after: Option<&str>, attempt: u32) -> Option<std::time::Duration>`
  - `pub async fn mods_for_title(title_id: &str) -> Result<Vec<ModSummary>, String>`, `pub async fn detail(mod_id: &str) -> Result<ModDetail, String>` (revalidation forcée), `pub async fn all_games() -> Result<Vec<CatalogGame>, String>`
  - Cache : `emuworld_base_dir()/Cache/mods-catalog/<sha256 hex de l'URL>.json`.

- [ ] **Step 1: Vérifier les champs réels.** Lancer
  `curl -s -A 'EmuWorld/dev ModStore' -H 'X-Lichii-Catalog-Features: github-v1' 'https://lichii-api.zortos.me/api/v1/mods?type=cheats&limit=100'` puis le détail de 5 fiches cheats et 5 fiches `fps` ; noter les valeurs réelles de `download.kind` et le nom du champ qui porte la section de cheat (supposé `tag`). Corriger `GithubDownload` si besoin et coller deux réponses réelles (une GitHub cheat, une GameBanana) dans `src-tauri/src/mods/testdata/detail_github_cheat.json` et `detail_gamebanana.json`.
- [ ] **Step 2: Écrire les tests qui échouent** (dans `catalog.rs`, `mod tests`) :
  - `parses_real_details` : les deux fichiers `testdata` se désérialisent ; GitHub → `github.unwrap().builds[0].download.is_some()` ; GameBanana → `external.unwrap().files.len() >= 1`.
  - `unknown_fields_and_sources_are_tolerated` : JSON avec `"source":"newsource"`, un champ `"foo":1` et `"github":null` → `Ok`.
  - `title_id_validation` : `is_valid_title_id("0100152000022000")` vrai ; `"123"`, `"0100152000022G00"` faux.
  - `cache_freshness` : `CacheEntry{fetched_at:1000,..}.is_fresh(1299)` vrai, `is_fresh(1300)` faux.
  - `retry_policy` : `retry_delay(429, Some("7"), 0) == Some(7s)` ; `retry_delay(503, None, 1) == Some(2s)` ; `retry_delay(503, None, 3) == None` ; `retry_delay(429, Some("999"), 0) == Some(30s)` ; `retry_delay(400, None, 0) == None` ; `retry_delay(404, None, 0) == None`.
- [ ] **Step 3:** `cargo test --manifest-path src-tauri/Cargo.toml mods::catalog` → FAIL (module absent).
- [ ] **Step 4: Implémenter `catalog.rs`.** Un `reqwest::Client` (`OnceLock`) avec UA, `redirect::Policy::none()`, timeout 20 s ; `async fn get_json(url, force_revalidate: bool) -> Result<String, String>` : cache frais et pas forcé → corps du cache ; sinon `If-None-Match` ; 304 → met `fetched_at` à jour ; 200 → écrit le cache (`atomic_file::write`) ; erreurs selon `retry_delay`. Les appels sont séquentiels. `push_log` INFO à chaque liste (« Mods : N fiches pour <tid> »), WARN sur 429/5xx, ERROR sur échec final.
- [ ] **Step 5:** même commande → PASS.
- [ ] **Step 6: Commit** `feat(mods): client du catalogue Lichii (cache ETag, nouvelles tentatives)` + push.

### Task 2: Extraction d'archives limitée (ZIP, 7z, RAR)

**Files:**
- Create: `src-tauri/src/mods/archive.rs`, `src-tauri/src/mods/testdata/hello.rar` (créé une fois avec `"C:\Program Files\WinRAR\Rar.exe" a -ep1 hello.rar` sur un dossier `Mod/romfs/a.txt`, contenu `hello`)
- Modify: `src-tauri/Cargo.toml` (`unrar = "0.5"`), `src-tauri/src/lib.rs` (`archive_entry_path` devient `pub(crate)`)

**Interfaces:**
- Consumes: `crate::archive_entry_path(dest: &Path, name: &str) -> Option<PathBuf>`
- Produces: `pub struct Limits { pub max_compressed: u64, pub max_expanded: u64, pub max_entries: usize }`, `pub const LIMITS: Limits` (64 Mio, 256 Mio, 4 096), `pub enum Format { Zip, SevenZ, Rar }`, `pub fn sniff(path: &Path) -> Option<Format>` (octets magiques `PK\x03\x04`, `7z\xBC\xAF\x27\x1C`, `Rar!\x1A\x07`), `pub fn extract_limited(archive: &Path, dest: &Path, limits: &Limits) -> Result<u64 /*octets écrits*/, String>`.

- [ ] **Step 1: Tests qui échouent** (zip et 7z créés dans le test avec les crates `zip` / `sevenz-rust`, dans un dossier temporaire) :
  - `zip_extracts_inside_dest` ; `rar_fixture_extracts` (`testdata/hello.rar` → `Mod/romfs/a.txt` == `hello`) ; `sevenz_extracts_inside_dest`.
  - `refuses_parent_dir_entry` (`../evil.txt` → `Err`, rien d'écrit hors de `dest`) ; `refuses_absolute_and_drive_paths` (`/abs.txt`, `C:/x.txt`) ; `refuses_case_duplicates` (`a/B.txt` + `a/b.txt`) ; `refuses_symlink_entry` (zip unix avec mode `0o120777`) ; `refuses_too_many_entries` (`Limits{max_entries:2,..}`, 3 entrées) ; `refuses_expanded_overflow` (`max_expanded: 10`, entrée de 11 octets, compté sur les octets réellement écrits) ; `refuses_compressed_overflow` (fichier plus gros que `max_compressed`).
  - `sniff_by_magic_not_extension` (un ZIP nommé `.rar` → `Format::Zip` ; texte → `None`).
  - Sur refus, `dest` est vidé (pas d'archive à moitié extraite).
- [ ] **Step 2:** `cargo test … mods::archive` → FAIL.
- [ ] **Step 3: Implémenter.** ZIP : `enclosed_name()` + `archive_entry_path`, `is_symlink()`, refus si chiffré. 7z : `decompress_file_with_extract_fn` en comptant entrées et octets, refus de l'attribut Windows `0x400` (point de reparse). RAR : `unrar::Archive::new(p).open_for_processing()`, boucle `read_header()` ; refus de `is_split()` et des entrées chiffrées ; `extract_to(chemin vérifié)`. Pré-passe qui liste toutes les entrées et applique les refus **avant** d'écrire.
- [ ] **Step 4:** PASS, puis `npm run test:rust` (Linux CI : vérifier que `unrar` compile avec g++ sur le job Ubuntu).
- [ ] **Step 5: Commit** `feat(mods): extraction ZIP/7z/RAR avec limites et refus des chemins dangereux` + push.

### Task 3: Racines de mods dans une archive extraite

**Files:**
- Create: `src-tauri/src/mods/layout.rs`

**Interfaces:**
- Produces: `pub struct ModRoot { pub name: String, pub path: PathBuf }`, `pub fn find_mod_roots(extracted: &Path, title_id: &str) -> Result<Vec<ModRoot>, String>` (triées par `name`), `pub fn copy_payload(root: &Path, dest: &Path) -> std::io::Result<Vec<String>>` (copie `romfs/`, `exefs/`, `cheats/` en minuscules ; renvoie les chemins relatifs écrits).

Règles : un dossier est une racine s'il a un sous-dossier `romfs`, `exefs` ou `cheats` (casse ignorée). `atmosphere/contents/<TID>/` est déballé : la racine prend le nom du dossier au-dessus d'`atmosphere` (ou `"."` si c'est la racine de l'archive). Un `contents/<TID>` d'un **autre** Title ID → `Err("archive pour un autre jeu")`. Le nom d'une racine est son chemin relatif à `extracted` (`"."` si c'est `extracted` lui-même). Profondeur max 6.

- [ ] **Step 1: Tests qui échouent :** `single_root_at_top` ; `layout_unwraps_outer_folder_and_atmosphere_tree` (`Pack/atmosphere/contents/0100152000022000/romfs/x` → 1 racine) ; `several_variants_are_listed` (`30fps/exefs`, `60fps/exefs` → 2 racines `30fps`, `60fps`) ; `payload_names_are_case_insensitive` (`RomFS/`) puis `copy_payload` écrit `romfs/` ; `other_title_is_refused` ; `no_payload_gives_empty_list` (seulement `README.txt`) ; `romfslite_is_not_a_payload`.
- [ ] **Step 2:** FAIL. **Step 3:** implémenter. **Step 4:** PASS.
- [ ] **Step 5: Commit** `feat(mods): repérage des variantes dans une archive de mod` + push.

### Task 4: Patchs et cheats GitHub

**Files:**
- Create: `src-tauri/src/mods/github.rs`

**Interfaces:**
- Consumes: `catalog::{GithubBuild, GithubDownload}`
- Produces:
  - `pub fn raw_url(repository: &str, commit: &str, path: &str) -> String`
  - `pub enum PatchKind { Pchtxt, Ips, Cheat }` + `pub fn patch_kind(kind: &str) -> Option<PatchKind>` (valeurs relevées à la Tâche 1, Step 1 ; inconnu → `None` = lien seulement)
  - `pub fn target_path(build_id: &str, kind: &PatchKind) -> String` : `exefs/<ID MAJ>.pchtxt`, `exefs/<ID MAJ>.ips`, `cheats/<16 premiers MAJ>.txt`
  - `pub fn select_cheat_section(text: &str, tag: Option<&str>) -> Result<(String, String), String>` → (nom, texte de la section avec son en-tête)
  - `pub fn pchtxt_matches(text: &str, build_id: &str) -> bool` (`@nsobid-<id>` : comparaison en majuscules, zéros finaux retirés des deux côtés)
  - `pub fn enabled_line(build_id: &str, section: &str) -> String` → `format!("{}-<{} Cheat>", 16 premiers MAJ, section)`

- [ ] **Step 1: Tests qui échouent :**
  - `raw_url_encodes_each_segment` : `raw_url("Kenji-NX/switch-pchtxt-mods","13f0e65","Metroid Dread/010093801237C000/1008p/exefs/2.1.0.pchtxt")` == `"https://raw.githubusercontent.com/Kenji-NX/switch-pchtxt-mods/13f0e65/Metroid%20Dread/010093801237C000/1008p/exefs/2.1.0.pchtxt"`.
  - `target_paths` : `target_path("646761f643afebb379edd5e6a5151af2cef93dc1000000000000000000000000", &Ips)` == `"exefs/646761F643AFEBB379EDD5E6A5151AF2CEF93DC1000000000000000000000000.ips"` ; cheat → `"cheats/646761F643AFEBB3.txt"`.
  - `cheat_section_by_tag` (deux sections, tag = 2ᵉ → seulement elle) ; `cheat_without_tag_needs_one_section` (deux sections sans tag → `Err`) ; `cheat_rejects_duplicates_master_and_bad_words` (`[A]` deux fois, section `{Master}`, mot `0400000G`).
  - `pchtxt_build_check` : `@nsobid-646761F643AFEBB3...` vs id avec zéros finaux → vrai ; autre id → faux.
  - `enabled_line_matches_ryubing` : `enabled_line("a71ec0b9ff4f54cb", "Increase Speed")` == `"A71EC0B9FF4F54CB-<Increase Speed Cheat>"`.
- [ ] **Step 2:** FAIL. **Step 3:** implémenter (`urlencoding::encode` par segment). **Step 4:** PASS.
- [ ] **Step 5: Commit** `feat(mods): patchs et cheats GitHub au format Ryubing` + push.

### Task 5: Téléchargement vérifié

**Files:**
- Create: `src-tauri/src/mods/download.rs`

**Interfaces:**
- Produces: `pub enum Origin { Github, GameBanana }`, `pub fn source_url_allowed(origin: &Origin, url: &str) -> bool` (GitHub : préfixe `https://raw.githubusercontent.com/` ; GameBanana : préfixe `https://gamebanana.com/dl/`), `pub fn redirect_allowed(origin: &Origin, url: &reqwest::Url) -> bool`, `pub fn verify_file(path: &Path, size: u64, sha256: Option<&str>) -> Result<String /*sha hex*/, String>`, `pub async fn fetch_verified(url: &str, origin: Origin, size: u64, sha256: Option<&str>, dest: &Path, on_progress: &(dyn Fn(u64, u64) + Send + Sync)) -> Result<String, String>`.

- [ ] **Step 1: Tests qui échouent :** `github_never_redirects` ; `gamebanana_redirects_only_to_its_hosts` (`https://files.gamebanana.com/x` vrai, `http://files.gamebanana.com/x` faux, `https://evilgamebanana.com/x` faux, `https://gamebanana.com.evil.io/x` faux) ; `source_urls_are_checked` ; `verify_checks_size_then_sha` (bonne taille + mauvais SHA → `Err` ; `None` → `Ok(sha calculé)` ; taille différente → `Err`).
- [ ] **Step 2:** FAIL. **Step 3:** implémenter : client dédié (UA du catalogue, `redirect::Policy::custom` qui appelle `redirect_allowed`, max 5 sauts), flux écrit dans `dest`, arrêt dès que les octets dépassent `size`, puis `verify_file`. Fichier supprimé sur toute erreur. `push_log` début / fin (taille, durée) / erreur (sans URL signée : seulement l'hôte).
- [ ] **Step 4:** PASS. **Step 5: Commit** `feat(mods): téléchargement vérifié (taille, SHA-256, redirections limitées)` + push.

### Task 6: Manifeste et détection des mises à jour

**Files:**
- Create: `src-tauri/src/mods/manifest.rs`

**Interfaces:**
- Consumes: `catalog::{ModDetail, GithubMeta}`
- Produces: `pub const FILE: &str = ".emuworld-mod.json"`, `#[derive(Serialize, Deserialize, Clone)] pub struct Manifest { source: String, mod_id: String, title_id: String, name: String, author: Option<String>, source_url: Option<String>, version: String, file_id: Option<u64>, file_name: Option<String>, file_uploaded_at: Option<String>, variant: Option<String>, cheats: Vec<CheatEntry>, installed_at: String, files: Vec<String> }`, `CheatEntry { name: String, enabled_line: String }`, `pub fn read(dir: &Path) -> Option<Manifest>`, `pub fn write(dir: &Path, m: &Manifest) -> std::io::Result<()>`, `pub fn github_version(meta: &GithubMeta) -> String` (SHA-256 hex de `commit` + pour chaque build avec `download`, trié par id : `id|path|member|tag`), `pub fn gamebanana_version(file_id: u64, sha_hex: &str) -> String` (`"{file_id}-{16 premiers}"`), `pub fn update_available(m: &Manifest, d: &ModDetail) -> bool`.

- [ ] **Step 1: Tests qui échouent :** `github_version_changes_with_commit_member_or_tag` ; `github_update_when_version_differs` ; `gamebanana_update_when_file_removed` ; `gamebanana_update_when_newer_file` (`uploaded_at` plus récent que `file_uploaded_at`) ; `gamebanana_no_update_when_same_file` ; `manifest_roundtrip`.
- [ ] **Step 2:** FAIL. **Step 3:** implémenter. **Step 4:** PASS. **Step 5: Commit** `feat(mods): manifeste des mods installés et détection des mises à jour` + push.

### Task 7: Ryubing — dossiers, activation, installation, désinstallation

**Files:**
- Create: `src-tauri/src/mods/ryubing.rs`
- Modify: `src-tauri/src/lib.rs` (`mod tests` : un test de survie à la mise à jour)

**Interfaces:**
- Consumes: `manifest::{Manifest, read, write}`, `crate::atomic_file::write`, `crate::executable_dir` (rendre `pub(crate)`)
- Produces:
  - `pub struct Ryubing { pub base: PathBuf }`, `pub fn locate(emulators_dir: &Path, executable_name: &str) -> Option<Ryubing>` (dossier `ryubing` absent → `None` ; sinon `portable/` à côté de l'exe s'il existe, sinon `%APPDATA%/Ryujinx` — Linux `dirs::config_dir()/Ryujinx` — comme `netplay::ryubing_config_path`)
  - `impl Ryubing { pub fn contents_dir(&self, tid: &str) -> PathBuf /* base/mods/contents/<tid min> */, pub fn mods_json(&self, tid) -> PathBuf /* base/games/<tid min>/mods.json */, pub fn enabled_txt(&self, tid) -> PathBuf, pub fn staging_dir(&self) -> PathBuf /* base/.emuworld-staging */ }`
  - `pub fn set_mod_enabled(&self, tid, mod_dir: &Path, name: &str, enabled: bool) -> std::io::Result<()>` (édite via `serde_json::Value`, garde les autres entrées et champs)
  - `pub fn set_cheat_lines(&self, tid, add: &[String], remove: &[String]) -> std::io::Result<()>` (garde les autres lignes, pas de doublon)
  - `#[derive(Serialize, Clone)] pub struct InstalledMod { folder: String, name: String, manifest: Option<Manifest>, enabled: bool, cheats: Vec<CheatState> }`, `CheatState { name: String, enabled: bool }`
  - `pub fn installed(&self, tid) -> Vec<InstalledMod>` (sous-dossiers de `contents_dir` sauf `cheats` ; `enabled` lu dans `mods.json`, absent = vrai ; cheats = ceux du manifeste, cochés si leur ligne est dans `enabled.txt`)
  - `pub fn folder_name(name: &str, mod_id: &str) -> String` (caractères sûrs, 48 max, suffixe ` [<8 hexa du SHA-256 de mod_id>]`)
  - `pub fn install_from_staging(&self, tid, staged: &Path, folder: &str) -> Result<PathBuf, String>` : cible existante **avec** manifeste du même `mod_id` → l'ancienne est renommée `…​.old`, la nouvelle mise en place, l'ancienne supprimée, et l'état `Enabled` / les lignes de cheats du manifeste précédent reportés ; cible sans manifeste → `Err`, rien touché ; en cas d'échec, l'ancien dossier est remis.
  - `pub fn uninstall(&self, tid, folder: &str) -> Result<(), String>` (manifeste obligatoire ; retire le dossier, son entrée `mods.json`, ses lignes `enabled.txt`)

- [ ] **Step 1: Tests qui échouent** (dossiers temporaires, jamais le vrai `%APPDATA%`) :
  - `locate_prefers_portable_folder` ; `locate_none_when_not_installed`.
  - `mods_json_path_has_ryubing_form` : après `set_mod_enabled(…, false)`, l'entrée `Path` == `mod_dir.to_string_lossy()` sans `\\?\` ni séparateur final, `Enabled == false`, et une entrée tierce préexistante est conservée.
  - `installed_reads_enabled_state_from_ryubing` : `mods.json` écrit à la main avec `Enabled:false` → `installed()[0].enabled == false` ; mod absent du fichier → `true`.
  - `cheat_lines_are_added_and_removed_without_touching_others`.
  - `hand_added_folder_is_listed_without_manifest_and_never_uninstalled` (`uninstall` → `Err`, dossier intact).
  - `update_keeps_enabled_state_and_cheats`.
  - `failed_update_keeps_previous_mod_and_cleans_staging` : `staged` inexistant/illisible → `Err`, ancien dossier et manifeste intacts, rien qui finit par `.old`.
  - Dans `lib.rs` : `ryubing_mods_survive_an_update` : `carry_over_user_files` sur un ancien dossier avec `portable/mods/contents/0100…/Mod/romfs/a.txt` et `portable/games/0100…/mods.json` → les deux présents dans le nouveau.
- [ ] **Step 2:** FAIL. **Step 3:** implémenter. **Step 4:** PASS.
- [ ] **Step 5: Commit** `feat(mods): mods Ryubing (activation mods.json, cheats, installation sûre)` + push.

### Task 8: Title ID d'un jeu

**Files:**
- Create: `src-tauri/src/mods/title_id.rs`
- Modify: `src-tauri/src/lib.rs` (`extract_title_id`, `resolve_title_id` deviennent `pub(crate)`)

**Interfaces:**
- Produces: `pub fn from_nsp(path: &Path) -> Option<String>` (en-tête PFS0 : `"PFS0"`, `u32` nb fichiers ≤ 1024, `u32` taille de table ≤ 64 Kio, 4 octets réservés, entrées de 0x18 octets dont le `u32` à +0x10 est l'offset du nom ; premier nom en `.tik` dont les 16 premiers caractères sont hexa → ces 16 en majuscules), `pub fn for_rom(path: &str, name: &str, links: &HashMap<String, String>) -> Option<String>` (ordre : lien mémorisé → `extract_title_id(name)` → `resolve_title_id(name)` → `from_nsp` si extension `nsp` ; résultat gardé seulement s'il passe `is_valid_title_id` et commence par `01`), `pub fn load_links() -> HashMap<String, String>`, `pub fn save_link(rom_path: &str, title_id: &str) -> Result<(), String>` (fichier `emuworld_base_dir()/mods-title-links.json`, écrit avec `atomic_file::write`).

- [ ] **Step 1: Tests qui échouent :** `reads_title_id_from_nsp_ticket` (PFS0 construit dans le test avec `0100152000022000000000000000000a.tik`) ; `nsp_without_ticket_gives_none` ; `garbage_file_gives_none` (et un en-tête annonçant 10⁶ fichiers → `None` sans lire plus) ; `file_name_wins_over_nsp` ; `links_are_remembered_per_rom_path` (via une variante de `load_links/save_link` qui prend le chemin du fichier en paramètre, pour le test).
- [ ] **Step 2:** FAIL. **Step 3:** implémenter. **Step 4:** PASS. **Step 5: Commit** `feat(mods): Title ID lu dans le ticket des .nsp et associations mémorisées` + push.

### Task 9: Commandes Tauri et déroulé de l'installation

**Files:**
- Modify: `src-tauri/src/mods/mod.rs`, `src-tauri/src/lib.rs` (`generate_handler!`, ligne ~8046)

**Interfaces:**
- Consumes: tout ce qui précède.
- Produces (commandes `#[tauri::command]`, arguments camelCase côté JS) :
  - `mods_overview(rom_path: String, rom_name: String) -> ModsOverview { title_id: Option<String>, ryubing_installed: bool }`
  - `mods_link_title(rom_path: String, title_id: String) -> Result<(), String>` (refuse un id invalide)
  - `mods_search_games(query: String) -> Result<Vec<CatalogGame>, String>` (nom contenant la requête, casse ignorée, 30 max)
  - `mods_list(title_id: String) -> Result<ModsList { catalog: Vec<ModSummary>, installed: Vec<InstalledMod>, updates: Vec<String> /* folders */ }, String>` (`catalog` sans les fiches `demo: true` ; `updates` : `detail` de chaque mod installé avec manifeste, un par un)
  - `mods_detail(mod_id: String) -> Result<ModDetail, String>`
  - `mods_install(title_id: String, mod_id: String, file_id: Option<u64>, app_handle) -> Result<InstallStep, String>`
  - `mods_choose_variant(staging_id: String, variant: String) -> Result<InstallStep, String>`, `mods_cancel_install(staging_id: String)`
  - `mods_set_enabled(title_id, folder, enabled: bool) -> Result<(), String>`, `mods_set_cheat(title_id, folder, cheat: String, enabled: bool) -> Result<(), String>`, `mods_uninstall(title_id, folder) -> Result<(), String>`
  - `#[serde(tag = "status", rename_all = "snake_case")] enum InstallStep { Installed { installed: InstalledMod }, ChooseVariant { staging_id: String, variants: Vec<String>, preselected: Option<String> }, LinkOnly { reason: String, source_url: Option<String> } }`
  - Événement `mods-progress` : `{ mod_id: String, stage: "download" | "extract" | "install", done: u64, total: u64 }`
  - Fonction testable sans réseau : `fn finish_from_extracted(ry: &Ryubing, tid: &str, base: Manifest, extracted: &Path, variant: Option<&str>, previous_variant: Option<&str>) -> Result<InstallStep, String>`

Déroulé : `mods_install` revalide `detail` ; `demo: true` ou source autre que `github` / `gamebanana` → `LinkOnly` ; GitHub : chaque build avec `download` et `patch_kind` connu, téléchargé une fois par `path` (≤ 2 Mio si non ZIP, sinon ZIP ≤ 64 Mio puis seul `member` lu, ≤ 2 Mio), contrôles `pchtxt_matches` / `select_cheat_section`, écrit à `target_path` dans un dossier de préparation ; builds en échec ignorés (WARN), aucun réussi → `Err` ; cheats ajoutés au manifeste et **activés**. GameBanana : fichier choisi (`file_id`, sinon le seul), format via `sniff` (inconnu → `LinkOnly`), taille > 64 Mio → `LinkOnly` ; extraction dans `staging_dir()/<id>` ; `finish_from_extracted` : 0 racine → `LinkOnly("format non reconnu")`, 1 racine (et pas `ambiguous_layout`) → installe, sinon `ChooseVariant` (préparation gardée en mémoire, `preselected` = variante précédente si présente). Cheats d'une archive : toutes les sections listées dans le manifeste, **aucune** ligne ajoutée à `enabled.txt`. Toute erreur supprime la préparation. Chaque commande : `push_log` à l'entrée, `log_action("Mods : installer <nom>", &result, …)` à la fin.

- [ ] **Step 1: Tests qui échouent** (`mod tests` de `mods/mod.rs`) : `unknown_source_and_demo_are_link_only` (fonction pure `fn install_route(d: &ModDetail) -> Result<Route, InstallStep>` qui choisit GitHub / GameBanana / `LinkOnly`) ; `one_root_installs_directly` ; `several_roots_ask_for_a_variant_with_previous_preselected` ; `no_root_is_link_only` ; `archive_cheats_are_installed_unchecked` ; `staging_is_removed_after_error`.
- [ ] **Step 2:** FAIL. **Step 3:** implémenter + enregistrer les 11 commandes dans `generate_handler!`. **Step 4:** PASS, `npm run test:rust` vert.
- [ ] **Step 5: Commit** `feat(mods): commandes Tauri du mod store Switch` + push.

### Task 10: Fenêtre « Mods »

**Files:**
- Create: `src/ModsModal.tsx`, `src/ModsModal.test.tsx`
- Modify: `src/i18n/fr.ts`, `src/i18n/en.ts` (section `mods`), `src/test/tauriMock.ts` (handlers par défaut : `mods_overview → { title_id: null, ryubing_installed: false }`, `mods_list → { catalog: [], installed: [], updates: [] }`, `mods_search_games → []`, `mods_detail → { id: "x", title_ids: [], name: "", summary: null, author: null, type: "fps", demo: false, source: "github", source_url: null, preview_url: null, updated_at: null, description: "", external: null, github: null }`, `mods_install → { status: "link_only", reason: "", source_url: null }`, `mods_choose_variant` idem, `mods_cancel_install / mods_set_enabled / mods_set_cheat / mods_uninstall / mods_link_title → null`), `src/App.css` (styles dans le style v3 des autres fenêtres), `src-tauri/tauri.conf.json` (`img-src` + `https://images.gamebanana.com`)

**Interfaces:**
- Consumes: les commandes de la Tâche 9 (formes exactes ci-dessus).
- Produces: `export function ModsModal(props: { rom: { name: string; path: string; console: string }; t: (key: string, params?: Record<string, string | number>) => string; onClose: () => void; onOpenEmulators: () => void; onNotify: (message: string, type?: "success" | "error" | "info") => void })`.

Comportement : à l'ouverture `mods_overview` ; Ryubing absent → message + bouton « Installer Ryubing » qui appelle `onOpenEmulators` ; pas de Title ID → champ de recherche (`mods_search_games`), choix → `mods_link_title` puis liste. Le Title ID trouvé est affiché en haut avec un bouton « Changer » qui rouvre la recherche. Sinon `mods_list` : filtres par type, recherche locale, chaque fiche avec nom, auteur, source, lien source (ouvert avec l'aide déjà utilisée par l'app pour les liens externes), aperçu `<img loading="lazy">`, badge « compatibilité non vérifiée ». Détail d'une fiche (`mods_detail` à la demande) : description, crédits GameBanana (`external.credits`), liste déroulante quand il y a plusieurs fichiers. Bouton Installer → `mods_install` ; `choose_variant` → écran de choix (radio + Installer / Annuler → `mods_choose_variant` / `mods_cancel_install`) ; `link_only` → lien source en action principale + raison. Barre de progression via `listen("mods-progress")`. Mods installés : interrupteur (`mods_set_enabled`), cases des cheats (`mods_set_cheat`), Désinstaller (`mods_uninstall`, confirmation), badge « Mise à jour » + bouton (`mods_install`) si le dossier est dans `updates`. Section « Ajoutés à la main » sans boutons. Pied : « Catalogue : Lichii Mod Store ↗ ». Tous les boutons, champs et cases ont `gamepad-nav-item`.

- [ ] **Step 1: Tests qui échouent** (`ModsModal.test.tsx`, même modèle que `SaveStatesModal.test.tsx`, vraies chaînes FR) : `shows_ryubing_missing_message` ; `missing_title_id_offers_search_and_links` ; `lists_mods_with_author_and_source_link` ; `filters_by_type` ; `install_shows_installed_state` ; `variant_choice_calls_choose_variant` ; `link_only_makes_source_the_main_action` ; `update_badge_reinstalls` ; `hand_added_mods_have_no_buttons` ; `cheat_checkbox_calls_set_cheat` ; `every_button_is_gamepad_navigable` (tous les `button`, `input`, `select` de la fenêtre ont la classe `gamepad-nav-item`).
- [ ] **Step 2:** `npm test -- ModsModal` → FAIL.
- [ ] **Step 3:** implémenter + clés i18n FR/EN.
- [ ] **Step 4:** `npm test` → PASS (y compris `i18n.test.ts`).
- [ ] **Step 5: Commit** `feat(mods): fenêtre Mods (catalogue, variantes, activation, mises à jour)` + push.

### Task 11: Branchement dans l'app, changelog, vérification finale

**Files:**
- Modify: `src/App.tsx` (état `modsRom`, entrée « Mods » dans le menu clic droit ~ligne 9376 et dans le menu manette ~ligne 9105, **seulement si `rom.console === "Nintendo Switch"`**, rendu `<ModsModal>` à côté de `SaveStatesModal`, `onOpenEmulators` → page `emulators`), `src/i18n/*.ts` (`gameMenu.mods`), `src/App.test.tsx`, `src/changelog.ts`, `scratch/plan.md`

- [ ] **Step 1: Tests qui échouent** (`App.test.tsx`) : `game_menu_offers_mods_for_switch_games_only` (une ROM `console: "Nintendo Switch"` ajoutée aux données de test → entrée présente ; ROM NES → absente) ; `mods_entry_opens_the_window`.
- [ ] **Step 2:** FAIL. **Step 3:** implémenter. **Step 4:** PASS.
- [ ] **Step 5: Changelog** : 3.3.0 est publiée (tag `v3.3.0`) → ouvrir une entrée `3.4.0` (date du jour) avec : « 🧩 Mods Switch : dans le menu d'un jeu Switch, une fenêtre « Mods » installe en un clic les patchs 60 FPS, résolution, cheats et mods GameBanana du catalogue Lichii dans Ryubing, avec activation, mises à jour et désinstallation ». Mettre la version de `tauri.conf.json` à `3.4.0` seulement si `changelog.test.ts` l'exige (sinon laisser la version au moment de la release).
- [ ] **Step 6:** `npm run test:all` → tout vert.
- [ ] **Step 7: Essai réel** (Windows) : `npm run tauri dev`, Ryubing installé par EmuWorld, un jeu Switch : installer un patch GitHub, un mod GameBanana ZIP et un RAR, un cas à variantes, désactiver un mod puis vérifier dans « Gérer les mods » de Ryubing, désinstaller. Noter ce qui n'a pas pu être essayé (par ex. pas de jeu possédé) dans le message final.
- [ ] **Step 8: Commit** `feat(mods): entrée Mods dans le menu des jeux Switch` + push ; cocher la ligne dans `scratch/plan.md`.
