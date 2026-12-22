# Mod store Switch (Ryubing) via l'API Lichii — design

Premier lot du « mod store / cheat store » d'EmuWorld. L'état des lieux de toutes les consoles est dans `scratch/mod_store_etat_des_lieux.md` ; les lots suivants (cheats RetroArch via libretro-database, graphic packs Cemu…) auront leur propre design.

## Pourquoi
Aujourd'hui, pour mettre un patch 60 FPS, une résolution plus haute, un cheat ou un mod de contenu sur un jeu Switch, le joueur doit trouver le bon fichier sur GitHub ou GameBanana, comprendre l'arborescence Atmosphère et la ranger à la main dans le dossier de Ryubing. Le catalogue public de Lichii (https://lichii-mod-api.pages.dev/) recense déjà ~11 000 mods pour ~660 jeux Switch et Switch 2. EmuWorld s'en sert pour que **tout se passe dans l'app** : trouver, choisir, installer, activer/désactiver, mettre à jour, désinstaller.

## Objectifs
- Une fenêtre « Mods » par jeu, ouverte depuis le menu du jeu (`gameMenu`, à côté de « Captures d'écran » et « Guide »), pour les jeux de la console Nintendo Switch (émulateur Ryubing).
- Installation en un clic des sources **GitHub** et **GameBanana** du catalogue, ZIP, RAR et 7z compris, sans jamais renvoyer le joueur vers un navigateur ou un dossier pour finir le travail.
- Activer/désactiver, désinstaller, mettre à jour (badge + bouton) depuis la même fenêtre.

## Non-objectifs (ce lot)
- Autres consoles (lots suivants), y compris la **Switch 2 / Lichii** : retirée de ce lot par l'utilisateur, car Lichii a déjà son propre store sur le même catalogue (risque de doublons ou d'écrasement entre les deux), il faudrait une désactivation à part et une recherche par nom pour les `.nup`, et Lichii n'a jamais été testé avec un vrai jeu dans EmuWorld. L'entrée « Mods » n'apparaît pas pour les jeux Switch 2.
- Page « store » globale pour parcourir des mods de jeux qu'on n'a pas.
- Mise à jour automatique sans clic.
- Créer, publier ou noter des mods.

## Anti-objectifs (échec même si « ça marche »)
- EmuWorld ré-héberge un fichier de mod (Supabase, GitHub Pages, dépôt) ou passe par un proxy.
- EmuWorld contourne une connexion, un blocage ou une limite de GameBanana ou GitHub.
- EmuWorld exécute un fichier téléchargé, ou écrit hors du dossier de mods prévu (archive piégée).
- EmuWorld modifie ou supprime un mod que le joueur a ajouté à la main.
- Un échec de téléchargement ou d'extraction abîme un mod déjà installé.
- L'auteur ou le lien vers la page d'origine n'est pas visible.
- Une source qui fournit jeux, mises à jour, DLC, firmwares ou clés.

## Contraintes
- **API Lichii** (lecture seule, sans clé), origine `https://lichii-api.zortos.me/api/v1`. Toujours envoyer `X-Lichii-Catalog-Features: github-v1` et un User-Agent `EmuWorld/<version> ModStore` (aucune donnée personnelle). Filtrer par `title_id` (jamais parcourir tout le catalogue), suivre `next_offset`, `limit` ≤ 100. Cache disque des réponses avec `ETag` / `If-None-Match`, fraîcheur 5 min. Pas de rafales parallèles ; backoff et `Retry-After` sur 429/5xx ; jamais de nouvelle tentative en boucle sur 400/404. Appels depuis Rust uniquement (pas de CORS).
- **Champs inconnus** (nouvelle source, nouveau `kind`, nouveau type) : afficher la fiche avec auteur + lien, sans bouton Installer.
- **Attribution** : auteur + lien `source_url` toujours visibles ; crédits GameBanana (`external.credits`) dans le détail ; mention « Catalogue : Lichii Mod Store » avec lien en pied de fenêtre.
- **Téléchargements** :
  - GitHub : `https://raw.githubusercontent.com/<repository>/<commit>/<path>` (segments encodés un par un), **sans suivre de redirection**, taille exacte + SHA-256 obligatoires, sinon pas d'installation.
  - GameBanana : `download_url` officiel (`gamebanana.com/dl/<id>`), redirections HTTPS suivies **uniquement** vers des hôtes GameBanana ; taille exacte vérifiée ; SHA-256 vérifié quand le catalogue le donne (≈ 11 % des fichiers), sinon empreinte calculée et mémorisée.
- **Limites d'archive** (reprises de Lichii) : 64 Mio compressé, 256 Mio décompressé, 4 096 entrées ; patch GitHub seul ≤ 2 Mio. Refus des chemins absolus, `..`, liens, doublons, collisions de casse (Windows). Extraction dans un dossier temporaire, puis déplacement en une fois.
- **Formats** : ZIP (`zip`, déjà utilisé), 7z (`sevenz-rust`, déjà utilisé), RAR (nouvelle dépendance, choix de la crate laissé au constructeur sous réserve d'une licence compatible avec une app distribuée).
- Règles du projet : `t("…")` FR/EN, `gamepad-nav-item`, `push_log` / `log_action` à l'entrée, sur erreur et à la fin, tests qui échouent sans la fonctionnalité, handlers dans `src/test/tauriMock.ts` avec la forme Rust exacte, ligne de changelog, Windows et Linux.

## Comment ça marche, côté joueur

```
┌ Mods — Mario Kart 8 Deluxe ──────────────────────────────┐
│ [Tous] [FPS] [Graphismes] [Cheats] [Traduction] [Gameplay] 🔍 │
│                                                          │
│ 60 FPS — Kenji-NX · GitHub ↗           [Installer]       │
│ 1440p — Fl4sh9174 · GitHub ↗           ✓ Installé [⏻] [🗑]│
│ Looping Routes — LiamWins · GameBanana ↗   ⬆ Mise à jour │
│   fichier : [loopingroutes_v2.zip ▾]   [Installer]       │
│ ⚠ compatibilité non vérifiée                             │
│ ── Ajoutés à la main ──                                  │
│ MonMod (dossier perso)                 lecture seule     │
│                         Catalogue : Lichii Mod Store ↗   │
└──────────────────────────────────────────────────────────┘
```

1. **Identifier le jeu (Title ID)**, dans l'ordre :
   1. le nom du fichier (`extract_title_id`, puis `resolve_title_id`) ;
   2. pour un `.nsp` : lire l'en-tête PFS0 (non chiffré) et prendre le Title ID dans le nom du fichier `.tik` (`<RightsID>.tik`, les 16 premiers chiffres hexa) ; si aucun `.tik`, passer à l'étape suivante ;
   3. sinon (`.xci`, `.nsp` sans ticket) : champ de recherche par nom dans `GET /games` (filtré côté client, pages suivies à la demande) ; le joueur choisit, EmuWorld **retient l'association** fichier → Title ID.
   La fenêtre affiche le Title ID trouvé et permet de le changer.
2. **Lister** : `GET /mods?title_id=…` (toutes les pages), filtres par type et recherche texte locaux. Chaque ligne : nom, auteur, source, aperçu (chargé à la demande), état.
3. **Détail / installer** : `GET /mods/{id}` juste avant l'installation (jamais à partir d'une liste en cache).
   - **GitHub** : installer **toutes** les variantes de build qui ont un `download` (le Build ID du jeu n'est pas connu) ; Ryubing ne charge que le patch / cheat dont le Build ID correspond (il compare lui-même). Badge « compatibilité non vérifiée ». Build sans `download` → affichée « pas installable », avec le lien source (seul cas où le lien est l'action principale).
   - **GameBanana** : liste déroulante quand `external.files` en a plusieurs. Après extraction, EmuWorld cherche les racines de mod : un dossier qui contient `romfs/`, `exefs/` ou `cheats/` (casse ignorée ; `romfslite/` et `romfs_ext/` sont propres à Lichii et ne comptent pas pour Ryubing ; enveloppes `atmosphere/contents/<TID>/` et un dossier extérieur unique retirées). **Une racine** → installée. **Plusieurs** (ou `ambiguous_layout: true`) → écran de choix listant les variantes par leur nom de dossier ; le joueur en coche une. **Aucune** → « format non reconnu », rien n'est installé, lien source.
4. **Activer / désactiver** : interrupteur par mod (voir « Stockage »). Les cheats ont une case par cheat.
5. **Mise à jour** : à l'ouverture de la fenêtre, comparaison avec le manifeste ; badge « ⬆ Mise à jour » et bouton. La mise à jour prépare le nouveau dossier à part, puis remplace l'ancien ; l'état activé/désactivé et les cheats cochés sont conservés.
   - **GitHub** : mise à jour quand l'empreinte de version change (nouveau commit, chemin, membre ou tag).
   - **GameBanana** (mon choix) : badge quand le fichier installé (`file_id`) n'est plus dans `external.files`, ou qu'un fichier plus récent (`uploaded_at`) que le plus récent vu sur la fiche au moment de l'installation y apparaît (décision du 22/12/2026 : un fichier plus ancien choisi exprès, par exemple la version 30 FPS à côté de la 60 FPS, ne garde pas un badge permanent). Le bouton rouvre la liste des fichiers, le plus récent présélectionné, puis l'écran de choix des variantes avec la variante précédente présélectionnée si un dossier de même nom existe ; sinon le joueur choisit. Le manifeste garde donc aussi le nom du fichier, sa date, la date du fichier le plus récent de la fiche à l'installation et le nom du dossier de variante choisi.
   - **Cheats** (mon choix) : une fiche GitHub de type cheat = une seule section, installée **active** (le joueur l'a choisie). Une archive GameBanana qui contient plusieurs sections : toutes **inactives** à l'installation, le joueur coche celles qu'il veut (certaines combinaisons font planter un jeu).
6. **Désinstaller** : supprime le dossier du mod (uniquement s'il a un manifeste EmuWorld correspondant) et son entrée d'activation.
7. **Ajoutés à la main** : dossiers sans manifeste EmuWorld, listés en lecture seule.

## Stockage (approche choisie : 1)

**Ryubing** (installé en portable par EmuWorld ; base = `<Emulators>/ryubing/portable/`) :
- Mods : `mods/contents/<titleid>/<dossier-du-mod>/{romfs,exefs,cheats}`. Nom de dossier : nom lisible et sûr pour le système de fichiers, suffixé par un court identifiant pour éviter les collisions.
- Patchs GitHub : `exefs/<BUILDID>.pchtxt` ou `exefs/<BUILDID>.ips` ; cheats : `cheats/<16 premiers chiffres du BuildID>.txt`.
- Activation des mods : `games/<titleid en minuscules>/mods.json`, format Ryubing `{"mods":[{"name","path","enabled"}]}` (clés en snake_case : la politique JSON de Ryubing est sensible à la casse) où `path` est le chemin absolu du dossier du mod (comparé tel quel par Ryubing, `ModLoader.cs`). Un mod absent du fichier est actif par défaut. EmuWorld ne réécrit que ses propres entrées et garde les autres.
- Activation des cheats : `mods/contents/<titleid>/cheats/enabled.txt`, une ligne par cheat activé, de la forme `<BUILDID16 en majuscules>-<<Nom de la section> Cheat>` (ex. `A71EC0B9FF4F54CB-<Increase Speed Cheat>`), clé construite par `TamperMachine.InstallAtmosphereCheat` et `ModLoader` (le nom de la section `[Nom]` devient `<Nom Cheat>`). Sans ce fichier, aucun cheat n'est actif. EmuWorld ajoute/retire seulement les lignes de ses cheats (état initial : voir « Mise à jour »/« Cheats » ci-dessus).
- Le chemin `portable` réel se déduit du dossier d'installation de Ryubing ; si Ryubing n'est pas installé, la fenêtre l'indique et propose de l'installer.

**Manifeste** `.emuworld-mod.json` à la racine de chaque mod installé : source, id de fiche, title_id, fichier/variante choisis, version (GitHub : empreinte SHA-256 de `commit + path + member + tag` ; GameBanana : `file_id` + SHA-256 du fichier téléchargé), date, liste des fichiers écrits. Ryubing ne parcourt que les sous-dossiers d'un mod (`AddModsFromDirectory` → `EnumerateDirectories`), donc ce fichier est ignoré.

**Mise à jour de l'émulateur** : `update_emulator` remet déjà les fichiers que la nouvelle version n'apporte pas, mais ça n'a jamais été vérifié sur un vrai cas ; le plan ajoute un test qui prouve que `portable/mods/` et `portable/games/` survivent à une mise à jour de Ryubing.

## Côté code (choix du constructeur, pour info)
- Rust : module `mods/` — `lichii_catalog.rs` (client HTTP, cache ETag), `install.rs` (téléchargement vérifié, extraction sûre ZIP/7z/RAR, détection des racines), `ryubing.rs` (dossiers, activation), un trait commun `ModTarget` pour les consoles des lots suivants. Commandes Tauri : lister, détailler, installer (avec événements de progression), activer, désinstaller, lier un Title ID.
- Frontend : `src/ModsModal.tsx` (+ test), entrée `gameMenu.mods`, mocks dans `tauriMock.ts`.

## Approches considérées (où vivent les mods installés)
1. **Directement dans le dossier de mods de l'émulateur, activation par le réglage de l'émulateur** (choisi). Ce que Ryubing attend, sa fenêtre « Gérer les mods » reste d'accord avec EmuWorld, pas de doublon. Le format `mods.json` vérifié dans le code de Ryubing est simple et actif par défaut. Inconvénient : désinstaller Ryubing efface ses mods.
2. **Bibliothèque EmuWorld + copie des mods actifs dans l'émulateur.** Survit à la désinstallation, mécanisme commun à toutes les consoles ; mais doublon d'espace (mods romfs de centaines de Mo) et désaccord possible avec la fenêtre de Ryubing. Écartée par l'utilisateur après discussion.
3. **Comme 1, désactivation par déplacement du dossier.** Marche pour tout émulateur, mais le mod disparaît de la fenêtre de l'émulateur. Écartée ; pourra servir à un émulateur sans réglage d'activation dans un lot suivant.

## Décisions prises avec l'utilisateur
- Tout se passe dans l'app, GameBanana compris (téléchargement par le lien officiel, comme les gestionnaires de mods tiers que GameBanana propose lui-même en « 1-click install »).
- Archive ambiguë → le joueur choisit la variante dans EmuWorld.
- Mise à jour d'un mod → badge + bouton, jamais automatique.
- Stockage → approche 1.
- Switch 2 / Lichii → hors de ce lot.

## Mes choix (à vérifier en relisant)
- Entrée dans le menu du jeu plutôt qu'une page globale.
- Title ID lu dans le `.tik` des `.nsp`, recherche par nom en secours, association mémorisée.
- Patchs GitHub : toutes les variantes de build installées, Ryubing filtre.

## Laissé au constructeur
- Crate RAR (licence compatible), forme exacte des commandes et événements Tauri, nom et emplacement du cache catalogue, détails visuels de la fenêtre dans le style v3.

## Sources
- Doc API : https://lichii-mod-api.pages.dev/ (quickstart, concepts, reference, guides installation/integrity/caching, attribution, changelog).
- Code Ryubing : `src/Ryujinx.HLE/HOS/ModLoader.cs`, `src/Ryujinx.Common/Configuration/ModMetadata.cs` et `Mod.cs` sur https://git.ryujinx.app/projects/Ryubing (branche master, lu le 21/12/2026).
- Échantillon du catalogue (21/12/2026) : 60 fiches GameBanana → 115 fichiers, 77 % ZIP, 17 % RAR, 5 % 7z, 13 ambigus, 13 avec SHA-256, une fiche sur deux avec plusieurs fichiers.
