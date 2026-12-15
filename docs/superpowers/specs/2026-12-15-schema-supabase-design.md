# Schéma Supabase versionné — design court

## Pourquoi
Le projet Supabase s'est mis en pause cette semaine. Si un jour il disparaissait, il faudrait recréer la base à la main, et sa structure n'existe nulle part de façon fiable :
- les 26 scripts de `scratch/` ne sont pas tous commités, et leur ordre comme leur application réelle sont inconnus ;
- Supabase n'a gardé que 7 migrations, depuis le 05/11.

But : une source de vérité dans le dépôt, fidèle à la base qui tourne, et qui permet de la recréer.

## Ce qui est construit
- **Format** : un dossier `supabase/` au format de l'outil officiel de Supabase.
  - `supabase/migrations/20261214224703_baseline.sql` : la **photo de la base actuelle**. Elle contient tout ce qui est dans le tableau ci-dessous, dans un ordre qui s'applique sur une base Supabase vierge.
  - `supabase/archive/` : les anciens scripts `scratch/*.sql` y sont déplacés avec `git mv` (historique gardé). Les 2 scripts non suivis et la modification non commitée de `supabase_challenges_schema.sql` y vont aussi, puisqu'ils font partie de l'histoire.
  - `supabase/README.md` : ce que contient le dossier, comment recréer la base, et comment ajouter une migration.
- **Règle dans `CLAUDE.md`** : toute modification de la base est un nouveau fichier `supabase/migrations/<version>_<nom>.sql`. On l'applique avec le même nom et la même version (outil `apply_migration`), pour que l'historique Supabase et le dossier restent alignés.
- **Vérification** : la photo est appliquée sur une base Postgres 17 jetable dans Docker. Elle doit passer sans erreur, et une « empreinte » de la structure doit être identique à celle de la vraie base.
  - L'empreinte est la liste triée des tables et colonnes avec leur type, valeur par défaut et nullabilité, des contraintes, index, règles d'accès, fonctions, déclencheurs, vues, espaces de stockage et tables temps réel.
  - Le script qui calcule l'empreinte est versionné (`supabase/fingerprint.sql`), pour refaire la vérification plus tard.

## Contenu de la photo
| Élément | Quantité aujourd'hui |
|---|---|
| Extensions utilisées (`pgcrypto`, `uuid-ossp`) | 2 |
| Tables du schéma `public` (colonnes, défauts, contraintes, index, RLS activé) | 23 |
| Règles d'accès (`public`) | 69 |
| Fonctions (`public`) | 8 |
| Déclencheurs (`public`) | 7 |
| Vues (`public`) | 2 |
| Espaces de stockage (réglages : public, taille max, types de fichiers) | 3 |
| Règles d'accès du stockage (`storage.objects`) | 9 |
| Tables publiées en temps réel (`supabase_realtime`) | 8 |
| Droits (`GRANT`/`REVOKE`) qui diffèrent des droits par défaut de Supabase | à relever |

## Règles
- **Lecture seule sur Supabase.** La photo est construite par des requêtes de lecture sur les catalogues Postgres, sans aucune écriture dans la base ni dans son historique de migrations.
- **Pas de données** : la photo contient la structure seulement, aucune ligne de joueur.
- **Pas de secret** : ni clé, ni mot de passe, ni contenu du coffre (`vault`).
- Les objets internes de Supabase (schémas `auth`, `storage`, `realtime`, déclencheurs du stockage, extensions installées d'office) ne sont pas copiés. La photo ne prend que ce qu'EmuWorld a ajouté.

## Hors sujet
- Les données (annonces, thèmes communautaires…), la configuration d'authentification (fournisseurs OAuth, URLs de redirection) et les fonctions Edge.
- Brancher l'outil officiel de Supabase sur le projet et aligner son historique (`migration repair`). Ce serait une écriture dans la base, à faire plus tard avec accord.
- Corriger ou nettoyer le schéma : la photo reflète l'existant tel quel.

## Approches considérées
1. **Photo de la base réelle** (choisie) : fidèle à ce qui tourne et vérifiable. L'historique détaillé reste dans git et dans `supabase/archive/`.
2. **Rejouer les scripts de `scratch/` dans l'ordre** : garde l'histoire, mais donnerait sûrement une base différente de la vraie, sans moyen simple de le savoir. Écartée.
3. **Dump officiel (`supabase db dump` ou `pg_dump`)** : exact, mais demande le mot de passe de la base, que je ne saisis pas. Il reste possible plus tard, par l'utilisateur.

## Laissé au constructeur
- **Version du fichier** : la photo prend la version de la dernière migration appliquée (`20261214224703`). Elle « couvre » ainsi tout l'existant jusque-là, et les prochaines migrations auront des versions plus récentes. *(choix du controller)*
- **Préambule de test dans Docker** : la base jetable doit simuler ce que Supabase fournit d'office (rôles `anon`, `authenticated`, `service_role`, `auth.users`, `auth.uid()`, schéma `storage`, publication `supabase_realtime`). Ce préambule vit dans `supabase/test/` et ne fait pas partie de la photo.
