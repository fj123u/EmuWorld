import { describe, it, expect, vi, beforeEach } from "vitest";

// A controllable supabase for this file only (the global stub always answers "empty").
const h = vi.hoisted(() => ({
  maybeSingle: vi.fn(),
  upsert: vi.fn(),
}));
vi.mock("./supabase", () => ({
  supabase: {
    from: () => ({
      select: () => ({ eq: () => ({ maybeSingle: h.maybeSingle }) }),
      upsert: h.upsert,
    }),
  },
}));

import {
  loadShowcase, loadShowcaseResult, saveShowcase, showcaseSaveErrorKey, EMPTY_SHOWCASE,
} from "./profileShowcase";

beforeEach(() => { h.maybeSingle.mockReset(); h.upsert.mockReset(); });

describe("loadShowcaseResult", () => {
  it("reports an error instead of an empty showcase", async () => {
    h.maybeSingle.mockResolvedValue({ data: null, error: { message: "x" } });
    expect(await loadShowcaseResult("u1")).toEqual({ ok: false, error: "x" });
    expect(await loadShowcase("u1")).toBeNull();
  });

  it("reports a thrown exception as an error", async () => {
    h.maybeSingle.mockRejectedValue(new Error("network down"));
    expect(await loadShowcaseResult("u1")).toEqual({ ok: false, error: "network down" });
  });

  it("no row is a success with a null showcase", async () => {
    h.maybeSingle.mockResolvedValue({ data: null, error: null });
    expect(await loadShowcaseResult("u1")).toEqual({ ok: true, showcase: null });
  });

  it("maps an existing row", async () => {
    h.maybeSingle.mockResolvedValue({ data: { banner: "sky", bio: "hi", featured_badges: ["a"] }, error: null });
    expect(await loadShowcaseResult("u1")).toEqual({
      ok: true, showcase: { banner: "sky", bio: "hi", pinned: null, badges: ["a"] },
    });
  });
});

describe("saveShowcase errors", () => {
  it("rejects with the Supabase error message", async () => {
    h.upsert.mockResolvedValue({ error: { message: "boom" } });
    await expect(saveShowcase("u1", EMPTY_SHOWCASE)).rejects.toThrow("boom");
  });
});

describe("showcaseSaveErrorKey", () => {
  it("maps an RLS refusal to the friendly toast", () => {
    expect(showcaseSaveErrorKey('new row violates row-level security policy for table "profile_showcase"'))
      .toBe("toast.showcaseBadgeNotSynced");
    expect(showcaseSaveErrorKey("code 42501")).toBe("toast.showcaseBadgeNotSynced");
  });
  it("keeps the generic toast otherwise", () => {
    expect(showcaseSaveErrorKey("timeout")).toBe("toast.showcaseError");
  });
});
