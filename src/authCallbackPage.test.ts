import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { readFileSync } from "node:fs";
import { join } from "node:path";

// web-panel/auth-callback.html: the page an e-mail link (sign-up, password reset)
// lands on. It hands the code to EmuWorld through emuworld:// and must not claim
// success when the app never opened (link opened on a phone, app not installed).
const html = readFileSync(join(__dirname, "..", "web-panel", "auth-callback.html"), "utf8");
const body = html.match(/<body[^>]*>([\s\S]*)<\/body>/)![1];
const script = body.match(/<script>([\s\S]*)<\/script>/)![1];

function openPage(search: string) {
  document.body.innerHTML = body.replace(/<script>[\s\S]*<\/script>/, "");
  history.replaceState(null, "", "/auth-callback.html" + search);
  new Function(script)();
}

const status = () => document.getElementById("status")!.textContent ?? "";
const retryShown = () => document.getElementById("retry")!.style.display !== "none";

describe("auth-callback page", () => {
  let close: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    vi.useFakeTimers();
    close = vi.spyOn(window, "close").mockImplementation(() => {});
    // jsdom cannot follow emuworld:// and reports it on the console
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("does not say it worked when EmuWorld never took over", () => {
    openPage("?code=3f2a-91bc");
    vi.advanceTimersByTime(7000);
    expect(status()).not.toMatch(/Connecté/);
    expect(status()).toMatch(/PC/);
    expect(retryShown()).toBe(true);
    expect(close).not.toHaveBeenCalled();
  });

  it("says it can be closed once the browser hands the link to EmuWorld", () => {
    openPage("?code=3f2a-91bc");
    window.dispatchEvent(new Event("blur"));
    vi.advanceTimersByTime(7000);
    expect(status()).toMatch(/fermer cet onglet/);
    expect(close).toHaveBeenCalled();
  });

  it("does not point to a token-paste setting the app does not have", () => {
    expect(html).not.toMatch(/Coller un token/);
  });
});
