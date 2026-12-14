# Perfs dans l'overlay — design (court)

## Pourquoi
Comprendre pourquoi un jeu rame : l'émulateur sature-t-il le processeur, ou le PC manque-t-il de RAM ? Item « Performance monitoring » de `scratch/plan.md`.

## Ce qu'on construit (validé le 2026-12-15)
- Un bandeau **« Perfs »** en haut de l'overlay en jeu (au-dessus des onglets succès / amis / chat / notes), visible quel que soit l'onglet.
- Il affiche :
  - le **processeur de l'émulateur**, en % du PC entier (100 % = tous les cœurs occupés) ;
  - la **RAM de l'émulateur**, en Go ;
  - le **processeur et la RAM du PC entier** (RAM : utilisée / totale) ;
  - le **temps de la session** en cours.
- Mise à jour **chaque seconde** tant que l'overlay est ouvert.
- Couleurs : normal sous 80 %, **orange** de 80 à 95 %, **rouge** au-dessus de 95 % (processeur et RAM du PC ; RAM de l'émulateur comparée à la RAM totale).
- Sans jeu lancé, ou si le processus de l'émulateur est introuvable : le bandeau affiche « Aucun jeu en cours » (ou les seuls chiffres du PC), jamais une erreur.
- Textes en FR/EN (`t()`), logs au début et à la fin du suivi d'un processus et quand il est introuvable.

## Hors champ
- **FPS et latence** : pas mesurables de l'extérieur sans s'injecter dans le rendu du jeu (refusé). Activer le compteur FPS intégré des émulateurs (RetroArch, Dolphin, PCSX2…) touche à leurs fichiers de config : chantier à part, plus tard.
- Affichage permanent dans un coin de l'écran (rejeté : fenêtre de plus toujours au premier plan, invisible en plein écran exclusif).
- Historique ou graphique des perfs.

## Approches
1. **Bandeau dans l'overlay existant** (choisi) : simple, ne gêne jamais le jeu ; il faut ouvrir l'overlay pour regarder.
2. **Petit affichage permanent en coin** : toujours visible, mais deuxième fenêtre au premier plan, invisible en plein écran exclusif, peut gêner certains émulateurs.

## Comment (décisions de l'implémenteur, à confirmer dans le plan)
- Côté Rust, on retient le processus de l'émulateur lancé avec un jeu (son PID au lancement, son nom d'exécutable pour retrouver un successeur, comme RPCS3 qui se relance), et on l'oublie à la fin de la session.
- Une commande renvoie un instantané (processeur et RAM de l'émulateur, du PC, durée de session). Mesures via une bibliothèque multi-plateforme (Windows et Linux).
- Le calcul des couleurs (seuils 80 / 95) est une petite fonction pure testée.
