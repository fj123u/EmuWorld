// Display of a player's profile showcase (banner, bio, pinned game, featured
// badges) in the friend-profile window. Display only: no interactive element.
import { BANNER_STYLES, type Showcase } from "./profileShowcase";
import { useTranslation } from "./i18n";

interface Props {
  // "banner": the strip at the top of the window; "body": bio, pinned game and badges under the name.
  part: "banner" | "body";
  showcase: Showcase | null;
  achievements: { id: string; name: string; icon: string }[];
}

export function ShowcaseView({ part, showcase, achievements }: Props) {
  const { t } = useTranslation();
  if (!showcase) return null;

  const gradient = BANNER_STYLES.find((b) => b.id === showcase.banner)?.gradient;
  // Badge ids this app version doesn't know are skipped, the others still show.
  const badges = showcase.badges
    .map((id) => achievements.find((a) => a.id === id))
    .filter((a): a is { id: string; name: string; icon: string } => !!a);
  const bio = showcase.bio.trim();

  if (part === "banner") {
    return gradient ? <div className="showcase__banner" style={{ background: gradient }} /> : null;
  }

  if (!bio && !showcase.pinned && badges.length === 0) return null;

  return (
    <div className="showcase">
      {bio && <p className="showcase__bio">{bio}</p>}
      {showcase.pinned && (
        <div className="showcase__section">
          <span className="showcase__label">{t("profile.pinnedGame")}</span>
          <div className="showcase__pinned">
            <span className="showcase__pinned-name">{showcase.pinned.name}</span>
            <span className="showcase__pinned-console">{showcase.pinned.console}</span>
          </div>
        </div>
      )}
      {badges.length > 0 && (
        <div className="showcase__section">
          <span className="showcase__label">{t("profile.featuredBadges")}</span>
          <div className="showcase__badges">
            {badges.map((b) => (
              <span key={b.id} className="showcase__badge">
                <span className="showcase__badge-icon">{b.icon}</span>
                <span className="showcase__badge-name">{b.name}</span>
              </span>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
