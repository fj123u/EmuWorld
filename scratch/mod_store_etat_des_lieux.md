# Mod store / cheat store — état des lieux (21/12/2026)

Rien n'est codé. Ce document prépare le brainstorming → spec → plan.

## 1. Ce qu'EmuWorld sait déjà faire

- Aucun code de mods ni de cheats aujourd'hui (rien dans `src-tauri/src/`).
- Title ID Switch / Wii U : `extract_title_id` et `resolve_title_id` (`lib.rs` ~3461) le lisent dans le nom du fichier (`[0100…]`), plus une petite table de jeux connus ; `iidb_api::switch_title_id` aussi.
- Ryubing est installé en mode portable (`portable/…`) ; Lichii ne l'est pas (`%APPDATA%\lichii`), exprès pour ne pas perdre les sauvegardes à chaque mise à jour.
- Le **Build ID** d'un jeu Switch (nécessaire pour les patchs exefs et les cheats) n'est **pas** connu : il faudrait déchiffrer le NCA. Contournement possible, voir §4.
- Aucun lecteur d'en-tête de disque (ID GameCube/Wii, serial PS1/PS2/PSP, Title ID 3DS, CRC PS2) : à écrire pour les consoles concernées.

## 2. L'API Lichii Mod Store (https://lichii-mod-api.pages.dev/)

- **Quoi** : catalogue **public, en lecture seule, sans compte ni clé**, prévu pour être utilisé par d'autres émulateurs (« Other clients can use the same catalog »). Origine `https://lichii-api.zortos.me/api/v1`.
- **Couverture** : **Switch et Switch 2 uniquement**. Au 22/11/2026 : 659 jeux, 11 218 fiches (11 018 GitHub + 200 GameBanana) avec l'en-tête `X-Lichii-Catalog-Features: github-v1` ; sans lui, 20 jeux seulement. Échantillon du 21/12 : Mario Kart 8 Deluxe = 25 fiches (graphismes, FPS, gameplay).
- **Types** : `graphics`, `fps`, `cheats`, `translation`, `gameplay`.
- **Endpoints** : `GET /games` (title_id, nom, nb de mods), `GET /mods?title_id=&type=&q=&sort=&limit≤100&offset`, `GET /mods/{id}` (détail), aperçu, téléchargement des « managed releases » (aucune publiée pour l'instant).
- **Sources des fichiers** (le catalogue ne les héberge pas) :
  - **GitHub** (5 dépôts : Kenji-NX/switch-pchtxt-mods, Fl4sh9174/…Ultrawide-FPS-Mods, StevensND ×2, ChanseyIsTheBest/…Cheats) : `github.builds[]` avec Build ID, `target` (`main`/`unknown`), et quand c'est possible `download` = chemin au **commit épinglé**, taille, **SHA-256**, type (`pchtxt`, `ips`, cheat…), membre de ZIP ou section de cheat. Sans `download` → lien seulement. Licence des dépôts : `NOASSERTION` (aucune licence : on télécharge chez la source, on ne ré-héberge jamais).
  - **GameBanana** : `external.files[]` avec `download_url` (gamebanana.com/dl/…), taille, SHA-256 souvent `null`, `ambiguous_layout`, compatibilité toujours « unverified ».
- **Format d'installation** : arborescence Atmosphère `romfs/`, `exefs/` (patchs `.pchtxt` avec `@nsobid-`, ou `.ips` nommés par Build ID), `cheats/<16 premiers chiffres du Build ID>.txt` (sections `[Nom]` + mots hexa de 8 chiffres). C'est **exactement le format de Ryubing** (`mods/contents/<TID>/<nom du mod>/…`) : le catalogue sert donc aussi aux jeux **Switch 1**, ce qui est le gros du catalogue.
- **Conditions d'usage** (pas de CGU formelles, des règles de « fair use » dans la doc) :
  - User-Agent descriptif (`EmuWorld/3.x ModStore`), filtrer par `title_id` au lieu de parcourir tout le catalogue, cache 5 min + `ETag`/`If-None-Match`, pas de rafales parallèles, backoff + `Retry-After`, ne pas re-boucler sur 400/404.
  - Pas de CORS : appels depuis Rust, pas depuis le webview.
  - **Attribution obligatoire** : auteur + lien vers `source_url` (page d'origine), lien toujours visible, et action principale pour les fiches « lien seulement ».
  - Télécharger **à la source**, ne jamais ré-héberger, ne jamais contourner une connexion ou un blocage.
  - GitHub : `raw.githubusercontent.com/<repo>/<commit>/<path>` sans suivre de redirection ; vérifier taille + SHA-256 avant d'extraire.
  - Retraits : issues GitHub de Lichii ou Discord (zortos).
  - Stabilité : `/api/v1` garde la compatibilité, champs additifs ; un type de source/fichier inconnu → afficher et proposer le lien, pas l'installation.
- **Sécurité demandée par la doc** (à reprendre telle quelle) : ZIP ≤ 64 Mio compressé / 256 Mio décompressé / 4 096 entrées, patch seul ≤ 2 Mio ; refuser chemins dangereux, liens, doublons ; jamais exécuter un fichier téléchargé ; en cas d'échec ne pas toucher au mod déjà installé.
- **Lichii a déjà son propre mod store dans l'émulateur** pour la Switch 2 : l'intérêt d'EmuWorld est surtout Ryubing (Switch 1), et une vue unique pour toutes les consoles.

## 3. Les autres consoles (émulateurs du catalogue `emulators.rs`)

| Console / émulateur | Dossier et format attendus | Source possible | Faisabilité |
|---|---|---|---|
| **Switch** (Ryubing) | `portable/mods/contents/<TID>/<mod>/{exefs,romfs,cheats}` | **API Lichii** | ✅ Très bonne (TID déjà connu) |
| **Switch 2** (Lichii) | `%APPDATA%\lichii\load/<TID>/<mod-id>/` | API Lichii (Lichii l'a déjà en interne) | ✅ Facile, peu de valeur ajoutée |
| **Cœurs RetroArch** (NES, SNES, GB/GBA, N64, DS, MD, SMS, GG, Saturn, DC, PS1, PSP, PCE, Atari, WonderSwan…) | `.cht` dans `cheats/<Système>/<Jeu>.cht` du dossier RetroArch, chargé par le menu rapide | **libretro-database `cht/`** (licence **CC-BY-SA-4.0**, maj 18/12/2026), aussi l'archive officielle `cheats.zip` du buildbot que RetroArch télécharge lui-même | ✅ Bonne. Correspondance par nom No-Intro du jeu : à fiabiliser (nom de fichier ROM ≠ nom No-Intro) |
| **GameCube / Wii** (Dolphin) | Codes Gecko/AR dans `User/GameSettings/<ID6>.ini` ; textures `Load/Textures/<ID6>/` ; Riivolution `Load/Riivolution/` | Dolphin a **son propre bouton « Télécharger les codes »** | ⚠️ Moyenne : lire l'ID6 (en-tête ISO/RVZ facile). Plutôt raccourci vers l'outil de Dolphin |
| **PS2** (PCSX2) | `cheats/<SERIAL>_<CRC>.pnach`, `patches/` | PCSX2 embarque déjà les patchs widescreen/no-interlace (dépôt PCSX2/pcsx2_patches, sans licence déclarée) | ⚠️ CRC de l'ELF à calculer (lecture ISO9660). Plutôt des interrupteurs « écran large / 60 FPS » qui activent ce que PCSX2 a déjà |
| **PS3** (RPCS3) | `patches/patch.yml` | RPCS3 télécharge lui-même ses patchs (gestionnaire intégré) | ➖ Raccourci seulement |
| **Wii U** (Cemu) | `graphicPacks/` (`rules.txt`) | Graphic packs communautaires **cemu-project/cemu_graphic_packs** (**CC0**, releases GitHub) ; Cemu sait aussi les télécharger | ✅ Bonne : TID Wii U déjà extrait, licence libre |
| **3DS** (Azahar) | `cheats/<TID>.txt` (format Gateway), mods `load/mods/<TID>/{romfs,exefs}`, textures `load/textures/<TID>/` | Pas de base de cheats sous licence claire (dépôt CTRPF sans licence, figé depuis 2023) | ⚠️ Mods/textures oui si une source est trouvée ; cheats : lien seulement |
| **PSP** (PPSSPP) | `PSP/Cheats/<GAMEID>.ini` (CWCheat), textures `PSP/TEXTURES/<GAMEID>/` | PPSSPP gère `cheat.db` (import intégré, à vérifier) | ⚠️ Lire le DISC_ID (PARAM.SFO) |
| **PS1** (DuckStation) | `cheats/`, `patches/` par serial | DuckStation embarque sa base de cheats/patchs | ➖ Raccourci / interrupteurs |
| **PS4** (shadPS4) | Gestionnaire cheats/patchs intégré (dépôts GitHub shadps4) | L'émulateur s'en charge | ➖ Raccourci |
| **N64** (Project64), **NES** (Mesen) | Bases de cheats déjà intégrées | — | ➖ Rien à faire |
| mGBA, Snes9x, melonDS (standalone) | `.cheats` / `.cht` / `.mch` à côté de la ROM, formats différents | libretro cht (conversion à écrire) | ⚠️ Plus tard |
| Xbox 360 (Xenia), Xbox (xemu), PS5 (KytyPS5) | Xenia : `patches/*.patch.toml` (xenia-canary/game-patches, sans licence) ; xemu / Kyty : rien | — | ❌ Pas prioritaire |

## 4. Proposition de design

1. **Un onglet « Mods » dans la fiche d'un jeu** (pas une page globale au début) : liste filtrée par le jeu, type (FPS, graphismes, cheats, traduction, gameplay), auteur + lien source toujours visible, état « installé / activé ».
2. **Un module Rust par source** (`mods/lichii.rs`, `mods/libretro_cheats.rs`, `mods/cemu_packs.rs`) derrière un trait commun `ModSource` (lister pour un jeu, détailler, installer) ; un module `mods/install.rs` partagé pour le téléchargement vérifié et l'extraction ZIP sûre (limites ci-dessus, refus des chemins `..` — on a déjà eu une faille 7z en 2.7.0).
3. **Switch sans Build ID** : pour un patch GitHub, installer **toutes** les variantes de build de la fiche (`.pchtxt` porte son `@nsobid`, `.ips` et cheats sont nommés par Build ID) : l'émulateur ne charge que celle qui correspond au jeu installé. Badge « compatibilité non vérifiée ».
4. **Manifeste** `.emuworld-mod.json` dans chaque dossier installé (source, id, version/empreinte, fichiers) : mise à jour, désinstallation propre, on ne touche jamais aux mods ajoutés à la main.
5. **Activer / désactiver** : déplacer le dossier vers `EmuWorld/mods-disabled/<émulateur>/…` (marche pour tous les émulateurs sans dépendre de leur format de réglages).
6. **Raccourcis « gestionnaire intégré »** pour Dolphin, RPCS3, PCSX2, DuckStation, shadPS4 : texte d'aide + ouverture du dossier, sans réimplémenter ce que l'émulateur fait déjà.
7. Règles du projet : `t("…")` partout, `gamepad-nav-item`, `push_log` / `log_action`, tests (parseur de fiches, choix des builds, extraction ZIP piégée, mocks `tauriMock.ts`), ligne de changelog.

**Ordre recommandé** : (1) Switch/Ryubing via l'API Lichii, fiches GitHub vérifiées par SHA-256 ; GameBanana en « ouvrir la page » au début → (2) cheats RetroArch via libretro-database → (3) graphic packs Cemu → (4) raccourcis des gestionnaires intégrés → (5) 3DS/PSP/PS2 si besoin.

## 5. Risques légaux et conditions d'utilisation

- **API Lichii** : faible. Faite pour des clients tiers ; respecter le fair use, l'attribution et ne pas ré-héberger. Risque technique : service tenu par une seule personne, peut changer ou fermer → dégrader proprement (lien vers la source).
- **GameBanana** : conditions (https://gamebanana.com/wikis/334) **muettes** sur l'accès automatisé et les outils tiers ; SHA-256 souvent absent. Lichii le fait, mais par prudence : **lien seulement au départ**, téléchargement automatique seulement après avoir lu leurs règles d'API (gbAPI) ou leur avoir demandé.
- **Dépôts GitHub sans licence (NOASSERTION)** : téléchargement par l'utilisateur à la source, au commit épinglé = pas de redistribution par EmuWorld. Ne jamais les copier dans le dépôt ni sur Supabase.
- **libretro-database** : CC-BY-SA-4.0 → mention « Cheats : libretro-database (CC BY-SA 4.0) » avec lien.
- **Cemu graphic packs** : CC0, aucun souci.
- **Contenu** : cheats et patchs exefs = données communautaires ; certains mods romfs contiennent des fichiers dérivés du jeu, hébergés par des tiers. Ne jamais ajouter de source qui fournit jeux, mises à jour, DLC, firmwares ou clés.
- **Sécurité** : jamais d'exécutable lancé, vérification taille + SHA-256, extraction sûre, User-Agent sans donnée personnelle.

## Sources

- https://lichii-mod-api.pages.dev/ (overview, quickstart, concepts, reference/mods, reference/detail, guides/installation, guides/integrity, guides/caching, attribution, contact, changelog), appels réels à l'API le 21/12/2026
- https://gamebanana.com/wikis/334 (Terms of Service)
- https://github.com/libretro/libretro-database (licence CC-BY-SA-4.0 via l'API GitHub, dossier `cht/`)
- https://github.com/cemu-project/cemu_graphic_packs (CC0-1.0)
- https://forums.pcsx2.net/Thread-Important-Patching-Notes-1-7-4546-Pnach-2-0 (nommage SERIAL_CRC.pnach)
- https://www.mintlify.com/yakushabb/mirror-ryujinx/user-guide/dlc-and-mods (dossier mods de Ryujinx)
