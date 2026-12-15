# Schéma Supabase versionné — plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Construire `supabase/` : une migration de départ, photo de la base réelle, vérifiée dans un Postgres jetable et en CI ; les anciens scripts archivés ; la règle des migrations écrite dans `CLAUDE.md`.

**Architecture:**
- **Extraction** : des requêtes de lecture sur les catalogues Postgres du projet Supabase, lancées avec l'outil `execute_sql` du connecteur Supabase, produisent le SQL de la photo et une empreinte de la structure.
- **Vérification** : un script lance `postgres:17` dans Docker. Il applique un préambule qui simule ce que Supabase fournit d'office, puis la photo, et compare l'empreinte obtenue à celle de la vraie base.
- **CI** : un job Linux de `ci.yml` refait cette vérification à chaque push.

**Tech Stack:** PostgreSQL 17 (catalogues `pg_catalog` / `information_schema`), Docker, bash, GitHub Actions.

**Spec:** `docs/superpowers/specs/2026-12-15-schema-supabase-design.md`

## Global Constraints

- **Supabase en lecture seule.** Seul l'outil `execute_sql` avec des `SELECT` est utilisé. Jamais `apply_migration`, ni d'écriture, ni de changement de l'historique des migrations. Projet : `yizxrntlerzfniqkdvfg`.
- **Ni données, ni secrets** : aucune ligne de table, aucune clé, rien de `vault`.
- **Périmètre de la photo** : seulement ce qu'EmuWorld a ajouté :
  - extensions `pgcrypto`, `uuid-ossp` ;
  - schéma `public` : tables, colonnes, défauts, contraintes, index, RLS, règles d'accès, fonctions, déclencheurs, vues ;
  - droits qui diffèrent des droits par défaut de Supabase ;
  - lignes de `storage.buckets` (id, name, public, file_size_limit, allowed_mime_types) et règles d'accès de `storage.objects` ;
  - tables de la publication `supabase_realtime`.

  Les schémas internes (`auth`, `storage` hors buckets et règles, `realtime`, `vault`…) et les déclencheurs propres à Supabase n'y entrent pas.
- **Fichier** : `supabase/migrations/20261214224703_baseline.sql`.
- **Ordre du fichier** :
  1. `set check_function_bodies = off;`
  2. extensions ;
  3. tables sans clés étrangères ;
  4. clés étrangères (`alter table … add constraint`) ;
  5. index ;
  6. fonctions ;
  7. vues ;
  8. déclencheurs ;
  9. RLS (`enable`, puis `force` si utilisé) ;
  10. règles d'accès ;
  11. droits ;
  12. espaces de stockage (`insert … on conflict (id) do nothing`) ;
  13. règles d'accès du stockage ;
  14. publication.
- **Rejouable sur une base vierge** : la photo passe sans erreur avec `psql -v ON_ERROR_STOP=1`.
- **Le dépôt est public** : rien de personnel dans les fichiers, ni identifiant d'utilisateur ni e-mail. Si une règle d'accès contient un identifiant en dur, on ne le copie pas tel quel : on s'arrête et on demande.
- **Branche** : `schema-supabase`.

## Review Focus

1. **Les dépendances** : une fonction SQL qui lit une table, une vue qui en lit une autre, une règle d'accès qui appelle une fonction. La photo doit passer dans l'ordre imposé, grâce à `check_function_bodies = off` et aux clés étrangères ajoutées après les tables.
2. **Les définitions complètes des fonctions** : `security definer`, `set search_path`, la langue et la volatilité. Ces attributs protègent la base ; s'ils disparaissent de la photo, la base recréée est moins sûre.
3. **Les droits retirés par les correctifs de sécurité** (v2.5.0 à v2.6.0, par exemple des `revoke` sur des colonnes ou des fonctions) : ils doivent figurer dans la photo, sinon la base recréée redonne ces droits.
4. **Les règles d'accès** : même commande (`select`, `insert`…), mêmes rôles, `permissive` ou `restrictive`, mêmes clauses `using` / `with check`. L'empreinte doit les comparer en entier, pas seulement leur nom.
5. **Le préambule de test** ne doit rien masquer : il crée uniquement ce que Supabase fournit d'office, et aucun objet d'EmuWorld.

---

### Task 1: Empreinte de la structure et empreinte de la vraie base

**Files:**
- Create: `supabase/fingerprint.sql` : une seule requête `SELECT`. Elle renvoie une colonne `line text`, triée, avec une ligne par élément :
  - `table|<nom>` ;
  - `column|<table>|<colonne>|<type formaté>|<défaut>|<not null>` ;
  - `constraint|<table>|<nom>|<pg_get_constraintdef>` ;
  - `index|<table>|<nom>|<pg_get_indexdef>` ;
  - `rls|<table>|<enabled>|<forced>` ;
  - `policy|<schema>.<table>|<nom>|<cmd>|<permissive>|<roles triés>|<qual>|<with_check>` ;
  - `function|<signature>|<md5(pg_get_functiondef)>` ;
  - `trigger|<table>|<pg_get_triggerdef>` ;
  - `view|<nom>|<md5(pg_get_viewdef)>` ;
  - `grant|<objet>|<rôle>|<privilège>` : seulement pour les rôles `anon` et `authenticated` sur les tables, colonnes et fonctions de `public` ;
  - `bucket|<id>|<public>|<file_size_limit>|<allowed_mime_types>` ;
  - `realtime|<table>` ;
  - `extension|<nom>`, pour `pgcrypto` et `uuid-ossp` seulement.
- Create: `supabase/test/live-fingerprint.txt` : le résultat de cette requête sur la vraie base, une ligne par entrée.

**Interfaces:**
- Produces: `supabase/fingerprint.sql`, run identically by `execute_sql` (live) and by `psql` (Docker, Task 3); `supabase/test/live-fingerprint.txt` is the reference Task 3 compares against.

- [ ] **Step 1: Écrire `fingerprint.sql`** : schéma `public` (et `storage.objects` pour les règles d'accès), objets d'extensions exclus. Les fonctions sont repérées par `pg_get_function_identity_arguments`.
- [ ] **Step 2: L'exécuter sur la vraie base** avec `execute_sql`, puis écrire le résultat dans `live-fingerprint.txt`.
  Expected : 23 lignes `table|`, 69 lignes `policy|public.`, 9 lignes `policy|storage.objects`, 8 `function|`, 7 `trigger|`, 2 `view|`, 3 `bucket|`, 8 `realtime|`, 2 `extension|`.
- [ ] **Step 3: Relire le fichier** : aucun e-mail, aucun UUID d'utilisateur, aucun secret. S'il y en a un, s'arrêter et le signaler.
- [ ] **Step 4: Commit**

```bash
git add -- supabase/fingerprint.sql supabase/test/live-fingerprint.txt
git commit -m "feat(supabase): structure fingerprint of the live database"
```

### Task 2: La photo `20261214224703_baseline.sql`

**Files:**
- Create: `supabase/tools/extract_baseline.sql` : les requêtes de lecture qui génèrent chaque partie du fichier, dans l'ordre des Global Constraints, pour pouvoir refaire la photo plus tard.
  - Les tables sont reconstruites depuis `pg_attribute`, `format_type` et `pg_get_expr` pour les défauts ; les contraintes avec `pg_get_constraintdef`.
  - Les index (hors ceux des contraintes) avec `pg_get_indexdef`.
  - Les fonctions avec `pg_get_functiondef`, les vues avec `pg_get_viewdef`, les déclencheurs avec `pg_get_triggerdef`.
  - Les règles d'accès sont reconstruites en `create policy` à partir de `pg_policy` (`polpermissive`, `polroles`, `polcmd`, `pg_get_expr(polqual)`, `pg_get_expr(polwithcheck)`).
  - Les droits viennent de `aclexplode` sur `relacl`, `attacl` et `proacl` : sur les tables, colonnes et fonctions de `public`, pour `anon` et `authenticated`, on écrit la différence avec les droits par défaut de Supabase (`all` pour ces deux rôles sur les tables et fonctions). Ça donne des `revoke` et des `grant`.
- Create: `supabase/migrations/20261214224703_baseline.sql` : la sortie de ces requêtes, assemblée. Un en-tête en commentaire donne la date de la photo et rappelle la règle de `supabase/README.md`.

**Interfaces:**
- Consumes: `supabase/fingerprint.sql` (Task 1), to self-check that every `table|`, `policy|`, `function|`, `trigger|`, `view|`, `bucket|`, `realtime|` line of `live-fingerprint.txt` has a matching statement in the file.
- Produces: the baseline file Task 3 applies.

- [ ] **Step 1: Écrire `extract_baseline.sql`** et l'exécuter partie par partie avec `execute_sql`.
- [ ] **Step 2: Assembler `20261214224703_baseline.sql`.** Vérifier qu'il contient :
  - 23 `create table public.` ;
  - 69 `create policy` sur `public.` et 9 sur `storage.objects` ;
  - 8 `create or replace function public.` ;
  - 7 `create trigger` et 2 `create or replace view` ;
  - 3 inserts de buckets ;
  - 8 tables ajoutées à `supabase_realtime`.
- [ ] **Step 3: Relire pour la sécurité** : aucune donnée, aucun secret, aucun identifiant personnel, et `security definer` / `search_path` présents comme dans la base.
- [ ] **Step 4: Commit**

```bash
git add -- supabase/tools/extract_baseline.sql supabase/migrations/20261214224703_baseline.sql
git commit -m "feat(supabase): baseline migration, a snapshot of the live schema"
```

### Task 3: Vérification dans Docker et en CI

**Files:**
- Create: `supabase/test/prelude.sql`. Il crée **uniquement** ce que Supabase fournit d'office :
  - les rôles `anon`, `authenticated`, `service_role` (nologin) ;
  - les schémas `auth` et `storage` ;
  - `auth.users(id uuid primary key, email text, raw_user_meta_data jsonb, created_at timestamptz default now())` ;
  - les fonctions `auth.uid()`, `auth.role()` et `auth.jwt()` en `language sql stable`, qui lisent `current_setting('request.jwt.claim…', true)` ;
  - `storage.buckets(id text primary key, name text not null, owner uuid, public boolean default false, file_size_limit bigint, allowed_mime_types text[], created_at timestamptz default now(), updated_at timestamptz default now())` ;
  - `storage.objects(id uuid primary key default gen_random_uuid(), bucket_id text references storage.buckets(id), name text, owner uuid, metadata jsonb, created_at timestamptz default now())`, avec RLS activé ;
  - la fonction `storage.foldername(text) returns text[]` ;
  - `create publication supabase_realtime;`.

  Si la photo appelle une autre fonction fournie par Supabase, on l'ajoute au préambule avec la même signature, et on le note dans le rapport.
- Create: `supabase/test/verify.sh` (bash, utilisable sous Git Bash et Linux) :
  1. lance `docker run -d --rm -e POSTGRES_PASSWORD=test -p 55432:5432 postgres:17` et attend `pg_isready` ;
  2. applique le préambule puis la photo avec `psql -v ON_ERROR_STOP=1` ;
  3. exécute `fingerprint.sql` en sortie texte (`-At`) ;
  4. compare avec `diff` à `live-fingerprint.txt` ;
  5. arrête le conteneur, même en cas d'échec (`trap`).

  `psql` s'exécute dans le conteneur (`docker exec`), pas besoin de l'installer sur le PC. Code retour 0 seulement si tout passe et que `diff` est vide.
- Modify: `package.json` : script `"test:db": "bash supabase/test/verify.sh"`. Il n'entre **pas** dans `test:all`, car Docker n'est pas toujours lancé sur le PC.
- Modify: `.github/workflows/ci.yml` : un job `database` sur `ubuntu-22.04` (Docker y est disponible), avec checkout puis `bash supabase/test/verify.sh`.

**Interfaces:**
- Consumes: `supabase/fingerprint.sql`, `supabase/test/live-fingerprint.txt` (Task 1), `supabase/migrations/20261214224703_baseline.sql` (Task 2).

- [ ] **Step 1: Écrire `prelude.sql` et `verify.sh`.**
- [ ] **Step 2: Lancer `npm run test:db`** (Docker Desktop doit tourner).
  Expected : la photo s'applique sans erreur et le `diff` est vide.
- [ ] **Step 3: Contrôler que la vérification sait échouer.** Retirer temporairement une règle d'accès de la photo et relancer : le `diff` doit montrer la ligne `policy|` manquante et le code retour doit être 1. Remettre la règle ensuite.
- [ ] **Step 4: Gérer un `diff` non vide**, en corrigeant le bon fichier :
  - si l'écart vient de la photo, corriger la photo ou `extract_baseline.sql` ;
  - si c'est un artefact du préambule (un objet fourni d'office), le corriger dans le préambule ;
  - ne jamais modifier `live-fingerprint.txt` à la main.
- [ ] **Step 5: Commit**

```bash
git add -- supabase/test/prelude.sql supabase/test/verify.sh package.json .github/workflows/ci.yml
git commit -m "test(supabase): rebuild the baseline in a throwaway Postgres and compare it to the live schema"
```

### Task 4: Archive, README, règle, plan

**Files:**
- Move: tous les `scratch/*.sql` vers `supabase/archive/`. Les fichiers suivis passent par `git mv`, et la modification non commitée de `supabase_challenges_schema.sql` part avec. Les 2 fichiers non suivis (`supabase_friends_schema.sql`, `supabase_profile_rls_fix.sql`) sont déplacés puis ajoutés.
- Modify: les commentaires qui citent `scratch/supabase_*.sql` pointent vers `supabase/archive/` :
  - `src/App.tsx`, lignes 238, 271, 4103 et 4287 (CRLF : `git -c core.autocrlf=false add`) ;
  - `src/challengeSync.ts` ;
  - `src/lobbyApi.test.ts`, dans le titre du `describe` ;
  - le texte du `console.warn` en 271.
- Create: `supabase/README.md`, en français, avec :
  - ce que contient le dossier ;
  - comment recréer la base sur un projet vierge (coller la photo dans l'éditeur SQL, ou utiliser l'outil officiel) ;
  - comment ajouter une migration (nom, version, `apply_migration` avec le même nom) ;
  - comment refaire l'empreinte et la vérification (`npm run test:db`) ;
  - ce qui n'est pas couvert : données, configuration d'auth, fonctions Edge.
- Modify: `CLAUDE.md` : ajouter dans la Project Structure `supabase/` (migrations, archive, test), et dans les Mandatory Rules une règle **Supabase** : chaque changement de schéma est un nouveau fichier `supabase/migrations/<version>_<nom>.sql`, appliqué avec le même nom, et `supabase/test/live-fingerprint.txt` est régénéré.
- Modify: `scratch/plan.md`, ligne « Versionner le schéma Supabase » : passer à `[~]` avec « photo de la base + vérification Docker/CI faites (15/12) ; tests des règles d'accès table par table à faire ».

- [ ] **Step 1: Déplacer et mettre à jour les références.** Vérifier avec `grep -rn "scratch/supabase" src src-tauri CLAUDE.md` : aucune référence ne doit rester.
- [ ] **Step 2: Lancer `npm run test:all`.** Expected : exit 0, car le titre de test renommé passe toujours.
- [ ] **Step 3: Commit**

```bash
# never `git add -A -- scratch`: scratch/ holds other untracked notes that must stay out
git add -A -- supabase
git add -u -- scratch
git add -- src/challengeSync.ts src/lobbyApi.test.ts CLAUDE.md
git -c core.autocrlf=false add -- src/App.tsx
git commit -m "chore(supabase): archive the old SQL scripts, document the migrations rule"
```
