import { describe, expect, it, vi } from "vitest";
import {
  MIN_PASSWORD_LENGTH,
  emailProblem,
  isRecoveryExchange,
  newPasswordProblem,
  requestPasswordReset,
  saveNewPassword,
  type ResetAuth,
} from "./passwordReset";

function fakeAuth(error: string | null = null) {
  const result = { error: error ? { message: error } : null };
  return {
    resetPasswordForEmail: vi.fn(async () => result),
    updateUser: vi.fn(async () => result),
  } satisfies ResetAuth;
}

describe("password reset", () => {
  it("asks for an e-mail that looks like one before sending anything", () => {
    expect(emailProblem("")).toBe("auth.resetEmailMissing");
    expect(emailProblem("   ")).toBe("auth.resetEmailMissing");
    expect(emailProblem("abc")).toBe("auth.resetEmailMissing");
    expect(emailProblem(" a@b.c ")).toBeNull();
  });

  it("wants a new password of at least 6 characters, typed twice the same", () => {
    expect(MIN_PASSWORD_LENGTH).toBe(6);
    expect(newPasswordProblem("12345", "12345")).toBe("auth.passwordTooShort");
    expect(newPasswordProblem("123456", "123457")).toBe("auth.passwordMismatch");
    expect(newPasswordProblem("123456", "123456")).toBeNull();
  });

  it("sends the reset e-mail to the trimmed address, coming back through the auth callback", async () => {
    const auth = fakeAuth();
    expect(await requestPasswordReset(auth, "  a@b.c ", "https://x/auth-callback.html")).toBeNull();
    expect(auth.resetPasswordForEmail).toHaveBeenCalledWith("a@b.c", { redirectTo: "https://x/auth-callback.html" });
  });

  it("gives back Supabase's error when the e-mail can't be sent", async () => {
    const auth = fakeAuth("email rate limit exceeded");
    expect(await requestPasswordReset(auth, "a@b.c", "r")).toBe("email rate limit exceeded");
  });

  it("saves the new password on the signed-in account", async () => {
    const ok = fakeAuth();
    expect(await saveNewPassword(ok, "secret1")).toBeNull();
    expect(ok.updateUser).toHaveBeenCalledWith({ password: "secret1" });
    expect(await saveNewPassword(fakeAuth("New password should be different from the old password."), "secret1"))
      .toBe("New password should be different from the old password.");
  });

  it("knows a code exchange came from a reset link, and only then", () => {
    expect(isRecoveryExchange({ redirectType: "PASSWORD_RECOVERY" })).toBe(true);
    expect(isRecoveryExchange({ redirectType: null })).toBe(false);
    expect(isRecoveryExchange({})).toBe(false);
    expect(isRecoveryExchange(null)).toBe(false);
    expect(isRecoveryExchange(undefined)).toBe(false);
  });
});
