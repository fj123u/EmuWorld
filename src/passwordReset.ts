// "Mot de passe oublié ?": the player asks for a reset e-mail from the login
// window; its link comes back into the app through auth-callback.html like an
// OAuth sign-in (PKCE, so it only works on the PC that asked), and the code
// exchange then says it was a recovery: the app asks for the new password.

export const MIN_PASSWORD_LENGTH = 6; // Supabase's minimum

type AuthResult = Promise<{ error: { message: string } | null }>;

/** The part of `supabase.auth` this feature uses (a fake in the tests). */
export type ResetAuth = {
  resetPasswordForEmail(email: string, options: { redirectTo: string }): AuthResult;
  updateUser(attrs: { password: string }): AuthResult;
};

export function emailProblem(email: string): "auth.resetEmailMissing" | null {
  const trimmed = email.trim();
  return trimmed && trimmed.includes("@") ? null : "auth.resetEmailMissing";
}

export function newPasswordProblem(
  password: string,
  confirm: string,
): "auth.passwordTooShort" | "auth.passwordMismatch" | null {
  if (password.length < MIN_PASSWORD_LENGTH) return "auth.passwordTooShort";
  if (password !== confirm) return "auth.passwordMismatch";
  return null;
}

/** Sends the reset e-mail; Supabase's error message, or null when sent. */
export async function requestPasswordReset(auth: ResetAuth, email: string, redirectTo: string): Promise<string | null> {
  const { error } = await auth.resetPasswordForEmail(email.trim(), { redirectTo });
  return error ? error.message : null;
}

/** Saves the new password of the signed-in (recovering) account. */
export async function saveNewPassword(auth: ResetAuth, password: string): Promise<string | null> {
  const { error } = await auth.updateUser({ password });
  return error ? error.message : null;
}

/** `exchangeCodeForSession` returns redirectType "PASSWORD_RECOVERY" for a reset link
 * (at run time: the typings of this supabase-js version do not declare it). */
export function isRecoveryExchange(data: object | null | undefined): boolean {
  return (data as { redirectType?: unknown } | null | undefined)?.redirectType === "PASSWORD_RECOVERY";
}
