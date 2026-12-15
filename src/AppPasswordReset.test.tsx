// "Mot de passe oublié ?" through the whole app: the link in the login window,
// and the window that opens when a reset link comes back (oauth-callback).
// Supabase is replaced here (not by the generic stub of test/setup.ts) so the
// code exchange can say "this was a reset link".
import { describe, expect, it, vi, beforeEach } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { emit } from "@tauri-apps/api/event";
import en from "./i18n/en";
import { mockBackend, type Handler } from "./test/tauriMock";

const auth = vi.hoisted(() => ({
  redirectType: null as string | null,
  exchangeCodeForSession: undefined as unknown as (code: string) => Promise<unknown>,
}));

vi.mock("./supabase", () => {
  const result = { data: [], error: null, count: 0 };
  const handler: ProxyHandler<() => void> = {
    get(_t, prop) {
      if (prop === "then") return (resolve: (v: unknown) => void) => resolve(result);
      return stub;
    },
    apply() {
      return stub;
    },
  };
  const stub: any = new Proxy(function () {}, handler);
  auth.exchangeCodeForSession = vi.fn(async () => ({ data: { session: null, user: null, redirectType: auth.redirectType }, error: null }));
  const authApi = new Proxy(
    { exchangeCodeForSession: (code: string) => auth.exchangeCodeForSession(code) },
    { get: (t: any, prop) => (prop in t ? t[prop] : stub[prop]) },
  );
  const supabase = new Proxy({}, { get: (_t, prop) => (prop === "auth" ? authApi : stub[prop]) });
  return { supabase };
});

import App from "./App";

async function renderApp(overrides: Record<string, Handler> = {}) {
  const backend = mockBackend(overrides);
  const utils = render(<App />);
  await waitFor(() => expect(backend.count("scan_roms")).toBeGreaterThan(0));
  return { backend, ...utils };
}

const openLogin = (container: HTMLElement) => fireEvent.click(container.querySelector(".v3-login") as HTMLElement);
const newPasswordWindow = () => screen.queryByRole("dialog", { name: en.login.newPasswordTitle });

describe("Mot de passe oublié", () => {
  beforeEach(() => {
    auth.redirectType = null;
  });

  it("opens from the sign-in form with the e-mail already typed, and goes back", async () => {
    const { container } = await renderApp();
    openLogin(container);
    const email = container.querySelector('.login-modal input[type="email"]') as HTMLInputElement;
    fireEvent.change(email, { target: { value: "joueur@exemple.fr" } });
    fireEvent.click(screen.getByRole("button", { name: en.auth.forgotPassword }));
    expect(screen.getByText(en.login.forgotTitle)).toBeTruthy();
    expect((container.querySelector('.login-modal input[type="email"]') as HTMLInputElement).value).toBe("joueur@exemple.fr");
    fireEvent.click(screen.getByRole("button", { name: en.login.backToSignIn }));
    expect(screen.getByRole("button", { name: en.login.signInButton })).toBeTruthy();
  });

  it("is not offered while creating an account", async () => {
    const { container } = await renderApp();
    openLogin(container);
    fireEvent.click(screen.getByRole("button", { name: en.login.noAccount }));
    expect(screen.queryByRole("button", { name: en.auth.forgotPassword })).toBeNull();
  });

  it("asks for the new password when a reset link comes back, even with the login window closed", async () => {
    await renderApp();
    auth.redirectType = "PASSWORD_RECOVERY";
    await act(async () => {
      await emit("oauth-callback", "emuworld://auth-callback?code=abc");
    });
    await waitFor(() => expect(newPasswordWindow()).toBeTruthy());
    expect(auth.exchangeCodeForSession).toHaveBeenCalledWith("abc");
  });

  it("asks for the new password when the reset link started EmuWorld (app was closed)", async () => {
    auth.redirectType = "PASSWORD_RECOVERY";
    await renderApp({ "plugin:deep-link|get_current": () => ["emuworld://auth-callback?code=cold"] });
    await waitFor(() => expect(newPasswordWindow()).toBeTruthy());
    expect(auth.exchangeCodeForSession).toHaveBeenCalledWith("cold");
    // Read once, not again when the listener effect re-runs.
    expect(vi.mocked(auth.exchangeCodeForSession).mock.calls.filter(([code]) => code === "cold")).toHaveLength(1);
  });

  it("explains an expired reset link in the player's language", async () => {
    const { container } = await renderApp();
    openLogin(container);
    await act(async () => {
      await emit("oauth-callback", "emuworld://auth-callback#error=access_denied&error_code=otp_expired&error_description=Email+link+is+invalid+or+has+expired");
    });
    await waitFor(() => expect(screen.getByText(en.auth.resetLinkInvalid)).toBeTruthy());
  });

  it("does not ask for a password after a normal Google/Discord sign-in", async () => {
    await renderApp();
    await act(async () => {
      await emit("oauth-callback", "emuworld://auth-callback?code=abc");
    });
    await waitFor(() => expect(auth.exchangeCodeForSession).toHaveBeenCalledWith("abc"));
    expect(newPasswordWindow()).toBeNull();
  });
});
