# Base Supabase d'EmuWorld

Ce dossier décrit la **structure** de la base Supabase d'EmuWorld (projet `yizxrntlerzfniqkdvfg`) : tables, règles d'accès, fonctions, droits, espaces de stockage, temps réel. Il ne contient **aucune donnée** ni aucun secret.

| Dossier / fichier | Contenu |
|---|---|
| `migrations/` | Les migrations, dans l'ordre de leur numéro. `20261214224703_baseline.sql` est la photo de la base au 15/12/2026 ; chaque changement suivant est un nouveau fichier. |
| `fingerprint.sql` | Une requête qui résume la structure en lignes triées (une par table, colonne, règle, fonction, droit…). |
| `test/live-hashes.txt` | L'empreinte de la vraie base, par type d'objet, relevée avec `fingerprint.sql`. |
| `test/live-fingerprint.txt` | La liste complète, identique à la vraie base (écrite par `verify.sh --write` une fois toutes les empreintes égales). |
| `test/prelude.sql`, `test/verify.sh` | La vérification : une base Postgres 17 jetable dans Docker, ce que Supabase fournit d'office, puis les migrations, et la comparaison avec la vraie base. |
| `tools/extract_baseline.sql` | Les requêtes en lecture seule qui ont produit la photo, pour la refaire un jour. |
| `archive/` | Les anciens scripts SQL appliqués à la main avant ce dossier. Historique seulement : ne plus les rejouer. |

## Recréer la base sur un projet Supabase vierge

1. Créer le projet Supabase.
2. Ouvrir l'éditeur SQL et y exécuter, dans l'ordre, chaque fichier de `migrations/` (ou `supabase db push` avec l'outil officiel, le dossier suit son format).
3. Reporter à la main ce que ces fichiers ne couvrent pas : la configuration de connexion (Google, Discord, URL de redirection `emuworld://`), les annonces et thèmes existants (ce sont des données), et les clés dans `.env`.

## Changer la base

1. Écrire le changement dans un nouveau fichier `migrations/<AAAAMMJJHHMMSS>_<nom>.sql`.
2. L'appliquer au projet avec **le même nom** (outil `apply_migration` ou `supabase db push`), pour que l'historique de Supabase et le dossier restent alignés.
3. Relever la nouvelle empreinte de la vraie base : exécuter `fingerprint.sql` en remplaçant sa dernière ligne par le calcul des md5 par type (voir `test/live-hashes.txt`), et mettre à jour ce fichier.
4. Lancer `bash supabase/test/verify.sh --write` : il vérifie les nouvelles migrations contre ces empreintes et, si tout correspond, régénère `live-fingerprint.txt`. La CI (job `database`) refait la vérification à chaque push.

## Vérifier

```bash
npm run test:db
```

Il faut Docker. Le script ne touche qu'à son propre conteneur, jamais à la vraie base.
