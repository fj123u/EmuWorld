// Editor of the player's profile showcase (banner, bio, pinned game, featured
// badges), shown in the account modal. The caller persists it through onSave.
import { useState } from "react";
import {
  BANNER_STYLES, BIO_MAX, MAX_BADGES, EMPTY_SHOWCASE, cleanShowcase, type Showcase,
} from "./profileShowcase";
import { useTranslation } from "./i18n";

interface Props {
  initial: Showcase | null;
  games: { console: string; name: string }[];
  unlocked: { id: string; name: string; icon: string }[];
  onSave: (s: Showcase) => Promise<void>;
}

const SEP = "\u0001";

export function ShowcaseEditor({ initial, games, unlocked, onSave }: Props) {
  const { t } = useTranslation();
  const [state, setState] = useState<Showcase>(() => {
    const base = initial ?? EMPTY_SHOWCASE;
    // Badges that are no longer listed (e.g. not unlocked here) can't be shown or unselected: drop them.
    return { ...base, badges: base.badges.filter((id) => unlocked.some((a) => a.id === id)) };
  });
  const [saving, setSaving] = useState(false);

  const options = [...games];
  if (state.pinned && !options.some((g) => g.console === state.pinned!.console && g.name === state.pinned!.name)) {
    options.unshift(state.pinned);
  }
  const bioLength = Array.from(state.bio).length;

  const toggleBadge = (id: string) =>
    setState((s) => ({
      ...s,
      badges: s.badges.includes(id) ? s.badges.filter((b) => b !== id) : [...s.badges, id],
    }));

  const save = async () => {
    setSaving(true);
    try {
      await onSave(cleanShowcase(state, unlocked.map((a) => a.id)));
    } catch {
      // the caller already reported the error; the editor keeps its state
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="showcase-editor">
      <span className="showcase-editor__label">{t("profile.banner")}</span>
      <div className="showcase-editor__banners">
        <button
          type="button"
          className={`showcase-editor__swatch showcase-editor__swatch--none gamepad-nav-item${state.banner === null ? " is-active" : ""}`}
          data-banner=""
          aria-pressed={state.banner === null}
          onClick={() => setState((s) => ({ ...s, banner: null }))}
        >
          {t("profile.bannerNone")}
        </button>
        {BANNER_STYLES.map((b) => (
          <button
            key={b.id}
            type="button"
            className={`showcase-editor__swatch gamepad-nav-item${state.banner === b.id ? " is-active" : ""}`}
            style={{ background: b.gradient }}
            data-banner={b.id}
            aria-label={b.id}
            aria-pressed={state.banner === b.id}
            onClick={() => setState((s) => ({ ...s, banner: b.id }))}
          />
        ))}
      </div>

      <span className="showcase-editor__label">{t("profile.bio")}</span>
      <textarea
        className="showcase-editor__bio gamepad-nav-item"
        value={state.bio}
        rows={3}
        placeholder={t("profile.bioPlaceholder")}
        onChange={(e) => setState((s) => ({ ...s, bio: Array.from(e.target.value).slice(0, BIO_MAX).join("") }))}
      />
      <span className="showcase-editor__counter">{bioLength}/{BIO_MAX}</span>

      <span className="showcase-editor__label">{t("profile.pinnedGame")}</span>
      <select
        className="showcase-editor__pinned gamepad-nav-item"
        value={state.pinned ? `${state.pinned.console}${SEP}${state.pinned.name}` : ""}
        onChange={(e) => {
          const v = e.target.value;
          if (!v) return setState((s) => ({ ...s, pinned: null }));
          const [c, n] = v.split(SEP);
          setState((s) => ({ ...s, pinned: { console: c, name: n } }));
        }}
      >
        <option value="">{t("profile.pinnedNone")}</option>
        {options.map((g) => (
          <option key={`${g.console}${SEP}${g.name}`} value={`${g.console}${SEP}${g.name}`}>
            {g.name} ({g.console})
          </option>
        ))}
      </select>

      <span className="showcase-editor__label">
        {t("profile.featuredBadges")} <span className="showcase-editor__hint">{t("profile.badgesHint", { max: MAX_BADGES })}</span>
      </span>
      <div className="showcase-editor__badges">
        {unlocked.length === 0 && <span className="showcase-editor__hint">{t("profile.noBadges")}</span>}
        {unlocked.map((a) => {
          const on = state.badges.includes(a.id);
          return (
            <button
              key={a.id}
              type="button"
              className={`showcase-editor__badge gamepad-nav-item${on ? " is-active" : ""}`}
              aria-pressed={on}
              disabled={!on && state.badges.length >= MAX_BADGES}
              onClick={() => toggleBadge(a.id)}
            >
              {a.icon} {a.name}
            </button>
          );
        })}
      </div>

      <button type="button" className="btn btn--primary btn--sm gamepad-nav-item showcase-editor__save" disabled={saving} onClick={save}>
        {t("profile.save")}
      </button>
    </div>
  );
}
