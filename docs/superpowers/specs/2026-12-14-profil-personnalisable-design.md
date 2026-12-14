# Profil personnalisable — mini-spec

Date : 2026-12-14 · Taille : petit chantier · Item du plan : « Profil personnalisable » (`scratch/plan.md`, Social & profil)

## Pourquoi

Le profil qu'un joueur partage (fenêtre « profil d'ami » dans l'app, page publique `#/u/<pseudo>` sur GitHub Pages) n'est aujourd'hui qu'une page de stats. Le but : qu'il ait l'air d'être le sien, avec une bannière, une bio, un jeu épinglé et des badges mis en avant.

## Objectifs

- Une **bannière** à choisir parmi **8 styles prédéfinis** (dégradés / couleurs de consoles, dans la palette v3). Pas d'image envoyée par le joueur.
- Une **bio** courte : 160 caractères maximum, texte brut (ni lien cliquable ni HTML).
- Un **jeu épinglé**, choisi dans sa propre bibliothèque synchronisée (`playtime_games` : console + nom).
- Jusqu'à **3 succès mis en avant**, uniquement parmi ceux déjà débloqués (`user_achievements`).
- Affichage dans la **fenêtre profil d'ami** de l'app et sur la **page publique** du web panel : bannière en haut, bio sous le pseudo, jeu épinglé et badges sur une ligne dédiée.
- Modification **dans l'app** : une section « Personnaliser mon profil », à côté de l'endroit où on change déjà son avatar.

## Hors sujet

- Images de bannière envoyées par le joueur (refusé : stockage et modération).
- Modification depuis le web panel (lecture seule là-bas pour cette version).
- Changer les règles d'accès actuelles de `profiles`.

## À éviter absolument

- Un profil privé dont la bio, le jeu épinglé ou les badges seraient lisibles par n'importe qui depuis l'API.
- Pouvoir mettre en avant un succès non débloqué.
- Une bio qui injecte du HTML ou un lien dans la page publique.

## Approches envisagées

1. **Table à part `profile_showcase`** — *choisie par l'utilisateur.* Règles d'accès propres : lecture par le joueur, ses amis acceptés, et tout le monde si `profiles.public_profile` est vrai. Coût : une requête de plus à l'ouverture d'un profil.
2. Quatre colonnes de plus sur `profiles` — rejetée : `profiles` est lisible par tout le monde (politique `Profiles are viewable by everyone`), donc un profil privé ne le serait qu'à l'affichage ; restreindre cette lecture casserait pseudos et avatars dans les amis, lobbies et classement.
3. Une colonne JSONB sur `profiles` — même problème que la 2.

## Données (Supabase)

Table `public.profile_showcase` :

| Colonne | Type | Règle |
|---|---|---|
| `user_id` | uuid, clé primaire, → `profiles.id` (suppression en cascade) | |
| `banner` | text, nullable | dans la liste des 8 identifiants de styles (CHECK) ; null = style par défaut |
| `bio` | text, nullable | ≤ 160 caractères (CHECK) |
| `pinned_console` / `pinned_game` | text, nullable | les deux ou aucun |
| `featured_badges` | text[], défaut `{}` | ≤ 3 éléments (CHECK) |
| `updated_at` | timestamptz | |

Règles d'accès (RLS) :
- **Lecture** : `auth.uid() = user_id`, ou le profil est public, ou une amitié `accepted` existe entre `auth.uid()` et `user_id` (dans un sens ou l'autre, table `friendships`).
- **Écriture / suppression** : seulement `auth.uid() = user_id`, et chaque élément de `featured_badges` doit figurer dans les succès débloqués du joueur.

La migration est écrite dans `scratch/supabase_profile_showcase.sql` (convention actuelle du projet) et **appliquée seulement avec l'accord de l'utilisateur**.

## Règles du projet à respecter

i18n FR/EN pour chaque texte, `gamepad-nav-item` sur chaque élément interactif, une ligne de changelog dans la prochaine version (la 3.2.1 est publiée), des tests qui échouent sans le changement (Vitest pour l'UI et les règles de validation, faux backend Supabase des tests existants), `npm run test:all` vert, commit + push, item coché dans `scratch/plan.md`.

## Laissé au développeur

- Les 8 styles exacts (noms, dégradés) dans la palette v3, et leur rendu identique dans l'app et le web panel.
- L'emplacement exact de la section « Personnaliser » à côté de l'avatar.
- Comment le jeu épinglé s'affiche quand la jaquette n'est pas disponible (nom + console au minimum).
- Le découpage en composants (un `ProfileShowcase.tsx` séparé plutôt que d'ajouter à `App.tsx`).
