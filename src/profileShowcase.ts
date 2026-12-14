import { supabase } from "./supabase";

export type BannerId = "sky" | "sunset" | "mint" | "grape" | "ember" | "forest" | "ocean" | "night";

// Literal gradients (no CSS variables): the same strings are copied into the web panel.
export const BANNER_STYLES: readonly { id: BannerId; gradient: string }[] = [
  { id: "sky", gradient: "linear-gradient(120deg, #7FC4F2, #8E9BF5 50%, #C58CF0)" },
  { id: "sunset", gradient: "linear-gradient(120deg, #F7B38C, #F59BB0 50%, #E58CD0)" },
  { id: "mint", gradient: "linear-gradient(120deg, #8FE3C4, #7FD0DC 50%, #8FB8F2)" },
  { id: "grape", gradient: "linear-gradient(120deg, #B49CF5, #C58CF0 50%, #E58CC8)" },
  { id: "ember", gradient: "linear-gradient(120deg, #F58C7F, #F5A66B 50%, #F7C87F)" },
  { id: "forest", gradient: "linear-gradient(120deg, #6FBF8F, #8FD08A 50%, #BFE08A)" },
  { id: "ocean", gradient: "linear-gradient(120deg, #6FA8F2, #6FC4DC 50%, #7FE0D0)" },
  { id: "night", gradient: "linear-gradient(120deg, #2A2F5C, #3C3F7A 50%, #5A4A9A)" },
];

export const BIO_MAX = 160;
export const MAX_BADGES = 3;

export interface Showcase {
  banner: BannerId | null;
  bio: string;
  pinned: { console: string; name: string } | null;
  badges: string[];
}

export const EMPTY_SHOWCASE: Showcase = { banner: null, bio: "", pinned: null, badges: [] };

const isBanner = (v: unknown): v is BannerId => BANNER_STYLES.some((b) => b.id === v);
const isText = (v: unknown): v is string => typeof v === "string" && v.length > 0;

function cleanPinned(p: Showcase["pinned"]): Showcase["pinned"] {
  if (!p) return null;
  const c = p.console.trim();
  const n = p.name.trim();
  return c && n ? { console: c, name: n } : null;
}

export function cleanShowcase(s: Showcase, unlockedIds: string[]): Showcase {
  const seen = new Set<string>();
  const badges: string[] = [];
  for (const id of s.badges) {
    if (unlockedIds.includes(id) && !seen.has(id)) {
      seen.add(id);
      badges.push(id);
    }
    if (badges.length >= MAX_BADGES) break;
  }
  return {
    banner: isBanner(s.banner) ? s.banner : null,
    bio: Array.from(s.bio.trim()).slice(0, BIO_MAX).join(""),
    pinned: cleanPinned(s.pinned),
    badges,
  };
}

export function fromRow(row: Record<string, unknown> | null): Showcase | null {
  if (!row || typeof row !== "object" || Array.isArray(row)) return null;
  const c = row.pinned_console;
  const g = row.pinned_game;
  return {
    banner: isBanner(row.banner) ? row.banner : null,
    bio: typeof row.bio === "string" ? row.bio : "",
    pinned: isText(c) && isText(g) ? { console: c, name: g } : null,
    badges: Array.isArray(row.featured_badges)
      ? row.featured_badges.filter((b): b is string => typeof b === "string")
      : [],
  };
}

export function toRow(userId: string, s: Showcase): Record<string, unknown> {
  return {
    user_id: userId,
    banner: s.banner,
    bio: s.bio ? s.bio : null,
    pinned_console: s.pinned ? s.pinned.console : null,
    pinned_game: s.pinned ? s.pinned.name : null,
    featured_badges: s.badges,
    updated_at: new Date().toISOString(),
  };
}

export type ShowcaseLoad = { ok: true; showcase: Showcase | null } | { ok: false; error: string };

/** Like loadShowcase, but tells "no row yet" (ok, null) from "could not load" (not ok). */
export async function loadShowcaseResult(userId: string): Promise<ShowcaseLoad> {
  try {
    const { data, error } = await supabase
      .from("profile_showcase")
      .select("*")
      .eq("user_id", userId)
      .maybeSingle();
    if (error) return { ok: false, error: error.message ?? String(error) };
    return { ok: true, showcase: fromRow(data as Record<string, unknown> | null) };
  } catch (err) {
    return { ok: false, error: err instanceof Error ? err.message : String(err) };
  }
}

export async function loadShowcase(userId: string): Promise<Showcase | null> {
  const r = await loadShowcaseResult(userId);
  return r.ok ? r.showcase : null;
}

/** Toast key for a refused save: an RLS refusal means a chosen badge is not synced yet. */
export function showcaseSaveErrorKey(message: string): "toast.showcaseBadgeNotSynced" | "toast.showcaseError" {
  return /row-level security|42501/i.test(message) ? "toast.showcaseBadgeNotSynced" : "toast.showcaseError";
}

export async function saveShowcase(userId: string, s: Showcase): Promise<void> {
  const { error } = await supabase.from("profile_showcase").upsert(toRow(userId, s), { onConflict: "user_id" });
  if (error) throw new Error(error.message);
}
