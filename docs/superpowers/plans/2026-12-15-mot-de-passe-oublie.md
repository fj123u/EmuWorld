# « Mot de passe oublié ? » Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** let a player reset a forgotten e-mail password from the login window, coming back into the app through the existing auth callback.

**Architecture:** pure logic in `src/passwordReset.ts` (validation, Supabase calls through a narrow auth interface), UI in `src/PasswordReset.tsx` (two small components), thin wiring in `App.tsx` (login-modal mode, recovery detection in the existing `oauth-callback` listener).

**Tech Stack:** React 19, Supabase JS v2 (PKCE), Vitest + Testing Library.

**Spec:** docs/superpowers/specs/2026-12-15-mot-de-passe-oublie-design.md

## Global Constraints

- Every visible text through `t("…")`, keys in both `src/i18n/fr.ts` and `src/i18n/en.ts`.
- Every new interactive element has the class `gamepad-nav-item`.
- Minimum password length 6; `redirectTo` is `authCallbackUrl()`.
- Logs through `invoke("log_event", { level, message })` prefixed `Mot de passe: `; never the e-mail or the password.
- Same success message whether the account exists or not.
- Changelog: one 🔑 line in the 3.3.0 entry of `src/changelog.ts`.

## Review Focus

1. The recovery code arrives while the login modal is closed: the new-password window must still open.
2. A normal OAuth sign-in (Google/Discord) through the same callback must NOT open the new-password window.
3. Double click on « Envoyer » / « Enregistrer »: one request only (button disabled while pending).
4. An error from Supabase that matches nothing must still be shown (raw message), never swallowed.
5. Closing the new-password window without saving leaves the player signed in with the old password unchanged (no crash, no stuck state).

---

### Task 1: Logic and error messages

**Files:** Create `src/passwordReset.ts`, `src/passwordReset.test.ts`; Modify `src/authErrors.ts`, `src/authErrors.test.ts`, `src/i18n/fr.ts`, `src/i18n/en.ts`.

**Interfaces — Produces:**
- `export const MIN_PASSWORD_LENGTH = 6`
- `export type ResetAuth = { resetPasswordForEmail(email: string, options: { redirectTo: string }): Promise<{ error: { message: string } | null }>; updateUser(attrs: { password: string }): Promise<{ error: { message: string } | null }> }`
- `export function emailProblem(email: string): "auth.resetEmailMissing" | null` (empty or no `@` after trim)
- `export function newPasswordProblem(password: string, confirm: string): "auth.passwordTooShort" | "auth.passwordMismatch" | null`
- `export async function requestPasswordReset(auth: ResetAuth, email: string, redirectTo: string): Promise<string | null>` — trims the e-mail; returns the Supabase error message or `null`.
- `export async function saveNewPassword(auth: ResetAuth, password: string): Promise<string | null>`
- `export function isRecoveryExchange(data: { redirectType?: string | null } | null | undefined): boolean` — true only for `"PASSWORD_RECOVERY"`.
- `authErrorMessage` new mappings → keys `auth.emailRateLimit` (`email rate limit exceeded`), `auth.emailNotAuthorized` (`Email address not authorized`), `auth.resetLinkInvalid` (`invalid flow state` | `code verifier` | `expired`), `auth.samePassword` (`should be different`), `auth.passwordTooShort` (`Password should be at least`).

- [ ] Step 1: tests — `emailProblem("")`, `"  "`, `"abc"` → key; `" a@b.c "` → null. `newPasswordProblem("12345","12345")` → tooShort; `("123456","123457")` → mismatch; `("123456","123456")` → null. `requestPasswordReset` calls the fake with the trimmed e-mail and `{ redirectTo }`, returns `null` / the error message. `saveNewPassword` likewise with `{ password }`. `isRecoveryExchange({redirectType:"PASSWORD_RECOVERY"})` true; `null`, `{}`, `{redirectType:null}` false. `authErrorMessage` for each new message → its key; an unknown message → itself.
- [ ] Step 2: run `npx vitest run src/passwordReset.test.ts src/authErrors.test.ts` → FAIL (module missing / keys).
- [ ] Step 3: implement; add the i18n keys (`auth.resetEmailMissing`, `auth.passwordTooShort`, `auth.passwordMismatch`, `auth.emailRateLimit`, `auth.emailNotAuthorized`, `auth.resetLinkInvalid`, `auth.samePassword`).
- [ ] Step 4: same command → PASS; `npx vitest run src/i18n` → PASS.
- [ ] Step 5: commit `feat(auth): password reset logic and error messages`.

### Task 2: The two windows

**Files:** Create `src/PasswordReset.tsx`, `src/PasswordReset.test.tsx`; Modify i18n files, `src/App.css` if a style is missing.

**Interfaces — Produces:**
- `ForgotPasswordForm({ initialEmail, onSend, onBack }: { initialEmail: string; onSend(email: string): Promise<string | null>; onBack(): void })` — e-mail input, « Envoyer le lien », « Retour à la connexion ». Validates with `emailProblem` before calling `onSend`; while pending the button is disabled; on `null` shows `login.resetSent` and hides the send button; on a message shows it.
- `NewPasswordModal({ onSave, onClose }: { onSave(password: string): Promise<string | null>; onClose(): void })` — two password inputs, « Enregistrer », close button. Validates with `newPasswordProblem`; disabled while pending; on `null` calls `onClose` after success (the App shows the toast); on a message shows it.
- i18n: `login.forgotTitle`, `login.forgotSubtitle`, `login.sendResetLink`, `login.backToSignIn`, `login.resetSent`, `login.newPasswordTitle`, `login.newPasswordSubtitle`, `login.newPasswordPlaceholder`, `login.confirmPasswordPlaceholder`, `login.saveNewPassword`, `toast.passwordChanged`.

- [ ] Step 1: tests — form: invalid e-mail shows the message and never calls `onSend`; valid e-mail calls `onSend("a@b.c")` once even on a double click; `null` → `login.resetSent` text visible; error → text visible; « Retour » calls `onBack`. Modal: mismatch/too short shown without `onSave`; valid → `onSave("secret1")` once; `null` → `onClose` called; error shown and `onClose` not called; every button/input has `gamepad-nav-item`.
- [ ] Step 2: run `npx vitest run src/PasswordReset.test.tsx` → FAIL.
- [ ] Step 3: implement (reuse the `login-modal__*` classes).
- [ ] Step 4: same command → PASS.
- [ ] Step 5: commit `feat(auth): forgot-password form and new-password window`.

### Task 3: Wiring, changelog, verification

**Files:** Modify `src/App.tsx`, `src/App.test.tsx`, `src/changelog.ts`, `scratch/plan.md` (no item: nothing to check off unless one exists).

- [ ] Step 1: App test — open the login modal (as existing tests do), click « Mot de passe oublié ? » → the forgot form is shown with the e-mail typed before; « Retour » → the sign-in form again. Run → FAIL.
- [ ] Step 2: wire: state `loginView: "auth" | "forgot"` (reset to `"auth"` when the modal closes), the link (sign-in mode only, `gamepad-nav-item`), `onSend` = `requestPasswordReset(supabase.auth, email, authCallbackUrl())` + logs, `authErrorMessage` on errors. In the `oauth-callback` listener keep `data` from `exchangeCodeForSession`; if `isRecoveryExchange(data)` → log « lien de récupération reçu », close the login modal, open `NewPasswordModal` (state `showNewPassword`), no « connecté » toast. `onSave` = `saveNewPassword(supabase.auth, p)` + logs + `toast.passwordChanged`.
- [ ] Step 3: App test → PASS.
- [ ] Step 4: changelog 🔑 line in 3.3.0; `npm run test:all` → exit 0.
- [ ] Step 5: commit `feat(auth): « Mot de passe oublié ? » in the login window`.
