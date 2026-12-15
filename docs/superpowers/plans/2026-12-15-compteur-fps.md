# Compteur de FPS des émulateurs — plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Un réglage à trois états dans Paramètres (Ne pas toucher / Activé / Désactivé) qui, juste avant chaque lancement, active ou coupe le compteur de FPS intégré de l'émulateur lancé.

**Architecture:** Un module Rust `fps_counter.rs` regroupe des fonctions pures : chemin du fichier de config de chaque émulateur, et transformation du texte (INI, bitmask PPSSPP, XML Cemu, YAML RPCS3). Il fournit aussi une fonction `apply` qui lit et écrit le fichier sans jamais le créer. `launch_game` l'appelle quand `AppConfig.fps_counter` vaut `Some(_)`. Pour RetroArch, la clé `fps_show` rejoint `retroarch_launch_settings`. Côté interface, le réglage s'affiche comme celui du rembobinage.

**Tech Stack:** Rust (Tauri v2, crate `dirs`), React 19 + TypeScript, Vitest.

**Spec:** `docs/superpowers/specs/2026-12-15-compteur-fps-design.md`

## Global Constraints

- **Fichiers et réglages** : exactement ceux du tableau de la spec, sous Windows et sous Linux.
- **« Ne pas toucher »** (`None`) : aucune lecture ni écriture de fichier.
- **Fichier de config absent** : il n'est jamais créé, sauf `retroarch.cfg`, déjà écrit aujourd'hui. On écrit un log INFO et le lancement continue.
- **Bloc XML `<Overlay>` (Cemu) ou YAML `Performance Overlay:` (RPCS3) absent** : le fichier n'est pas modifié, avec un log WARN.
- **Seule la ligne du compteur change** : toutes les autres lignes gardent leur contenu.
- **Fichiers avec BOM UTF-8** : le BOM est retiré à la lecture, comme le fait `netplay::read_ini`.
- **Logs** : `push_log` pour chaque changement (fichier touché), pour un fichier absent (INFO) et pour un échec de lecture ou d'écriture (WARN). Un échec n'empêche jamais le lancement.
- **i18n** : clés FR et EN ; boutons `gamepad-nav-item`.
- **Branche** : `compteur-fps`.
- **CRLF** : `src/App.tsx` est en CRLF. Le stager avec `git -c core.autocrlf=false add` et garder ses fins de ligne.

## Review Focus

1. Un fichier aux fins de ligne CRLF (Windows) reste lisible : seule la valeur du compteur change, aucune ligne n'est fusionnée ni perdue.
2. Une clé du même nom dans un autre bloc n'est pas touchée :
   - `Enabled:` d'un autre bloc YAML de RPCS3 ;
   - `<FPS>` hors de `<Overlay>` chez Cemu ;
   - `ShowFPS` dans une autre section INI.
3. Un émulateur jamais ouvert (fichier absent) se lance normalement et aucun fichier n'est créé.
4. PPSSPP : activer ou couper le compteur garde les autres drapeaux de `iShowStatusFlags` (vitesse, batterie).
5. Le réglage « Ne pas toucher » ne lit ni n'écrit rien, y compris pour RetroArch (`fps_show` absent des réglages écrits).

---

### Task 1: Module `fps_counter` et branchement au lancement (Rust)

**Files:**
- Create: `src-tauri/src/fps_counter.rs`
- Modify: `src-tauri/src/lib.rs` (`mod fps_counter;` après `mod perf;`, champ `AppConfig.fps_counter`, `retroarch_launch_settings`, `launch_game`, ligne de log de `save_config`, tests)

**Interfaces:**
- Produces:
  ```rust
  pub struct Dirs { pub appdata: PathBuf, pub local_appdata: PathBuf, pub documents: PathBuf, pub config: PathBuf, pub data: PathBuf }
  pub fn config_file(emu_id: &str, exe_dir: &Path, os: &str, dirs: &Dirs) -> Option<PathBuf>   // None: emulator not handled here
  pub fn with_fps(emu_id: &str, text: &str, on: bool) -> Option<String>                       // None: unsupported, or XML/YAML block missing
  pub fn apply_with(emu_id: &str, exe_dir: &Path, os: &str, dirs: &Dirs, on: bool) -> Option<PathBuf> // Some(path) when written
  pub fn apply(emu_id: &str, exe_path: &Path, on: bool)                                         // real Dirs from the `dirs` crate + std::env::consts::OS
  ```
  - `AppConfig.fps_counter: Option<bool>` avec `#[serde(default)]`, et `None` dans `Default`.
  - `retroarch_launch_settings(rewind: Option<bool>, fps: Option<bool>)` ajoute `("fps_show", "true"|"false")` quand `fps` vaut `Some`.
- Emulator ids traités par le module : `dolphin`, `pcsx2`, `duckstation`, `ppsspp`, `cemu`, `rpcs3`.

- [ ] **Step 1: Write the failing tests** (in `fps_counter.rs`, `#[cfg(test)] mod tests`, temp dirs only)

```rust
#[test]
fn ini_emulators_get_their_fps_line() {
    let d = with_fps("dolphin", "[Settings]\r\nShowFPS = False\r\nWidescreenHack = True\r\n[Hacks]\r\nShowFPS = False\r\n", true).unwrap();
    assert!(d.contains("[Settings]\nShowFPS = True\nWidescreenHack = True"));
    assert!(d.contains("[Hacks]\nShowFPS = False"));
    assert!(with_fps("pcsx2", "[EmuCore/GS]\nOsdShowFPS = false\n", true).unwrap().contains("OsdShowFPS = true"));
    assert!(with_fps("duckstation", "[Display]\nShowFPS = true\n", false).unwrap().contains("ShowFPS = false"));
    assert!(with_fps("duckstation", "\u{feff}[Main]\nX = 1\n", true).unwrap().contains("[Display]\nShowFPS = true"));
    assert_eq!(with_fps("mgba", "", true), None);
}

#[test]
fn ppsspp_keeps_its_other_status_flags() {
    assert!(with_fps("ppsspp", "[Graphics]\niShowStatusFlags = 4\n", true).unwrap().contains("iShowStatusFlags = 6"));
    assert!(with_fps("ppsspp", "[Graphics]\niShowStatusFlags = 6\n", false).unwrap().contains("iShowStatusFlags = 4"));
    assert!(with_fps("ppsspp", "[Graphics]\nFrameSkip = 0\n", true).unwrap().contains("iShowStatusFlags = 2"));
}

#[test]
fn cemu_fps_is_set_inside_the_overlay_block_only() {
    let xml = "<content>\r\n  <Overlay>\r\n    <Position>1</Position>\r\n    <FPS>false</FPS>\r\n  </Overlay>\r\n  <Notification>\r\n    <FPS>false</FPS>\r\n  </Notification>\r\n</content>\r\n";
    let out = with_fps("cemu", xml, true).unwrap();
    assert!(out.contains("<Overlay>\r\n    <Position>1</Position>\r\n    <FPS>true</FPS>\r\n  </Overlay>"));
    assert!(out.contains("<Notification>\r\n    <FPS>false</FPS>"));
    let no_fps = with_fps("cemu", "<content>\n  <Overlay>\n    <Position>1</Position>\n  </Overlay>\n</content>\n", true).unwrap();
    assert!(no_fps.contains("<FPS>true</FPS>\n  </Overlay>"));
    assert_eq!(with_fps("cemu", "<content></content>", true), None);
}

#[test]
fn rpcs3_switches_its_performance_overlay_only() {
    let yml = "Video:\r\n  Performance Overlay:\r\n    Enabled: false\r\n    Enable Framerate Graph: false\r\n  Shader Loading Dialog:\r\n    Enabled: false\r\nNet:\r\n  Enabled: false\r\n";
    let out = with_fps("rpcs3", yml, true).unwrap();
    assert!(out.contains("Performance Overlay:\r\n    Enabled: true\r\n    Enable Framerate Graph: false"));
    assert!(out.contains("Shader Loading Dialog:\r\n    Enabled: false"));
    assert!(out.contains("Net:\r\n  Enabled: false"));
    assert_eq!(with_fps("rpcs3", "Video:\n  Renderer: Vulkan\n", true), None);
}

#[test]
fn config_files_are_found_on_windows_and_linux() {
    // temp exe_dir + Dirs pointing into the temp dir
    // pcsx2: exe_dir/inis/PCSX2.ini when exe_dir/portable.ini (or portable.txt) exists, else documents/PCSX2/inis/PCSX2.ini; linux: config/PCSX2/inis/PCSX2.ini
    // duckstation: exe_dir/settings.ini when it (or exe_dir/portable.txt) exists, else local_appdata/DuckStation/settings.ini; linux: data/duckstation/settings.ini
    // dolphin: netplay::dolphin_user_dir(exe_dir, appdata, documents)/Config/GFX.ini; linux: config/dolphin-emu/GFX.ini
    // ppsspp: netplay::ppsspp_memstick(exe_dir, documents)/PSP/SYSTEM/ppsspp.ini; linux: config/ppsspp/PSP/SYSTEM/ppsspp.ini
    // cemu: exe_dir/portable/settings.xml when exe_dir/portable is a dir, else appdata/Cemu/settings.xml; linux: config/Cemu/settings.xml
    // rpcs3: exe_dir/config/config.yml; linux: config/rpcs3/config.yml
    // "mgba" / "retroarch" -> None
}

#[test]
fn apply_rewrites_an_existing_config_and_never_creates_one() {
    // dirs in a temp dir; os = "linux"
    // no file: apply_with("dolphin", …, true) == None and config/dolphin-emu/GFX.ini does not exist
    // file "[Settings]\nShowFPS = False\n": apply_with returns Some(path), file now contains "ShowFPS = True"
    // cemu file without <Overlay>: apply_with == None and the file is byte-for-byte unchanged
}
```

In `lib.rs` `mod tests`:

```rust
#[test]
fn retroarch_fps_follows_the_setting() {
    let fps = |s: Option<bool>| super::retroarch_launch_settings(None, s).into_iter().find(|(k, _)| *k == "fps_show").map(|(_, v)| v);
    assert_eq!(fps(None), None);
    assert_eq!(fps(Some(true)), Some("true"));
    assert_eq!(fps(Some(false)), Some("false"));
}

#[test]
fn config_without_fps_field_still_loads() {
    let old = r#"{"roms_directory":"D:\\Roms","emulators_directory":"C:\\Emu","covers_directory":"C:\\Covers"}"#;
    let cfg: super::AppConfig = serde_json::from_str(old).unwrap();
    assert_eq!(cfg.fps_counter, None);
}
```

Fill in the two commented tests with real assertions covering every line of their comments.

- [ ] **Step 2: Run them to verify they fail**

Run: `cd src-tauri && cargo test fps 2>&1 | tail -20`
Expected: compile errors (`fps_counter` module, `fps_counter` field, 2-argument `retroarch_launch_settings` missing).

- [ ] **Step 3: Implement `fps_counter.rs` and the wiring**
  - **INI emulators** : passer par `crate::netplay::set_ini_values`, après retrait du BOM. Il réécrit les fins de ligne en `\n`, ce que Dolphin, PCSX2, DuckStation et PPSSPP acceptent.
  - **PPSSPP** : lire la valeur actuelle de `iShowStatusFlags` dans `[Graphics]` (0 si absente) et faire `| 2` ou `& !2`.
  - **Cemu (XML) et RPCS3 (YAML)** : transformation ligne par ligne qui garde la fin de ligne de chaque ligne.
    - Cemu : chercher `<FPS>` entre `<Overlay>` et `</Overlay>`. S'il manque, l'insérer avant `</Overlay>` avec l'indentation de la ligne précédente.
    - RPCS3 : chercher `Enabled:` à l'indentation directement plus profonde que `Performance Overlay:`, avant la ligne suivante d'indentation inférieure ou égale.
  - **`apply_with`** : lit le fichier. S'il est absent, log INFO `FPS: config de {emu} absente ({path}), rien changé` et `None`. Si `with_fps` renvoie `None`, log WARN `FPS: format inattendu pour {emu} ({path}), rien changé`. Sinon écrit le fichier et log INFO `FPS: compteur {activé|désactivé} pour {emu} ({path})`. Un échec d'écriture donne un log WARN.
  - **`apply`** : construit `Dirs` avec `dirs::data_dir()` (appdata), `dirs::data_local_dir()`, `dirs::document_dir()`, `dirs::config_dir()` et `dirs::data_dir()` (XDG). Il passe `exe_path.parent()` et `std::env::consts::OS`.
  - **`launch_game`** :
    - branche RetroArch : `retroarch_launch_settings(config.retroarch_rewind, config.fps_counter)`, plus une ligne INFO quand `fps_counter` vaut `Some` ;
    - branche `else` : `if let Some(on) = config.fps_counter { fps_counter::apply(&effective_id, &exe_path, on); }` avant le `match`.
  - **Log de `save_config`** : ajouter `compteur FPS: {:?}`.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cd src-tauri && cargo test 2>&1 | tail -5`
Expected: all pass, no warnings.

- [ ] **Step 5: Commit**

```bash
git add -- src-tauri/src/fps_counter.rs src-tauri/src/lib.rs
git commit -m "feat(fps): turn the emulators' own FPS counter on or off before launch"
```

### Task 2: Réglage « Compteur de FPS » dans Paramètres

**Files:**
- Modify: `src/App.tsx`
  - interface `AppConfig` : `fps_counter?: boolean | null;` ;
  - nouveau `settings__group` placé juste avant le groupe RetroArch : titre `t("settings.inGame")`, icône `Gamepad2`. Il contient un `settings__field` calqué sur celui du rembobinage, avec la clé `fps_counter`.
- Modify: `src/i18n/fr.ts`, `src/i18n/en.ts` (section `settings`)
- Test: `src/App.test.tsx`

**Interfaces:**
- Consumes: `AppConfig.fps_counter` (Task 1), saved with `save_config` like `retroarch_rewind`.

i18n keys:

| key | FR | EN |
|---|---|---|
| `settings.inGame` | En jeu | In game |
| `settings.fpsCounter` | Compteur de FPS | FPS counter |
| `settings.fpsCounterDesc` | Affiche le compteur d'images par seconde de l'émulateur pendant le jeu. Appliqué au prochain lancement pour RetroArch, Dolphin, PCSX2, DuckStation, PPSSPP, Cemu et RPCS3. Ryubing, Azahar et Xenia l'affichent déjà dans leur fenêtre. | Shows the emulator's frames-per-second counter while you play. Applied at the next launch for RetroArch, Dolphin, PCSX2, DuckStation, PPSSPP, Cemu and RPCS3. Ryubing, Azahar and Xenia already show it in their window. |
| `settings.fpsUnchanged` | Ne pas toucher | Leave as is |

Buttons: `settings.fpsUnchanged` / `settings.on` / `settings.off`.

- [ ] **Step 1: Write the failing test** (next to `describe("RetroArch rewind setting")`)

```tsx
describe("FPS counter setting", () => {
  it("saves the choice in the config, and can leave the emulators alone again", async () => {
    const { container, backend } = await renderApp();
    navTo(container, "Réglages");
    const field = (await screen.findByText("Compteur de FPS")).closest(".settings__field") as HTMLElement;
    const button = (name: string) => [...field.querySelectorAll("button")].find((b) => b.textContent === name)!;
    expect(button("Ne pas toucher").className).toContain("btn--primary");

    await act(async () => { fireEvent.click(button("Activé")); });
    const saved = () => backend.calls.filter((c) => c.cmd === "save_config").pop()?.args?.config;
    expect(saved()).toMatchObject({ roms_directory: "D:\\Roms", fps_counter: true });
    expect(button("Activé").className).toContain("btn--primary");

    await act(async () => { fireEvent.click(button("Ne pas toucher")); });
    expect(saved()).toMatchObject({ fps_counter: null });
  });
});
```

- [ ] **Step 2: Run it to verify it fails**

Run: `npx vitest run src/App.test.tsx -t "FPS counter"`
Expected: FAIL (text "Compteur de FPS" not found).

- [ ] **Step 3: Implement the setting and the i18n keys**

- [ ] **Step 4: Run the tests to verify they pass**

Run: `npx tsc --noEmit && npx vitest run src/App.test.tsx src/i18n/i18n.test.ts`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git -c core.autocrlf=false add -- src/App.tsx src/App.test.tsx src/i18n/fr.ts src/i18n/en.ts
git commit -m "feat(settings): FPS counter setting for every supported emulator"
```

### Task 3: Changelog, plan, vérification

**Files:**
- Modify: `src/changelog.ts`. Ajouter en première ligne de l'entrée 3.3.0 : `🎞️ Réglages : un seul choix active ou coupe le compteur de FPS de RetroArch, Dolphin, PCSX2, DuckStation, PPSSPP, Cemu et RPCS3`.
- Modify: `scratch/plan.md`. Compléter la ligne « Performance monitoring » : `; FPS : compteur intégré des émulateurs activable depuis les Réglages (15/12)`.

- [ ] **Step 1: Run the whole suite**

Run: `npm run test:all`
Expected: exit 0.

- [ ] **Step 2: Commit**

```bash
git add -- src/changelog.ts scratch/plan.md
git commit -m "docs: changelog and plan for the FPS counter setting"
```
