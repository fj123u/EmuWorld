# Profil personnalisable — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let a player give their profile a preset banner, a short bio, a pinned game and up to 3 featured achievements, shown in the app's friend-profile window and on the public web profile.

**Architecture:** A new Supabase table `profile_showcase` (one row per player, RLS: owner writes; owner, accepted friends, or everyone when `profiles.public_profile` reads). A pure TypeScript module `src/profileShowcase.ts` holds the banner list, limits, row mapping and Supabase load/save; `src/ProfileShowcase.tsx` holds the display (`ShowcaseView`) and the editor (`ShowcaseEditor`). The web panel (`web-panel/index.html`, inline classic script) reads the same table and renders the same banners from its own copy of the list, kept identical by a test.

**Tech Stack:** React 19 + TypeScript, Vitest + Testing Library, supabase-js v2, Supabase Postgres (RLS), static HTML/JS web panel.

**Spec:** `docs/superpowers/specs/2026-12-14-profil-personnalisable-design.md`

## Global Constraints

- Banner: one of **8 preset styles**, no uploaded image. Bio: **≤ 160 characters**, plain text, no HTML, no clickable link. Featured badges: **≤ 3**, only unlocked achievements. Pinned game: console + name, both or none.
- A private profile's showcase must not be readable by anyone but its owner and accepted friends — enforced by RLS, not only by the UI.
- `profiles` policies stay untouched.
- Every app text through `t("…")` with keys in both `src/i18n/fr.ts` and `src/i18n/en.ts` (the web panel stays English, as today).
- Every interactive element in the app has `gamepad-nav-item` or is a `.btn`.
- Supabase writes (the migration, the RLS check transaction) only after the user says yes in chat.
- Changelog: new entry `3.3.0` at the top of `src/changelog.ts` (3.2.1 is released). `npm run test:all` green before each commit; commit + push after each task.

## Review Focus

1. **Viewing a showcase you may not read** (private profile, not a friend) or a player who never set one → the friend window and web profile look exactly like today, no error. → Task 3 and Task 5 tests.
2. **A featured badge id the viewer's app doesn't know** (renamed/removed achievement) → that badge is skipped, the others still show. → Task 3 test.
3. **Save refused by the database** (e.g. a badge unlocked locally but not yet synced to `user_achievements`) → error toast, the editor keeps what the player typed. → Task 4 test.
4. **Bio containing `<b>`, `<script>` or line breaks** → shown as literal text in the app and escaped by `esc()` in the web panel. → Task 3 and Task 5 tests.
5. **Pinned game no longer in the library** → still shown by name + console; the editor still offers "none". → Task 3 and Task 4 tests.

---

### Task 1: Supabase table and RLS

**Files:**
- Create: `scratch/supabase_profile_showcase.sql`

**Interfaces:**
- Produces: table `public.profile_showcase(user_id uuid pk → profiles.id on delete cascade, banner text null, bio text null, pinned_console text null, pinned_game text null, featured_badges text[] not null default '{}', updated_at timestamptz not null default now())`.

- [ ] **Step 1: Write the migration** in `scratch/supabase_profile_showcase.sql`:
  - CHECKs: `banner is null or banner in ('sky','sunset','mint','grape','ember','forest','ocean','night')`; `bio is null or char_length(bio) <= 160`; `(pinned_console is null) = (pinned_game is null)`; `cardinality(featured_badges) <= 3`.
  - `alter table … enable row level security`.
  - Policy `showcase_read` (SELECT): `auth.uid() = user_id or exists (select 1 from profiles p where p.id = user_id and p.public_profile) or exists (select 1 from friendships f where f.status = 'accepted' and ((f.requester_id = auth.uid() and f.addressee_id = user_id) or (f.addressee_id = auth.uid() and f.requester_id = user_id)))`.
  - Policies `showcase_insert` / `showcase_update` (with check) and `showcase_delete` (using): `auth.uid() = user_id`; insert/update also require `featured_badges <@ coalesce((select array_agg(ua.achievement_id) from user_achievements ua where ua.user_id = auth.uid()), '{}')`.
- [ ] **Step 2: Show the SQL to the user and wait for their yes.** Then apply it with the Supabase `apply_migration` tool (name `profile_showcase`).
- [ ] **Step 3: Check the rules in a rolled-back transaction** (`execute_sql`, after the same yes): `begin; set local role authenticated; set local request.jwt.claims = '{"sub":"<a real user id>"}';` then assert that inserting a row for another `user_id` fails, that `featured_badges` with an id the user hasn't unlocked fails, that a 161-character bio fails, and that the user's own valid row inserts; `rollback;`. Expected: exactly the three failures above, the last insert succeeds, nothing persists.
- [ ] **Step 4: Run `get_advisors` (security)** — expected: no new warning on `profile_showcase`.
- [ ] **Step 5: Commit** `scratch/supabase_profile_showcase.sql` (`feat(supabase): profile_showcase table with its access rules`) and push.

### Task 2: Showcase model and Supabase access

**Files:**
- Create: `src/profileShowcase.ts`, `src/profileShowcase.test.ts`

**Interfaces:**
- Produces:
  - `export const BANNER_STYLES: readonly { id: BannerId; gradient: string }[]` — the 8 ids of Task 1 in that order, gradients in the v3 palette (the `--grad` sky → periwinkle → mauve family for `sky`).
  - `export type BannerId = 'sky'|'sunset'|'mint'|'grape'|'ember'|'forest'|'ocean'|'night'`
  - `export const BIO_MAX = 160; export const MAX_BADGES = 3;`
  - `export interface Showcase { banner: BannerId | null; bio: string; pinned: { console: string; name: string } | null; badges: string[] }`
  - `export const EMPTY_SHOWCASE: Showcase`
  - `export function cleanShowcase(s: Showcase, unlockedIds: string[]): Showcase` — trims the bio and cuts it to `BIO_MAX`, drops an unknown banner (→ null), keeps only unlocked, distinct badges, at most `MAX_BADGES`, in the order given.
  - `export function fromRow(row: Record<string, unknown> | null): Showcase | null` / `export function toRow(userId: string, s: Showcase): Record<string, unknown>`
  - `export async function loadShowcase(userId: string): Promise<Showcase | null>` — `maybeSingle()`; null on no row, on error, or when RLS hides it.
  - `export async function saveShowcase(userId: string, s: Showcase): Promise<void>` — upsert on `user_id`, throws the Supabase error message.

- [ ] **Step 1: Write the failing tests** in `src/profileShowcase.test.ts`:
  - `BANNER_STYLES` has 8 entries whose ids equal `['sky','sunset','mint','grape','ember','forest','ocean','night']`.
  - `cleanShowcase({ banner: 'nope' as BannerId, bio: '  ' + 'x'.repeat(200), pinned: null, badges: ['a','b','a','c','d','locked'] }, ['a','b','c','d'])` → `{ banner: null, bio: 'x'.repeat(160), pinned: null, badges: ['a','b','c'] }`.
  - `fromRow(null)` → `null`; `fromRow({ banner: 'mint', bio: null, pinned_console: 'Nintendo DS', pinned_game: 'Phoenix Wright', featured_badges: ['library_10'] })` → `{ banner: 'mint', bio: '', pinned: { console: 'Nintendo DS', name: 'Phoenix Wright' }, badges: ['library_10'] }`.
  - `toRow('u1', { ...EMPTY_SHOWCASE, bio: '' })` has `bio: null`, `pinned_console: null`, `pinned_game: null`, `featured_badges: []`, `user_id: 'u1'`.
- [ ] **Step 2: Run** `npx vitest run src/profileShowcase.test.ts` — expected: FAIL (module not found).
- [ ] **Step 3: Implement** `src/profileShowcase.ts` with the interfaces above (supabase client from `./supabase`).
- [ ] **Step 4: Run** the same command — expected: PASS.
- [ ] **Step 5: Commit** (`feat(profile): showcase model and Supabase access`), `npm run test:all` green, push.

### Task 3: Showcase in the friend-profile window

**Files:**
- Create: `src/ProfileShowcase.tsx` (display part), `src/ProfileShowcase.test.tsx`
- Modify: `src/App.tsx` (`viewFriendProfile` ~l.2633, `friendProfile` state ~l.1741, modal ~l.7984), `src/App.css`, `src/i18n/fr.ts`, `src/i18n/en.ts`

**Interfaces:**
- Consumes: `Showcase`, `BANNER_STYLES`, `loadShowcase` (Task 2); `AchievementItem` (App.tsx l.297, from `invoke("get_achievements")`).
- Produces: `export function ShowcaseView(props: { showcase: Showcase | null; achievements: { id: string; name: string; icon: string }[] }): JSX.Element | null` — returns `null` when `showcase` is null or empty; otherwise a banner strip (`style.background` = the style's gradient, class `showcase__banner`), the bio as text (`white-space: pre-line`), the pinned game (name + console), and the known featured badges (icon + name, unknown ids skipped). `friendProfile` gains `showcase: Showcase | null`.

- [ ] **Step 1: Write the failing tests** in `src/ProfileShowcase.test.tsx`:
  - `ShowcaseView` with `showcase={null}` renders nothing (`container` is empty).
  - With `{ banner: 'grape', bio: '<b>salut</b>\nça va', pinned: { console: 'PlayStation 3', name: 'Adventure Time' }, badges: ['library_10', 'gone'] }` and achievements `[{ id: 'library_10', name: 'Collectionneur', icon: '📚' }]`: the text `<b>salut</b>` is present literally (no `b` element), "Adventure Time" and "PlayStation 3" are shown, "Collectionneur" is shown, and exactly one badge element is rendered.
  - `src/App.test.tsx`: opening a friend's profile still renders the window when the Supabase stub returns no showcase (existing stub → `data: []`), i.e. `fromRow` of a non-object yields null without throwing.
- [ ] **Step 2: Run** `npx vitest run src/ProfileShowcase.test.tsx` — expected: FAIL.
- [ ] **Step 3: Implement** `ShowcaseView`; in `viewFriendProfile` load `loadShowcase(friendId)` alongside the existing queries and store it; render `<ShowcaseView>` at the top of the friend window with the app's achievements list. Labels ("Jeu épinglé", "Badges") as `profile.pinnedGame` / `profile.featuredBadges` in FR and EN. CSS in `App.css` under `.showcase*`.
- [ ] **Step 4: Run** `npx vitest run src/ProfileShowcase.test.tsx src/App.test.tsx src/i18n` — expected: PASS.
- [ ] **Step 5: Commit** (`feat(profile): banner, bio, pinned game and badges in the friend window`), `npm run test:all` green, push.

### Task 4: "Personnaliser mon profil" editor

**Files:**
- Modify: `src/ProfileShowcase.tsx` (editor part), `src/ProfileShowcase.test.tsx`, `src/App.tsx` (account modal, after the avatar section ~l.9861), `src/App.css`, `src/i18n/fr.ts`, `src/i18n/en.ts`

**Interfaces:**
- Consumes: `Showcase`, `EMPTY_SHOWCASE`, `BANNER_STYLES`, `BIO_MAX`, `MAX_BADGES`, `cleanShowcase`, `loadShowcase`, `saveShowcase` (Task 2).
- Produces: `export function ShowcaseEditor(props: { initial: Showcase | null; games: { console: string; name: string }[]; unlocked: { id: string; name: string; icon: string }[]; onSave: (s: Showcase) => Promise<void> }): JSX.Element` — 8 banner swatch buttons plus "none", a bio textarea with a live `n/160` counter (`maxLength={BIO_MAX}`), a pinned-game select ("aucun" + the games, plus the current pin if it is no longer in the list), badge toggles limited to `MAX_BADGES` (further toggles disabled), and a Save `.btn`. Every control has `gamepad-nav-item`. On save it calls `onSave(cleanShowcase(state, unlockedIds))`; on rejection it keeps the state.

- [ ] **Step 1: Write the failing tests** in `src/ProfileShowcase.test.tsx`:
  - Typing 170 characters in the bio leaves 160 and the counter shows `160/160`.
  - With 4 unlocked achievements, after selecting 3 badges the 4th toggle is disabled.
  - Clicking Save with banner `ocean` calls `onSave` once with `banner: 'ocean'`.
  - When `onSave` rejects with `new Error('new row violates row-level security policy')`, the typed bio is still in the textarea after the rejection.
  - With `initial.pinned = { console: 'SNES', name: 'Old Game' }` and `games` not containing it, the select still has an option "Old Game" and an option for none.
- [ ] **Step 2: Run** `npx vitest run src/ProfileShowcase.test.tsx` — expected: the new tests FAIL.
- [ ] **Step 3: Implement** `ShowcaseEditor`; in the account modal (signed-in only) load `loadShowcase(user.id)` when it opens, pass the library games (console + name, deduplicated) and the unlocked achievements, and in `onSave` call `saveShowcase` then show `toast.showcaseSaved`, or show `toast.showcaseError` with the message and rethrow. Keys under `profile.*` and `toast.*` in FR and EN (section title "Personnaliser mon profil" / "Customize my profile").
- [ ] **Step 4: Run** `npx vitest run src/ProfileShowcase.test.tsx src/App.test.tsx src/i18n` — expected: PASS.
- [ ] **Step 5: Commit** (`feat(profile): customize banner, bio, pinned game and badges`), `npm run test:all` green, push.

### Task 5: Showcase on the public web profile

**Files:**
- Modify: `web-panel/index.html` (`renderProfile` ~l.1200 and the hero ~l.1389, CSS block)
- Create: `src/webPanelShowcase.test.ts`

**Interfaces:**
- Consumes: table `profile_showcase` (Task 1); `BANNER_STYLES` (Task 2) for the test; the page's own `ACHIEVEMENTS` list (~l.941) and `esc()` (~l.639).
- Produces: in the page, `const SHOWCASE_BANNERS = { sky: '…', … }` (same ids and gradients as `BANNER_STYLES`) and `function renderShowcase(showcase)` returning HTML (empty string when null).

- [ ] **Step 1: Write the failing test** in `src/webPanelShowcase.test.ts` (reads `web-panel/index.html` as text, like `src/webPanel.test.ts`):
  - for every entry of `BANNER_STYLES`, the page contains `${id}: '${gradient}'`;
  - the page queries `from('profile_showcase')`;
  - the bio is written through `esc(` (the page contains `esc(showcase.bio`).
- [ ] **Step 2: Run** `npx vitest run src/webPanelShowcase.test.ts` — expected: FAIL.
- [ ] **Step 3: Implement**: after the profile is resolved, fetch `profile_showcase` by `user_id` with the same client (`.maybeSingle()`; error or no row → no showcase); add `SHOWCASE_BANNERS` and `renderShowcase`: banner strip above the hero, bio (escaped, `white-space: pre-line`), "Pinned: <name> · <console>", featured badges from `ACHIEVEMENTS` (unknown ids skipped).
- [ ] **Step 4: Run** `npx vitest run src/webPanelShowcase.test.ts src/webPanel.test.ts` — expected: PASS. Then open the page locally in the browser pane on your own public profile and check the banner, bio and badges render, and that a profile without showcase looks as before.
- [ ] **Step 5: Commit** (`feat(web-panel): banner, bio, pinned game and badges on the public profile`), `npm run test:all` green, push (the Pages workflow publishes it).

### Task 6: Changelog, plan, final check

**Files:**
- Modify: `src/changelog.ts`, `scratch/plan.md`

- [ ] **Step 1:** Add the `3.3.0` entry at the top of `src/changelog.ts` (date of the day) with one line: "🎨 Profil personnalisable : bannière, bio, jeu épinglé et 3 succès mis en avant, visibles par tes amis et sur ton profil public (s'il est public)".
- [ ] **Step 2:** In `scratch/plan.md`, move "Profil personnalisable" to ✅ Fait with the date, and rewrite "Linux / macOS" as done for Linux (3.2.0) with macOS remaining.
- [ ] **Step 3: Run** `npm run test:all` — expected: all green (`src/changelog.test.ts` included).
- [ ] **Step 4: Commit** (`docs: changelog 3.3.0 and plan for the customizable profile`) and push; check the CI run of the push is green.
