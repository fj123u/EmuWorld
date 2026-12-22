# Mod store : les autres consoles (préparation, 22/12/2026)

Rien n'est codé. Suite de `mod_store_etat_des_lieux.md`, qu'il corrige sur plusieurs points (§6).
Le lot Switch / Ryubing est fait et fusionné dans `main` (tag v3.4.0 posé).

## 1. Le constat qui change le design

Sur Switch, un mod est un **dossier** à installer. Sur presque toutes les autres consoles, c'est un
**fichier par jeu contenant une liste de codes nommés**, chacun activé ou non :

    Pokémon Rubis Oméga                       source : Sharkive ↗
    [x] Add $100k when below $200k
    [ ] 99999 Pokemiles
    [ ] 65535 Ash in Soot Sack

RetroArch, 3DS, PS1, PS2, GameCube / Wii, PS3, PS4, Xbox 360, PSP : même écran, seuls changent la source,
la façon d'identifier le jeu et le fichier écrit. Les graphic packs Wii U s'y rangent aussi (cases à cocher,
avec parfois un réglage en plus, comme la résolution). Pas de variantes à choisir, pas de RAR.

## 2. Ce que ça couvrirait dans la bibliothèque actuelle

Mesuré le 22/12 sur les vrais fichiers (en-têtes lus, rien modifié). « Couvert » veut dire qu'une source a
une entrée pour ce jeu, **pas** que les codes ont été essayés.

| Console | Jeux | Couverts | Source |
|---|---|---|---|
| N64 | 248 | 242 (196 au nom exact, 46 au titre seul) | libretro |
| NES | 356 | 315 (83 au nom exact, 232 au titre seul) | libretro |
| 3DS | 24 | 20 | Sharkive |
| GameCube / Wii (disques) | 10 | 6 | codes livrés avec Dolphin |
| Wii U | 2 | 2 (une vingtaine de packs) | cemu_graphic_packs |
| PS1 | 2 | 2 | base livrée avec DuckStation |
| SNES, Mega Drive, DS, Saturn, Sega CD, Dreamcast, Game Gear, Master System, PC Engine, Virtual Boy, Jaguar | 14 | 14 (8 au nom exact, 6 au titre seul) | libretro |
| PSP | 1 | 1 au titre seul | libretro (format du cœur PPSSPP) |
| 32X, Atari 2600, GBA | 3 | 0 | libretro |
| PS3 | 1 | 1 | rpcs3.net |
| PS4, Xbox 360 | 1 + 1 | 0 | dépôts de patchs |
| PS2 | 1 (bêta) | non vérifié (dépend de l'empreinte de l'exécutable) | patchs livrés avec PCSX2 |

**Titre seul** = le titre correspond mais pas la région ou la révision. Les adresses mémoire changent souvent
d'une région à l'autre : le code peut ne rien faire ou faire planter le jeu. Il faut le dire à l'écran et
proposer la région la plus proche, jamais la choisir en silence.

## 3. Fiche par émulateur

| Émulateur | Identifier le jeu | Où écrire | Activer | Source et licence |
|---|---|---|---|---|
| **RetroArch** (une quinzaine de consoles) | nom de la ROM | `cheats/<nom du cœur>/<nom exact de la ROM>.cht` : ce fichier est chargé tout seul au lancement | `cheatN_enable` dans le fichier, plus `apply_cheats_after_load = "true"` (aujourd'hui `false`) | libretro-database, CC-BY-SA-4.0 (28 717 fichiers) |
| **Azahar** (3DS) | Title ID à l'octet 0x108 de l'en-tête NCSD, lisible même sur un jeu chiffré | `%APPDATA%/Azahar/cheats/<TID 16 chiffres>.txt` | ligne `*citra_enabled` dans le bloc du code | Sharkive, GPL-3.0 (644 fichiers 3DS) |
| **Cemu** (Wii U) | code produit en clair au début du `.wud` ; il ne donne pas le Title ID, donc correspondance par titre, confirmée par le joueur | dossier `graphicPacks` de Cemu | `<GraphicPack><Entry filename=…>` dans `settings.xml` | cemu_graphic_packs, CC0, une archive de 3 Mo avec empreinte SHA-256 |
| **DuckStation** (PS1) | numéro de série du disque | rien à télécharger : 4 496 fichiers de cheats et 134 de patchs déjà livrés | `gamesettings/` : `[Cheats] EnableCheats` + `Enable`, `[Patches] Enable` | livrée avec l'émulateur |
| **PCSX2** (PS2) | série + CRC de l'exécutable du disque | rien : 4 471 patchs déjà livrés (écran large, 60 FPS…) | `gamesettings/` : `[Patches] Enable` | livrée avec l'émulateur |
| **Dolphin** (GC / Wii) | 6 premiers caractères du disque (0x58 en RVZ, 0x8000 en CISO) | `%APPDATA%/Dolphin Emulator/GameSettings/<ID6>.ini` | sections `[Gecko_Enabled]` / `[ActionReplay_Enabled]` + `EnableCheats` dans `[Core]` | codes livrés avec Dolphin. Le téléchargement de Dolphin passe par codes.rc24.xyz, miroir de GameHacking.org |
| **RPCS3** (PS3) | série dans `PARAM.SFO` | `patches/patch.yml` | fichier de configuration des patchs (format à lire au moment de la spec) | API que RPCS3 utilise lui-même (rpcs3.net, 1 116 séries, SHA-256 fourni) |
| **shadPS4** (PS4) | `CUSA…` du dossier | patchs XML, attribut `isEnabled` | idem | ps4_cheats, sans licence, une soixantaine d'entrées |
| **Xenia Canary** (Xbox 360) | Title ID de l'exécutable du disque | `patches/<TID>….patch.toml` à côté de l'exe | dans le fichier | game-patches, sans licence, 510 entrées |
| **PPSSPP** (PSP) | `DISC_ID` | `PSP/Cheats/<ID>.ini` | `_C0` / `_C1`, plus l'option cheats | seule base trouvée : sans licence |

À confirmer dans la spec de chaque lot, car vu dans le code source mais pas essayé : le sous-dossier exact des
packs Cemu, le format d'activation de RPCS3, et le chargement des patchs par shadPS4.

## 4. GameBanana hors Switch

- Le catalogue Lichii ne couvre que la Switch et la Switch 2.
- GameBanana a une **API officielle documentée** (`api.gamebanana.com`), sans clé pour lire. Pour un mod, elle
  donne fichiers, tailles, empreintes **MD5**, résultat de leur antivirus et auteur (essayé sur un mod).
- Elle liste les nouveautés par numéro de jeu (`Core/List/New?gameid=`), mais rien ne permet de **chercher un
  jeu ou un mod par nom**. Il faudrait une table de correspondance tenue à la main. Le listing par jeu n'a pas
  été confirmé : les deux numéros essayés, pris au hasard, n'ont rien renvoyé.
- Ne pas utiliser l'API interne du site (`apiv11`), non documentée : même règle que pour iiDB.
- Un mod Wii ou 3DS est souvent un patch du jeu entier (Riivolution, LayeredFS), bien plus délicat qu'un code.
- → **Hors des premiers lots.** À reprendre si tu veux des mods de contenu sur Wii ou 3DS.

## 5. Points d'attention

- **Succès RetroAchievements** : le mode hardcore coupe les cheats (vérifié pour DuckStation et PCSX2). Il est
  désactivé dans le RetroArch actuel. La fenêtre doit prévenir quand il est actif.
- **Défis EmuWorld** : ils comptent du temps et des sessions, pas des scores. Un cheat ne les fausse pas.
- **Longues listes** : le fichier de Super Mario 64 (USA) contient 1 753 codes. Il faut une recherche, et les
  codes actifs en haut.
- **Netplay** : un code actif chez un seul joueur désynchronise la partie. Couper les codes pour un lobby.
- **Émulateurs autonomes** : Mesen, mGBA, Snes9x, melonDS et Project64 ont chacun leur format. Au début, les
  codes libretro ne marchent que si le jeu est lancé par RetroArch ; la fenêtre doit le dire.
- **Réglages du joueur** : on modifie `settings.xml`, `retroarch.cfg` et des `.ini` à lui. Ne changer que nos
  lignes, écriture atomique, jamais pendant que l'émulateur tourne (il réécrit ses réglages en se fermant).
- **Fichiers du joueur** : un `.cht` ou un `.txt` déjà présent n'est jamais écrasé ; on ajoute ou on laisse.
- **Licences** : mention et lien pour libretro (CC-BY-SA) et Sharkive (GPL-3.0). Télécharger à la source, jeu
  par jeu, sans jamais embarquer les bases dans EmuWorld. Dépôts sans licence : lien seulement par défaut.
- **GitHub** : 60 requêtes par heure sans compte. Lister un seul dossier de console et le garder 7 jours, comme
  `libretro_index.rs`. Le listing donne taille et empreinte de chaque fichier, donc de quoi vérifier.
- **Contenu** : aucune source de jeux, BIOS, firmware ou clés.

## 6. Corrections de l'état des lieux du 21/12

- 3DS : une base sous licence claire **existe** (Sharkive).
- RetroArch : inutile de renommer la ROM, le fichier de codes porte le nom de **la ROM du joueur**.
- shadPS4 : la version installée par EmuWorld est celle sans interface, donc sans gestionnaire intégré. Un
  simple raccourci n'aiderait pas.
- DuckStation et PCSX2 : bases déjà sur le disque, donc rien à télécharger.

## 7. Trois façons de le construire

1. **Une fenêtre « Codes et patchs » commune, un petit adaptateur par émulateur** *(conseillé)*. L'adaptateur
   sait identifier le jeu, lister les codes et en activer un. Une console de plus = un adaptateur de plus.
   Contrepartie : le premier lot porte le coût de la base commune.
2. **Tout faire entrer dans la fenêtre Mods de la Switch.** Une seule fenêtre, mais elle est bâtie autour de
   dossiers à installer, de variantes et de mises à jour, qui n'existent pas ici. Risque d'abîmer un lot qui marche.
3. **Des raccourcis vers les outils de chaque émulateur.** Presque rien à coder, mais le joueur sort
   d'EmuWorld : contraire à « tout se passe dans l'app ».

Dans le menu du jeu, l'entrée s'appellerait « Mods » sur Switch et « Codes et patchs » ailleurs.

## 8. Ordre conseillé

| Lot | Contenu | Pourquoi là |
|---|---|---|
| **1** | Base commune + **RetroArch** | de loin le plus de jeux (NES, N64 et une douzaine d'autres consoles), licence claire |
| **2** | **3DS** (Azahar) | 20 jeux sur 24, identification sûre, format simple |
| **3** | **PS1, PS2, GameCube / Wii** | rien à télécharger, mais il faut savoir lire un disque |
| **4** | **Wii U** (Cemu) | très bons packs, mais réglages en plus et 2 jeux seulement |
| **5** | **PS3** | API propre, format d'activation à étudier |
| Plus tard | PS4, Xbox 360, PSP | sources sans licence, aucun jeu actuel couvert côté PS4 et Xbox 360 |
| À part | Mods GameBanana Wii / 3DS | voir §4 |

Chaque lot aura sa spec, son plan, ses tests et un essai réel sur une sauvegarde des fichiers, comme la Switch.

## 9. À décider

1. L'approche (§7).
2. Pour un jeu dont seul le **titre** correspond : montrer les codes d'une autre région avec un avertissement
   (conseillé, sinon la plupart des jeux NES européens n'ont rien), ou les cacher ?
3. Les sources sans licence (PS4, Xbox 360, PSP) : lien seulement (conseillé), ou téléchargement à la source ?

## Sources

Dépôts lus le 22/12/2026 : libretro/libretro-database, libretro/RetroArch (`cheat_manager.c`), FlagBrew/Sharkive,
azahar-emu/azahar (`cheats.cpp`, `gateway_cheat.cpp`), cemu-project/Cemu (`CemuConfig.cpp`),
cemu-project/cemu_graphic_packs (version Github991), dolphin-emu/dolphin (`GeckoCodeConfig.cpp`),
stenzek/duckstation (`cheats.cpp`), PCSX2/pcsx2 (`Patch.cpp`), RPCS3/rpcs3 (`patch_manager_dialog.cpp`),
shadps4-emu/shadPS4 (`memory_patcher.cpp`), shadps4-emu/ps4_cheats, xenia-canary/game-patches,
Saramagrean/CWCheat-Database-Plus-. Pages : api.gamebanana.com, codes.rc24.xyz, rpcs3.net.
