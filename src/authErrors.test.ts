import { describe, expect, it } from "vitest";
import { authErrorMessage, isServerUnreachable } from "./authErrors";

const t = (key: string, params?: Record<string, string | number>) =>
  params ? `${key} ${JSON.stringify(params)}` : key;

describe("auth form errors", () => {
  it("says the account server is unreachable instead of the browser's 'Failed to fetch'", () => {
    expect(authErrorMessage("Failed to fetch", t)).toBe("auth.serverUnreachable");
    expect(authErrorMessage("NetworkError when attempting to fetch resource.", t)).toBe("auth.serverUnreachable");
    expect(authErrorMessage("Load failed", t)).toBe("auth.serverUnreachable");
    expect(isServerUnreachable("Invalid login credentials")).toBe(false);
  });

  it("keeps the known Supabase messages translated", () => {
    expect(authErrorMessage("Email not confirmed", t)).toBe("auth.emailNotConfirmed");
    expect(authErrorMessage("Invalid login credentials", t)).toBe("auth.invalidCredentials");
    expect(authErrorMessage("For security purposes, you can only request this after 42 seconds.", t))
      .toBe('auth.retryIn {"seconds":"42"}');
    expect(authErrorMessage("Something else", t)).toBe("Something else");
  });
});
