// Checks run on every page of the bar, against the fake backend: every
// control can be reached with the pad, and no French text shows in English.
import { Component, type ReactNode } from "react";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { act, fireEvent, render } from "@testing-library/react";
import { emit } from "@tauri-apps/api/event";
import App, { CONTENT_ITEM_SEL, nudgeRange } from "./App";
import { mockBackend } from "./test/tauriMock";

class Boundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  render() {
    return this.state.failed ? <div data-testid="crashed" /> : this.props.children;
  }
}

/** What the pad reaches in a page. */
const PAD_REACHABLE = CONTENT_ITEM_SEL;

beforeEach(() => {
  localStorage.setItem("emuworld_onboarding_done", "true");
  vi.spyOn(console, "error").mockImplementation(() => {});
});

/** Opens every page of the bar and calls `visit` with its <main>. */
async function visitEveryPage(locale: "fr" | "en", visit: (page: string, main: HTMLElement) => void) {
  localStorage.setItem("emuworld-locale", locale);
  const backend = mockBackend({});
  const { container } = render(
    <Boundary>
      <App />
    </Boundary>,
  );
  await act(async () => {
    await new Promise((r) => setTimeout(r, 50));
  });
  expect(backend.count("scan_roms")).toBeGreaterThan(0);
  // A pad connected: the pad page then shows its settings.
  await act(async () => {
    await emit("gamepad-state", { connected: true, name: "Pad", buttons: Array(16).fill(false), axes: [0, 0, 0, 0] });
  });
  const tick = () => act(async () => {
    await new Promise((r) => setTimeout(r, 50));
  });
  const open = async (button: HTMLElement) => {
    const target = button.dataset.navPage;
    await act(async () => {
      fireEvent.click(button);
    });
    // Wait for the page asked for, then for its content to stop changing (data
    // loads, the previous page's exit animation): a fixed short wait checked the
    // previous page on a fast PC and the right one on the slower CI.
    const main = () => container.querySelector<HTMLElement>("main.main-content")!;
    let previous = "";
    for (let i = 0; i < 40; i++) {
      await tick();
      const html = main().innerHTML;
      if ((!target || main().dataset.page === target) && html === previous) break;
      previous = html;
    }
    if (target) expect(main().dataset.page).toBe(target);
    visit(main().dataset.page!, main());
  };
  for (const section of [...container.querySelectorAll<HTMLElement>(".v3-dock__item")]) {
    await open(section);
    for (const tab of [...container.querySelectorAll<HTMLElement>(".v3-tabs__item[data-nav-page]")]) {
      await open(tab);
      // Store: open a console so that its breadcrumb shows.
      const card = container.querySelector<HTMLElement>("main.main-content .rgs-console-card");
      if (card) await open(card);
    }
  }

}

describe("every page", () => {
  // The pad could not reach the pad page's own deadzone slider, the store's
  // breadcrumbs or the accent colour slider.
  it("every button, input and select of a page can be reached with the pad", async () => {
    const unreachable: string[] = [];
    await visitEveryPage("fr", (page, main) => {
      for (const el of main.querySelectorAll<HTMLElement>("button:not(:disabled), input:not([type=hidden]):not([type=file]), select, textarea")) {
        // An item inside a card is reached through the card (A / menu).
        if (el.matches(PAD_REACHABLE) || el.parentElement?.closest(PAD_REACHABLE)) continue;
        unreachable.push(`${page}: <${el.tagName.toLowerCase()} class="${el.className}"> ${el.textContent?.trim().slice(0, 30) ?? ""}`);
      }
    });
    expect([...new Set(unreachable)]).toEqual([]);
  }, 60000);

  // "Activité (12 semaines)" showed in English.
  it("shows no French text when the app is in English", async () => {
    const french = /\b(le|la|les|des|du|une|aucun|aucune|jeux|jeu|télécharger|paramètres|connexion|manette)\b|[éèêàùç]/i;
    const found: string[] = [];
    await visitEveryPage("en", (page, main) => {
      const walker = document.createTreeWalker(main, NodeFilter.SHOW_TEXT);
      for (let n = walker.nextNode(); n; n = walker.nextNode()) {
        const text = n.textContent?.trim() ?? "";
        // Game and console names of the fake backend are not the app's texts,
        // and a language is named in its own language ("Français").
        if (/Français$/.test(text)) continue;
        if (text && french.test(text) && !n.parentElement?.closest(".game-card, .vimm-game-row, .changelog-card")) found.push(`${page}: ${text.slice(0, 60)}`);
      }
    });
    expect([...new Set(found)]).toEqual([]);
  }, 60000);

  // Sliders the pad is on: left / right change them by about 1/36 of their range.
  it("left / right on a slider change its value the way React sees it", () => {
    const seen: string[] = [];
    const { container } = render(
      <input type="range" min="0.05" max="0.5" step="0.01" defaultValue="0.15" onChange={(e) => seen.push(e.target.value)} />,
    );
    const slider = container.querySelector("input")!;
    nudgeRange(slider, 1);
    nudgeRange(slider, -1);
    nudgeRange(slider, -1);
    expect(seen).toEqual(["0.16", "0.15", "0.14"]);
    for (let i = 0; i < 50; i++) nudgeRange(slider, -1);
    expect(slider.value).toBe("0.05");
    const hue = render(<input type="range" min="0" max="360" defaultValue="240" onChange={() => {}} />).container.querySelector("input")!;
    nudgeRange(hue, 1);
    expect(hue.value).toBe("250");
  });
});
