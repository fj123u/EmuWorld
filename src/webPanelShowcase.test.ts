import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { BANNER_STYLES } from "./profileShowcase";

const page = readFileSync(join(__dirname, "..", "web-panel", "index.html"), "utf8");

describe("web panel showcase", () => {
  it("has the same banners as the app", () => {
    for (const b of BANNER_STYLES) {
      expect(page).toContain(`${b.id}: '${b.gradient}'`);
    }
  });

  it("reads the profile_showcase table", () => {
    expect(page).toContain("from('profile_showcase')");
  });

  it("escapes the bio and the pinned game", () => {
    expect(page).toContain("esc(showcase.bio");
    expect(page).toContain("esc(cleanGameName(showcase.pinned_game))");
  });
});
