import { describe, it, expect } from "vitest";
import {
  BANNER_STYLES, EMPTY_SHOWCASE, cleanShowcase, fromRow, toRow, loadShowcase, saveShowcase,
  type BannerId,
} from "./profileShowcase";

describe("profileShowcase", () => {
  it("has the 8 preset banners in order", () => {
    expect(BANNER_STYLES.map((b) => b.id)).toEqual(
      ["sky", "sunset", "mint", "grape", "ember", "forest", "ocean", "night"],
    );
    expect(BANNER_STYLES[0].gradient).toBe("linear-gradient(120deg, #7FC4F2, #8E9BF5 50%, #C58CF0)");
    for (const b of BANNER_STYLES) expect(b.gradient).toMatch(/^linear-gradient\(/);
  });

  it("cleanShowcase trims, cuts, drops unknown banner and locked/duplicate badges", () => {
    const out = cleanShowcase(
      { banner: "nope" as BannerId, bio: "  " + "x".repeat(200), pinned: null, badges: ["a", "b", "a", "c", "d", "locked"] },
      ["a", "b", "c", "d"],
    );
    expect(out).toEqual({ banner: null, bio: "x".repeat(160), pinned: null, badges: ["a", "b", "c"] });
  });

  it("fromRow maps a row and rejects non-objects", () => {
    expect(fromRow(null)).toBeNull();
    expect(fromRow([] as unknown as Record<string, unknown>)).toBeNull();
    expect(fromRow({
      banner: "mint", bio: null, pinned_console: "Nintendo DS", pinned_game: "Phoenix Wright",
      featured_badges: ["library_10"],
    })).toEqual({
      banner: "mint", bio: "", pinned: { console: "Nintendo DS", name: "Phoenix Wright" }, badges: ["library_10"],
    });
  });

  it("fromRow ignores unknown banner, bad badges and half pinned", () => {
    expect(fromRow({ banner: "zzz", bio: "hi", pinned_console: "DS", pinned_game: "", featured_badges: "x" }))
      .toEqual({ banner: null, bio: "hi", pinned: null, badges: [] });
  });

  it("toRow nulls empty fields", () => {
    const r = toRow("u1", { ...EMPTY_SHOWCASE, bio: "" });
    expect(r).toMatchObject({
      user_id: "u1", banner: null, bio: null, pinned_console: null, pinned_game: null, featured_badges: [],
    });
    expect(typeof r.updated_at).toBe("string");
  });

  it("load returns null with the stub (no usable row); save resolves", async () => {
    expect(await loadShowcase("u1")).toBeNull();
    await expect(saveShowcase("u1", EMPTY_SHOWCASE)).resolves.toBeUndefined();
  });
});

describe("cleanShowcase code points and pinned", () => {
  it("cuts the bio by code points, never leaving a lone surrogate", () => {
    const out = cleanShowcase({ ...EMPTY_SHOWCASE, bio: "😀".repeat(170) }, []);
    expect(Array.from(out.bio)).toHaveLength(160);
    expect(/[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/.test(out.bio)).toBe(false);
  });

  it("nulls a pinned game with an empty console or name", () => {
    expect(cleanShowcase({ ...EMPTY_SHOWCASE, pinned: { console: " ", name: "X" } }, []).pinned).toBeNull();
    expect(cleanShowcase({ ...EMPTY_SHOWCASE, pinned: { console: "SNES", name: "" } }, []).pinned).toBeNull();
    expect(cleanShowcase({ ...EMPTY_SHOWCASE, pinned: { console: "SNES", name: "Z" } }, []).pinned).toEqual({ console: "SNES", name: "Z" });
  });
});
