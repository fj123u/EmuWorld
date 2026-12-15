// What the sign-in / sign-up form shows for an error from Supabase Auth.
// The browser's own wording for a request that never reached the server
// ("Failed to fetch", "NetworkError…", "Load failed") told the user nothing:
// it now says the account server can't be reached.

type Translate = (key: string, params?: Record<string, string | number>) => string;

const UNREACHABLE = /failed to fetch|networkerror|load failed|network request failed/i;

export function isServerUnreachable(message: string): boolean {
  return UNREACHABLE.test(message);
}

export function authErrorMessage(message: string, t: Translate): string {
  const rateLimit = message.match(/after (\d+) seconds/);
  if (isServerUnreachable(message)) return t("auth.serverUnreachable");
  if (message.includes("Email not confirmed")) return t("auth.emailNotConfirmed");
  if (rateLimit) return t("auth.retryIn", { seconds: rateLimit[1] });
  if (message.includes("Invalid login credentials")) return t("auth.invalidCredentials");
  if (/email rate limit exceeded/i.test(message)) return t("auth.emailRateLimit");
  if (/email address not authorized/i.test(message)) return t("auth.emailNotAuthorized");
  if (/invalid flow state|code verifier|expired/i.test(message)) return t("auth.resetLinkInvalid");
  if (/should be different/i.test(message)) return t("auth.samePassword");
  if (/password should be at least/i.test(message)) return t("auth.passwordTooShort");
  return message;
}
