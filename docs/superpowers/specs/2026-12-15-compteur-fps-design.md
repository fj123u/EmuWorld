# Compteur de FPS des émulateurs — design court

## Pourquoi
Le bandeau Perfs de l'overlay montre le processeur et la RAM, mais pas les FPS : ils ne se mesurent pas de l'extérieur. La plupart des émulateurs savent pourtant afficher leur propre compteur. Le joueur doit aujourd'hui aller le chercher dans les options de chacun. EmuWorld l'active ou le coupe pour lui, depuis un seul endroit.

## Ce qui est construit
- **Un seul réglage** dans Paramètres, à côté du rembobinage RetroArch : « Compteur de FPS en jeu », avec trois choix :
  - **Ne pas toucher** (par défaut) : EmuWorld ne modifie rien ;
  - **Activé** ;
  - **Désactivé**.
- **Application** : juste avant chaque lancement depuis EmuWorld, la config de l'émulateur lancé reçoit ce choix. EmuWorld ne change que la ligne du compteur et garde tout le reste du fichier.
- **Note sous le réglage** : elle liste les émulateurs concernés.
- **Logs** : chaque changement est noté avec le fichier touché. Un fichier absent ou illisible donne une ligne INFO ou WARN, jamais une erreur de lancement.

## Émulateurs couverts (Windows et Linux)
| Émulateur | Fichier (Windows) | Fichier (Linux) | Réglage |
|---|---|---|---|
| RetroArch (toutes ses consoles, et la redirection RetroAchievements) | `retroarch.cfg` (dossier de données RetroArch, déjà connu) | idem | `fps_show = "true"/"false"` |
| Dolphin | dossier utilisateur Dolphin (`netplay::dolphin_user_dir`) `/Config/GFX.ini` | `~/.config/dolphin-emu/GFX.ini` | `[Settings] ShowFPS = True/False` |
| PCSX2 | `inis/PCSX2.ini` à côté de l'exe si `portable.ini` ou `portable.txt`, sinon `Documents/PCSX2/inis/PCSX2.ini` | `~/.config/PCSX2/inis/PCSX2.ini` | `[EmuCore/GS] OsdShowFPS = true/false` |
| DuckStation | `settings.ini` à côté de l'exe s'il existe (ou `portable.txt`), sinon `%LOCALAPPDATA%/DuckStation/settings.ini` | `~/.local/share/duckstation/settings.ini` | `[Display] ShowFPS = true/false` |
| PPSSPP 1.20 | memstick (`netplay::ppsspp_memstick`) `/PSP/SYSTEM/ppsspp.ini` | `~/.config/ppsspp/PSP/SYSTEM/ppsspp.ini` | `[Graphics] iShowStatusFlags` : bit 2 (valeur 2) mis ou enlevé, les autres bits gardés |
| Cemu | `portable/settings.xml` à côté de l'exe si ce dossier existe, sinon `%APPDATA%/Cemu/settings.xml` | `~/.config/Cemu/settings.xml` | `<Overlay><FPS>true/false</FPS>` |
| RPCS3 | `config/config.yml` à côté de l'exe | `~/.config/rpcs3/config.yml` | `Performance Overlay:` → `Enabled: true/false` |

Ryubing, Azahar et Xenia affichent déjà les FPS dans leur fenêtre : rien à faire. Les autres émulateurs ne sont pas concernés : shadPS4, KytyPS5, Lichii, xemu, ainsi que Mesen, mGBA, Snes9x, Project64, melonDS et Flycast quand ils sont lancés seuls, sans RetroArch.

## Règles
- Un fichier de config absent n'est **jamais créé** (l'émulateur n'a jamais été ouvert) : log INFO, lancement normal. Seule exception : RetroArch, dont le fichier est déjà écrit à chaque lancement aujourd'hui.
- Si le bloc ou la clé attendus manquent, la clé est ajoutée à sa place : section INI, `<Overlay>` existant dans le XML de Cemu, bloc `Performance Overlay:` existant dans le YAML de RPCS3. Si le bloc XML ou YAML lui-même manque, le fichier n'est pas modifié (log WARN).
- La valeur « Ne pas toucher » ne lit ni n'écrit aucun fichier.

## Hors sujet
- Afficher les FPS dans le bandeau Perfs d'EmuWorld : impossible de l'extérieur.
- Un réglage par émulateur : choix de l'utilisateur, un seul réglage global.
- Les lancements netplay : ils écrivent déjà leurs propres réglages.

## Approches considérées
1. **Un réglage global à trois états, appliqué au lancement** (choisi) : même principe que le rembobinage RetroArch, un clic pour tout.
2. **Un réglage par émulateur** : plus fin, mais plus long à faire et à utiliser. Écarté par l'utilisateur.
3. **Modifier les configs une seule fois, au moment où on change le réglage** : un émulateur installé plus tard, ou une config réécrite par l'émulateur, ne suivrait plus le réglage. Écarté.

## Laissé au constructeur
- Le nom du module Rust et la découpe en fonctions pures (chemins, transformation du texte) et en écriture de fichier.
- Les textes exacts FR/EN, tant que les clés i18n existent dans les deux langues.
