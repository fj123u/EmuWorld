import { memo, useState, useEffect, useCallback, useMemo, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { convertFileSrc } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrent as getStartDeepLinks } from "@tauri-apps/plugin-deep-link";
import { motion, AnimatePresence } from "framer-motion";
import { supabase, Profile } from "./supabase";
import type { User, Provider } from "@supabase/supabase-js";
import { openUrl } from "@tauri-apps/plugin-opener";
import { check as checkForUpdate } from "@tauri-apps/plugin-updater";
import { authErrorMessage } from "./authErrors";
import { isRecoveryExchange, requestPasswordReset, saveNewPassword } from "./passwordReset";
import { ForgotPasswordForm, NewPasswordModal } from "./PasswordResetWindows";
import { relaunch } from "@tauri-apps/plugin-process";
import { useTranslation, type Locale } from "./i18n";
import { DEFAULT_COLLECTIONS } from "./defaultCollections";
import { AchievementCelebration, achievementAnimationEnabled, ACHIEVEMENT_ANIMATION_KEY, type CelebratedAchievement } from "./AchievementCelebration";
import { applyConsoleAccent, consoleColorsEnabled, consoleHue, CONSOLE_COLORS_KEY } from "./consoleTheme";
import { BASE_THEMES, DARK_VARIANTS, DEFAULT_THEME, themeNameKey, themeSwatch } from "./themes";
import { ActivityFeed } from "./ActivityFeed";
import { Dock, SectionTabs, adjacentSectionPage, adjacentTabInSection, type Page } from "./navigation";
import { HomePage } from "./HomePage";
import appIcon from "./assets/app-icon.svg";
import ps5Logo from "./assets/consoles/ps5.svg";
import switch2Logo from "./assets/consoles/switch2.svg";
import { consoleTiles, formatPlaytime as formatHomePlaytime, friendsOnline, monthSummary, recentGames } from "./home";
import { describe as describeChallenge, drawChallenges, newCompletions, periodOf, progress, progressText as challengeProgressText, rewards as challengeRewardsOf, type History as ChallengeHistory, type Session } from "./challenges";
import { drawnChallenges, readChallengeHistory, saveChallengeHistory } from "./challengeStore";
import { ChallengesPage, type RankingState } from "./ChallengesPage";
import { commonProgressRows, insertVersus, loadFriendsProgress, pushProgress, ranking as challengeRanking, syncVersus, type Client as SyncClient, type FriendProgress, type VersusKind } from "./challengeSync";
import { VersusCard, type VersusView } from "./VersusCard";
import { SaveStatesModal } from "./SaveStatesModal";
import { ModsModal } from "./ModsModal";
import { CoverPicker, useCoverChanges } from "./CoverPicker";
import { clearCoverCache, loadCover, useLazyCover } from "./coverCache";
import { pushBoxartLog, useBoxartLogs, type BoxartLog } from "./boxartLogs";
import { hideCursorForPad, padIsUsed, showCursorOnMouseUse } from "./padCursor";
import { boxOf, moveFocus, spatialNext, type Direction } from "./gamepadSpatial";
import { oauthRedirectUrl, parseAuthCallback } from "./authCallback";
import { findLobbyRom, isLobbyOpen, isValidHostCode, needsHostCode, parseNetplayCode, pickLobbyEmulator, shouldAutoJoin, startHostNetplay, type NetplayLaunch, type RelaySession } from "./netplay";
import { LobbyPanel } from "./LobbyPanel";
import { LobbyPage } from "./LobbyPage";
import { ShowcaseView } from "./ShowcaseView";
import PerfStrip from "./PerfStrip";
import { loadShowcase, loadShowcaseResult, saveShowcase, showcaseSaveErrorKey, type Showcase } from "./profileShowcase";
import { ShowcaseEditor } from "./ShowcaseEditor";
import { acceptLobbyInvite, LobbyInviteGone, supabaseLobbyChat } from "./lobbyApi";
import { LobbyChat } from "./LobbyChat";
import { accountUrl, authCallbackUrl, profileUrl, profileUrlLabel } from "./webPanel";
import { fetchCloudNotes, syncCloudNotes } from "./playtimeNotes";
import { serialRun } from "./serialRun";
import { SpeedrunModal, SpeedrunWindow } from "./SpeedrunTimer";
import { getVersion } from "@tauri-apps/api/app";
import { versionInRange } from "./appVersion";
import { IidbSettings } from "./IidbSettings";
import { SgdbSettings } from "./SgdbSettings";
import { CHANGELOG, type ChangelogEntry } from "./changelog";
import { SMART_PLAYLISTS, isSmartPlaylist, matchesSmartPlaylist, type SmartPlaylist } from "./smartPlaylists";
import {
  Search,
  Settings,
  Download,
  Play,
  Trash2,
  Gamepad2,
  Library,
  Grid3X3,
  FolderOpen,
  RefreshCw,
  Minus,
  Square,
  Maximize2,
  Minimize2,
  X,
  ExternalLink,
  HardDrive,
  ChevronDown,
  ChevronRight,
  ChevronRight as ChevronIcon,
  CheckCircle,
  AlertCircle,
  FileText,
  User as UserIcon,
  LogOut,
  LogIn,
  Mail,
  Eye,
  EyeOff,
  Camera,
  ShieldCheck,
  CircleAlert,
  ClipboardCopy,
  Link2,
  ShoppingBag,
  Check,
  Copy,
  Lock,
  Globe,
  Package,
  Activity,
  Trophy,
  Cloud,
  Upload,
  LayoutGrid,
  List,
  StickyNote,
  Palette,
  Users,
  UserPlus,
  UserCheck,
  UserX,
  MessageCircle,
  Send,
  Compass,
  Star,
  Clock as ClockIcon,
  BarChart2,
  Sparkles,
  Flame,
  Gift,
  Calendar,
  BookOpen,
  ThumbsUp,
  Swords,
  Save,
  Timer,
  ImagePlus,
  Boxes,
} from "lucide-react";

/* ============================
   Clock — titlebar date/time widget. Updates every 30 s so the minute
   stays in sync without spinning a per-second interval.
   ============================ */
function Clock() {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const id = setInterval(() => setNow(new Date()), 30_000);
    return () => clearInterval(id);
  }, []);
  const loc = (localStorage.getItem("emuworld-locale") || "fr") === "en" ? "en-GB" : "fr-FR";
  const time = now.toLocaleTimeString(loc, { hour: "2-digit", minute: "2-digit" });
  const date = now.toLocaleDateString(loc, { day: "2-digit", month: "short" }).replace(".", "");
  return (
    <div className="titlebar__clock" data-tauri-drag-region>
      <span className="titlebar__clock-time">{time}</span>
      <span className="titlebar__clock-sep">·</span>
      <span className="titlebar__clock-date">{date}</span>
    </div>
  );
}

/* ============================
   Types
   ============================ */
interface EmulatorInfo {
  id: string;
  name: string;
  console: string;
  description: string;
  download_url: string;
  executable_name: string;
  supported_extensions: string[];
  icon: string;
  website: string;
  archive_type: string;
  category: string;
}

interface RomFile {
  name: string;
  path: string;
  console: string;
  extension: string;
  size: number;
  cover?: string;
}

interface RomHealthIssue {
  name: string;
  path: string;
  console: string;
  issue: string;
  size: number;
  can_delete: boolean;
  related_name?: string;
  sha256?: string;
}

interface AppConfig {
  roms_directory: string;
  emulators_directory: string;
  covers_directory: string;
  bandwidth_limit_kbps: number;
  /** null/undefined = EmuWorld leaves RetroArch's own rewind setting alone. */
  retroarch_rewind?: boolean | null;
  fps_counter?: boolean | null;
}

interface DownloadStats {
  progress: number;
  downloaded_bytes: number;
  total_bytes: number;
  speed_bps: number;
  eta: number;
  status?: string;
  message?: string;
}

interface Toast {
  id: number;
  message: string;
  type: "success" | "error" | "info";
}


interface GameEntry {
  console: string;
  name: string;
  seconds: number;
  launches: number;
  last_played: string | null;
  first_played: string | null;
  favorite: boolean;
  last_emulator_id: string | null;
  rating?: number;
  notes?: string;
  /** Local month `YYYY-MM` → stats for that month. Empty for history recorded before per-month tracking. */
  monthly?: Record<string, MonthlyStats>;
  /** Local dates `YYYY-MM-DD` with play time (sorted, capped by the backend). */
  active_days?: string[];
  /** Longest single session ever, in seconds. */
  longest_session?: number;
}

interface MonthlyStats {
  seconds: number;
  launches: number;
  longest_session: number;
}

// Columns added by supabase/archive/supabase_playtime_monthly_migration.sql. Until the
// migration has run, PostgREST rejects them (PGRST204): we then retry without
// them so the rest of the playtime still syncs.
const PLAYTIME_MONTHLY_COLUMNS = ["monthly", "active_days", "longest_session"] as const;

/**
 * Cloud row of a game. `notes` is always null here: playtime_games is public
 * for public profiles, notes go to the private playtime_notes table instead
 * (src/playtimeNotes.ts).
 */
/**
 * Limits of the playtime_games checks (seconds_sane, playtime_launches_max,
 * longest_session_sane). All games go in one upsert: a single row over a
 * limit would make the database refuse the sync of every game.
 */
export const CLOUD_MAX_SECONDS = 3_600_000;
export const CLOUD_MAX_LAUNCHES = 100_000;
const capped = (value: number | null | undefined, max: number) => Math.min(Math.max(0, Math.floor(value ?? 0)), max);

export function playtimeGameRow(userId: string, g: GameEntry) {
  return {
    user_id: userId,
    console: g.console,
    name: g.name,
    seconds: capped(g.seconds, CLOUD_MAX_SECONDS),
    launches: capped(g.launches, CLOUD_MAX_LAUNCHES),
    last_played: g.last_played,
    first_played: g.first_played,
    favorite: g.favorite,
    last_emulator_id: g.last_emulator_id,
    rating: g.rating ?? null,
    notes: null,
    monthly: g.monthly ?? {},
    active_days: g.active_days ?? [],
    longest_session: capped(g.longest_session, CLOUD_MAX_SECONDS),
  };
}

async function upsertPlaytimeGames(rows: ReturnType<typeof playtimeGameRow>[]) {
  const { error } = await supabase.from("playtime_games").upsert(rows, { onConflict: "user_id,console,name" });
  const missingColumn = error && (error.code === "PGRST204" || PLAYTIME_MONTHLY_COLUMNS.some((c) => error.message?.includes(`'${c}'`)));
  if (!missingColumn) return error;
  console.warn("[EmuWorld] playtime_games has no monthly columns yet — run supabase/archive/supabase_playtime_monthly_migration.sql. Syncing without them.");
  const legacyRows = rows.map(({ monthly: _m, active_days: _d, longest_session: _l, ...rest }) => rest);
  const retry = await supabase.from("playtime_games").upsert(legacyRows, { onConflict: "user_id,console,name" });
  return retry.error;
}

interface GameCollection {
  name: string;
  games: string[];
}

interface PlaytimeStore {
  games: Record<string, GameEntry>;
  emulators: Record<string, number>;
  collections: GameCollection[];
}

interface ProfileStats {
  total_seconds: number;
  total_launches: number;
  games_played: number;
  favorite_count: number;
  most_played: GameEntry | null;
  favorite_game: GameEntry | null;
  top_games: GameEntry[];
  top_emulator_id: string | null;
  top_console: string | null;
  top_console_seconds: number;
  first_played: string | null;
  streak_days: number;
}
interface AchievementItem {
  id: string;
  name: string;
  description: string;
  icon: string;
  unlocked: boolean;
  unlocked_at: string | null;
  hidden: boolean;
}

interface AchievementRank {
  count: number;
  total: number;
  rank: string;
  icon: string;
}


interface RomStoreEntry {
  id: string;
  name: string;
  console: string;
  region: string;
  size: string;
  file_name: string;
  download_url: string;
  ia_id?: string;
  thumbnail_url?: string;
}

interface RgsConstructeur {
  id: string;
  nom: string;
  icon: string;
}

interface RgsConsole {
  id: string;
  nom: string;
  image: string;
  constructeur_id: string;
  nb_liens: number;
}

interface RgsLien {
  id: string;
  url: string;
  nb_fichiers: string;
  taille: string;
  mot_de_passe: string | null;
  createur: string;
  informations: string | null;
  dossier: string | null;
  is_signaled: string;
  date_creation: string | null;
}

interface RgsFile {
  nom: string;
  taille: string;
  url: string;
}

interface RgsSearchResult {
  id: string;
  nom: string;
  type_result: string;
  constructeur_nom?: string;
  image?: string;
  lien_id?: string;
  url?: string;
}

interface DownloadQueueItem {
  id: string;
  url: string;
  fileName?: string;
  status: 'pending' | 'downloading' | 'resolving' | 'complete' | 'error' | 'waiting';
  progress: number;
  message?: string;
  speed?: number;
  eta?: number;
}

interface RAGameAchievement {
  id: number;
  title: string;
  description: string;
  points: number;
  badge_name: string;
  date_earned: string | null;
  date_earned_hardcore: string | null;
}

interface RAGameInfo {
  game_id: number;
  title: string;
  console_name: string;
  image_icon: string;
  num_achievements: number;
  achievements: RAGameAchievement[];
  num_earned: number;
  num_earned_hardcore: number;
}

interface RACompletedGame {
  game_id: number;
  title: string;
  console_name: string;
  image_icon: string;
  max_possible: number;
  num_awarded: number;
  hardcore_mode: boolean;
}

interface VimmConsole {
  id: string;
  name: string;
  image: string;
  manufacturer: string;
  target_console: string;
}

interface VimmGame {
  id: string;
  name: string;
  region: string;
  version: string;
  languages: string;
  rating: string;
  size: string;
  console_name: string;
  box_url: string;
  page_url: string;
}

interface GamepadButtonMapping {
  action: string;
  label: string;
  buttonIndex: number;
}

interface GamepadConfig {
  selectedIndex: number;
  deadzone: number;
  mappings: GamepadButtonMapping[];
}

const DEFAULT_GAMEPAD_MAPPINGS: GamepadButtonMapping[] = [
  { action: "confirm", label: "A", buttonIndex: 0 },
  { action: "back", label: "B", buttonIndex: 1 },
  { action: "details", label: "X", buttonIndex: 2 },
  { action: "favorite", label: "Y", buttonIndex: 3 },
  { action: "prevPage", label: "LB", buttonIndex: 4 },
  { action: "nextPage", label: "RB", buttonIndex: 5 },
  { action: "search", label: "Select", buttonIndex: 8 },
  { action: "settings", label: "Start", buttonIndex: 9 },
];

const GAMEPAD_ACTIONS_FR: Record<string, string> = {
  confirm: "Confirmer / Lancer",
  back: "Retour",
  details: "Détails",
  favorite: "Favori",
  prevPage: "Page précédente",
  nextPage: "Page suivante",
  search: "Big Picture",
  settings: "Controller",
};

const GAMEPAD_ACTIONS_EN: Record<string, string> = {
  confirm: "Confirm / Launch",
  back: "Back",
  details: "Details",
  favorite: "Favorite",
  prevPage: "Previous page",
  nextPage: "Next page",
  search: "Big Picture",
  settings: "Controller",
};

// Gamepad navigation zones: the v3 top bar, then the page.
/** Dialogs drawn over the app: while one is open the pad stays inside it. */
const DIALOG_SEL = ".account-overlay, .login-overlay, .notes-modal-overlay, .friend-profile-overlay, .ra-overlay, .chat-overlay, .onboarding-overlay, .rom-context-overlay";
/**
 * Left / right on a slider the pad is on: one step of about 1/36 of its
 * range (a fine step, like the accent hue's 1 of 360, would take ages).
 * Sets the value the way React sees it, then sends the input event.
 */
export function nudgeRange(el: HTMLInputElement, direction: 1 | -1) {
  const min = Number(el.min || 0), max = Number(el.max || 100);
  const step = el.step === "any" ? (max - min) / 100 : Number(el.step || 1);
  const jump = Math.max(step, Math.round((max - min) / 36 / step) * step);
  const next = Math.min(max, Math.max(min, Number(el.value) + direction * jump));
  const decimals = (String(step).split(".")[1] ?? "").length;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(el, next.toFixed(decimals));
  el.dispatchEvent(new Event("input", { bubbles: true }));
}

/** The dialog on top (the last one drawn), if any. */
function topDialog(): HTMLElement | null {
  const all = document.querySelectorAll<HTMLElement>(DIALOG_SEL);
  return all.length > 0 ? all[all.length - 1] : null;
}
/** What the pad can reach in a dialog: its visible buttons, fields and links. */
function dialogNavItems(dialog: HTMLElement): HTMLElement[] {
  return [...dialog.querySelectorAll<HTMLElement>("button:not(:disabled), input:not([type=hidden]):not(:disabled), select:not(:disabled), textarea:not(:disabled), a[href]")]
    .filter(el => { const r = el.getBoundingClientRect(); return r.width > 0 || r.height > 0 || !document.body.getBoundingClientRect().width; });
}
const TOP_NAV_SEL = ".v3-topbar .gamepad-nav-item";
const CONTENT_NAV_SEL = ".main-content .game-card, .main-content .rgs-console-card, .main-content .emu-card, .main-content .vimm-game-row, .main-content .gamepad-nav-item, .main-content .friend-card, .main-content .btn, .main-content .settings__field-input, .main-content .leaderboard-entry, .main-content .changelog-card, .main-content .store-source-toggle__btn, .main-content .theme-picker__item";
/** An item inside another one (a button on a card) is reached through it (A / menu). */
export const CONTENT_ITEM_SEL = CONTENT_NAV_SEL.replace(/\.main-content /g, "");
/** Boxes of the page's items for the pad; nested items get no box, so they are skipped. */
function contentNavBoxes(items: NodeListOf<HTMLElement>) {
  return [...items].map(el => el.parentElement?.closest(CONTENT_ITEM_SEL) ? { left: 0, top: 0, width: 0, height: 0 } : boxOf(el));
}

/* Brand logos: use one "emblematic" console logo per brand so everything comes
   from the same source (RetroArch monochrome pack) and looks visually consistent.
   Falls back to a curated emoji when no console logo exists. */
const BRAND_REPRESENTATIVE_CONSOLE: Record<string, string | null> = {
  "Nintendo": "Nintendo - Nintendo Entertainment System",
  "Sony": "Sony - PlayStation",
  "Sega": "Sega - Mega Drive - Genesis",
  "Microsoft": "Microsoft - Xbox",
  "Atari": "Atari - 2600",
  "NEC": "NEC - PC Engine - TurboGrafx 16",
  "SNK": null,           // RetroArch monochrome has no clean SNK logo
  "Panasonic": "The 3DO Company - 3DO",
  "Commodore": null,
  "Arcade": null,
  "Arcade & Retro": null,
  "Multi-System": null,
};

const BRAND_EMOJI_FALLBACK: Record<string, string> = {
  "Nintendo": "🍄",
  "Sony": "🎮",
  "Sega": "🦔",
  "Microsoft": "❎",
  "Atari": "🕹️",
  "NEC": "🔶",
  "Panasonic": "💿",
  "Commodore": "💾",
  "SNK": "🅰️",
  "Arcade": "🕹️",
  "Arcade & Retro": "🕹️",
  "Multi-System": "🔄",
};

const BRAND_CARBON_SLUG: Record<string, string | null> = {
  "Nintendo": "nes",
  "Sony": "psx",
  "Sega": "megadrive",
  "Microsoft": "xbox",
  "Atari": "atari",
  "NEC": "pcengine",
  "SNK": "neogeo",
  "Panasonic": "3do",
  "Commodore": "amiga",
  "Arcade": "arcade",
  "Arcade & Retro": "arcade",
  "Multi-System": "retroarch",
};

/** Logos that are a picture, not a console wordmark: Multi-System is RetroArch. */
const LOGO_IMAGE: Record<string, string> = {
  "Multi-System": "https://raw.githubusercontent.com/libretro/RetroArch/master/media/retroarch-96x96.png",
};

/** A square logo picture (LOGO_IMAGE), or the emoji when it cannot load. */
const LogoImage = ({ name, size, className, emoji }: { name: string; size: number; className: string; emoji: string }) => {
  const [failed, setFailed] = useState(false);
  if (failed) return <span className={`${className} ${className}--emoji`} style={{ fontSize: size * 0.75 }} aria-label={name}>{emoji}</span>;
  return <img className={className} src={LOGO_IMAGE[name]} alt={name} style={{ height: size, width: size, objectFit: "contain" }} onError={() => setFailed(true)} />;
};

export const BrandLogo = ({ brand, size = 32 }: { brand: string; size?: number }) => {
  if (LOGO_IMAGE[brand]) return <LogoImage name={brand} size={size} className="brand-logo" emoji={BRAND_EMOJI_FALLBACK[brand] || "🎮"} />;
  return <BrandWordmark brand={brand} size={size} />;
};

const BrandWordmark = ({ brand, size }: { brand: string; size: number }) => {
  const carbonSlug = BRAND_CARBON_SLUG[brand];
  const retroarchSlug = BRAND_REPRESENTATIVE_CONSOLE[brand];
  const emoji = BRAND_EMOJI_FALLBACK[brand] || "🎮";
  const [level, setLevel] = useState<0 | 1 | 2>(0);

  if (level === 2 || (!carbonSlug && !retroarchSlug)) {
    return (
      <span
        className="brand-logo brand-logo--emoji"
        style={{ fontSize: size * 0.75 }}
        aria-label={brand}
      >
        {emoji}
      </span>
    );
  }

  if (level === 1 && retroarchSlug) {
    return (
      <img
        className="brand-logo"
        src={`https://raw.githubusercontent.com/libretro/retroarch-assets/master/xmb/monochrome/png/${encodeURIComponent(retroarchSlug)}.png`}
        alt={brand}
        style={{ height: size, width: size * 1.6, objectFit: "contain", filter: "brightness(0) invert(1)" }}
        onError={() => setLevel(2)}
      />
    );
  }

  return (
    <img
      className="brand-logo"
      src={`https://raw.githubusercontent.com/fabricecaruso/es-theme-carbon/master/art/logos/${carbonSlug}.svg`}
      alt={brand}
      style={{ height: size, width: size * 1.6, objectFit: "contain" }}
      onError={() => setLevel(retroarchSlug ? 1 : 2)}
    />
  );
};

/* ============================
   Console icon mapping
   ============================ */
const CONSOLE_ICONS: Record<string, string> = {
  "NES": "🔴",
  "Super Nintendo": "🟣",
  "Nintendo 64": "🟡",
  "Game Boy Advance": "🟢",
  "Nintendo DS": "📱",
  "Nintendo Switch": "🎌",
  "Nintendo Switch 2": "🎌",
  "GameCube / Wii": "🐬",
  "Wii U": "📽️",
  "Virtual Boy": "🕶️",
  "PlayStation 1": "⚪",
  "PlayStation 2": "🔵",
  "PlayStation 3": "💿",
  "PlayStation 4": "🎮",
  "PlayStation 5": "🎮",
  "PlayStation Portable": "⬛",
  "Dreamcast": "🌀",
  "Mega Drive": "🎮",
  "Master System": "🕹️",
  "Game Gear": "📟",
  "Saturn": "🪐",
  "Xbox": "❎",
  "DOS / Win 3.x": "💾",
  "Arcade": "🕹️",
  "Neo-Geo": "🅰️",
  "PC Engine": "🔶",
  "Atari 2600": "🟤",
  "WonderSwan": "🔲",
  "Multi-System": "🔄",
};

/* RetroArch monochrome asset names, indexed by the user-facing console label.
   Source: https://github.com/libretro/retroarch-assets/tree/master/xmb/monochrome/png */
const CONSOLE_RETROARCH_SLUG: Record<string, string> = {
  "NES": "Nintendo - Nintendo Entertainment System",
  "Nes": "Nintendo - Nintendo Entertainment System",
  "Famicom": "Nintendo - Nintendo Entertainment System",
  "Super Nintendo": "Nintendo - Super Nintendo Entertainment System",
  "Super Nes": "Nintendo - Super Nintendo Entertainment System",
  "SNES": "Nintendo - Super Nintendo Entertainment System",
  "Super Famicom": "Nintendo - Super Nintendo Entertainment System",
  "Nintendo 64": "Nintendo - Nintendo 64",
  "N64": "Nintendo - Nintendo 64",
  "Game Boy": "Nintendo - Game Boy",
  "Game Boy Color": "Nintendo - Game Boy Color",
  "GBC": "Nintendo - Game Boy Color",
  "Game Boy Advance": "Nintendo - Game Boy Advance",
  "GBA": "Nintendo - Game Boy Advance",
  "Nintendo DS": "Nintendo - Nintendo DS",
  "NDS": "Nintendo - Nintendo DS",
  "Nintendo 3DS": "Nintendo - Nintendo 3DS",
  "3DS": "Nintendo - Nintendo 3DS",
  "GameCube": "Nintendo - GameCube",
  "Gamecube": "Nintendo - GameCube",
  "GameCube / Wii": "Nintendo - GameCube",
  "GameCube - Wii": "Nintendo - GameCube",
  "Wii": "Nintendo - Wii",
  "Wii U": "Nintendo - Wii U",
  "WiiU": "Nintendo - Wii U",
  "Nintendo Switch": "Nintendo - Switch",
  "Switch": "Nintendo - Switch",
  "Virtual Boy": "Nintendo - Virtual Boy",
  "VirtualBoy": "Nintendo - Virtual Boy",

  "PlayStation 1": "Sony - PlayStation",
  "PS1": "Sony - PlayStation",
  "PlayStation": "Sony - PlayStation",
  "PlayStation 2": "Sony - PlayStation 2",
  "PS2": "Sony - PlayStation 2",
  "PlayStation 3": "Sony - PlayStation 3",
  "PS3": "Sony - PlayStation 3",
  "PlayStation 4": "Sony - PlayStation 4",
  "PS4": "Sony - PlayStation 4",
  "PlayStation 5": "Sony - PlayStation 5",
  "PS5": "Sony - PlayStation 5",
  "PSP": "Sony - PlayStation Portable",
  "PlayStation Portable": "Sony - PlayStation Portable",
  "PlayStation Vita": "Sony - PlayStation Vita",
  "PS Vita": "Sony - PlayStation Vita",

  "Mega Drive": "Sega - Mega Drive - Genesis",
  "Genesis": "Sega - Mega Drive - Genesis",
  "Master System": "Sega - Master System - Mark III",
  "Game Gear": "Sega - Game Gear",
  "Saturn": "Sega - Saturn",
  "Dreamcast": "Sega - Dreamcast",
  "Sega 32X": "Sega - 32X",
  "32X": "Sega - 32X",
  "Sega CD": "Sega - Mega-CD - Sega CD",

  "Xbox": "Microsoft - Xbox",
  "Xbox 360": "Microsoft - Xbox 360",

  "Atari 2600": "Atari - 2600",
  "Atari 5200": "Atari - 5200",
  "Atari 7800": "Atari - 7800",
  "Jaguar": "Atari - Jaguar",
  "Lynx": "Atari - Lynx",

  "TurboGrafx-16": "NEC - PC Engine - TurboGrafx 16",
  "TG16": "NEC - PC Engine - TurboGrafx 16",
  "TurboGrafx-CD": "NEC - PC Engine CD - TurboGrafx-CD",
  "TGCD": "NEC - PC Engine CD - TurboGrafx-CD",

  "CD-i": "Philips - CD-i",
};

const CONSOLE_CARBON_SLUG: Record<string, string> = {
  "NES": "nes",
  "Nes": "nes",
  "Famicom": "nes",
  "Super Nintendo": "snes",
  "SNES": "snes",
  "Super Nes": "snes",
  "Nintendo 64": "n64",
  "N64": "n64",
  "Game Boy": "gb",
  "Game Boy Color": "gbc",
  "GBC": "gbc",
  "Game Boy Advance": "gba",
  "GBA": "gba",
  "Nintendo DS": "nds",
  "NDS": "nds",
  "Nintendo 3DS": "3ds",
  "3DS": "3ds",
  "GameCube": "gc",
  "Gamecube": "gc",
  "GameCube / Wii": "gc",
  "GameCube - Wii": "gc",
  "Wii": "wii",
  "Wii U": "wiiu",
  "WiiU": "wiiu",
  "Nintendo Switch": "switch",
  "Switch": "switch",
  "Virtual Boy": "virtualboy",
  "VirtualBoy": "virtualboy",
  "PlayStation 1": "psx",
  "PS1": "psx",
  "PlayStation": "psx",
  "PlayStation 2": "ps2",
  "PS2": "ps2",
  "PlayStation 3": "ps3",
  "PS3": "ps3",
  "PlayStation 4": "ps4",
  "PS4": "ps4",
  "PSP": "psp",
  "PlayStation Portable": "psp",
  "Mega Drive": "megadrive",
  "Genesis": "genesis",
  "Master System": "mastersystem",
  "Game Gear": "gamegear",
  "Saturn": "saturn",
  "Dreamcast": "dreamcast",
  "Sega CD": "segacd",
  "Sega 32X": "sega32x",
  "32X": "sega32x",
  "Xbox": "xbox",
  "Xbox 360": "xbox360",
  "Atari 2600": "atari2600",
  "Atari 5200": "atari5200",
  "Atari 7800": "atari7800",
  "Jaguar": "atarijaguar",
  "Lynx": "atarilynx",
  "PC Engine": "pcengine",
  "TurboGrafx-16": "pcengine",
  "TG16": "pcengine",
  "TurboGrafx-CD": "pcenginecd",
  "Neo-Geo": "neogeo",
  "Arcade": "arcade",
  "WonderSwan": "wonderswan",
  "DOS / Win 3.x": "dos",
  "CD-i": "cdi",
  "CDi": "cdi",
};

/* Wordmarks shipped with the app: consoles too recent for the logo set the
   others come from (es-theme-carbon has no PS5 nor Switch 2). */
const CONSOLE_LOCAL_LOGO: Record<string, string> = {
  "PlayStation 5": ps5Logo,
  "PS5": ps5Logo,
  "Nintendo Switch 2": switch2Logo,
  "Switch 2": switch2Logo,
};

export const ConsoleLogo = ({ name, size = 56 }: { name: string; size?: number }) => {
  if (LOGO_IMAGE[name]) return <LogoImage name={name} size={size} className="console-logo" emoji={CONSOLE_ICONS[name] || "🎮"} />;
  if (CONSOLE_LOCAL_LOGO[name]) {
    return <img className="console-logo" src={CONSOLE_LOCAL_LOGO[name]} alt={name} style={{ width: size * 1.6, height: size, objectFit: "contain" }} />;
  }
  return <ConsoleWordmark name={name} size={size} />;
};

const ConsoleWordmark = ({ name, size }: { name: string; size: number }) => {
  const carbonSlug = CONSOLE_CARBON_SLUG[name];
  const retroarchSlug = CONSOLE_RETROARCH_SLUG[name];
  const emoji = CONSOLE_ICONS[name] || "🎮";
  const [level, setLevel] = useState<0 | 1 | 2>(0);

  if (level === 2 || (!carbonSlug && !retroarchSlug)) {
    return (
      <span
        className="console-logo console-logo--emoji"
        style={{ fontSize: size, lineHeight: 1 }}
        aria-label={name}
      >
        {emoji}
      </span>
    );
  }

  if (level === 1 && retroarchSlug) {
    return (
      <img
        className="console-logo"
        src={`https://raw.githubusercontent.com/libretro/retroarch-assets/master/xmb/monochrome/png/${encodeURIComponent(retroarchSlug)}.png`}
        alt={name}
        style={{ width: size * 1.6, height: size, objectFit: "contain", filter: "brightness(0) invert(1)" }}
        onError={() => setLevel(2)}
      />
    );
  }

  return (
    <img
      className="console-logo"
      src={`https://raw.githubusercontent.com/fabricecaruso/es-theme-carbon/master/art/logos/${carbonSlug}.svg`}
      alt={name}
      style={{ width: size * 1.6, height: size, objectFit: "contain" }}
      onError={() => setLevel(retroarchSlug ? 1 : 2)}
    />
  );
};

const EMU_LOGO_URL: Record<string, string> = {
  "mesen": "https://raw.githubusercontent.com/SourMesen/Mesen2/master/UI/Assets/Icon.png",
  "mgba": "https://raw.githubusercontent.com/mgba-emu/mgba/master/res/mgba-256.png",
  "dolphin": "https://raw.githubusercontent.com/dolphin-emu/dolphin/master/Data/dolphin-emu.png",
  "melonds": "https://raw.githubusercontent.com/melonDS-emu/melonDS/master/res/icon/melon_256x256.png",
  "azahar": "https://raw.githubusercontent.com/azahar-emu/azahar/master/dist/azahar.svg",
  "cemu": "https://raw.githubusercontent.com/cemu-project/Cemu/main/src/resource/logo_icon.png",
  "duckstation": "https://raw.githubusercontent.com/stenzek/duckstation/master/data/resources/images/duck.png",
  "pcsx2": "https://avatars.githubusercontent.com/u/6278711?s=200",
  "rpcs3": "https://raw.githubusercontent.com/RPCS3/rpcs3/master/rpcs3/rpcs3.png",
  "shadps4": "https://raw.githubusercontent.com/shadps4-emu/shadPS4/main/.github/shadps4.png",
  "lichii": "https://raw.githubusercontent.com/zortos293/Lichii/nx2/dist/branding/lichii_icon.png",
  "ppsspp": "https://raw.githubusercontent.com/hrydgard/ppsspp/master/icons/hicolor/256x256/apps/ppsspp.png",
  "flycast": "https://raw.githubusercontent.com/flyinghead/flycast/master/shell/linux/flycast.png",
  "xemu": "https://raw.githubusercontent.com/xemu-project/xemu/master/ui/icons/xemu.svg",
  "xenia": "https://raw.githubusercontent.com/xenia-canary/xenia-canary/canary_experimental/assets/icon/256.png",
};

const RETROARCH_LOGO = "https://raw.githubusercontent.com/libretro/RetroArch/master/media/retroarch-96x96.png";

const EmuLogo = ({ id, consoleName, size = 40 }: { id: string; consoleName: string; size?: number }) => {
  const [failed, setFailed] = useState(false);
  const url = EMU_LOGO_URL[id];

  if (id === "retroarch") {
    return (
      <img
        className="emu-logo"
        src="https://raw.githubusercontent.com/libretro/RetroArch/master/media/retroarch-96x96.png"
        alt="RetroArch"
        style={{ width: size, height: size, objectFit: "contain", borderRadius: 8 }}
      />
    );
  }

  if (id.startsWith("retroarch-")) {
    return <ConsoleLogo name={consoleName} size={size} />;
  }

  if (!url || failed) {
    return <ConsoleLogo name={consoleName} size={size} />;
  }

  return (
    <img
      className="emu-logo"
      src={url}
      alt={id}
      style={{ width: size, height: size, objectFit: "contain", borderRadius: 8 }}
      onError={() => setFailed(true)}
    />
  );
};

/* Short human-readable playtime (e.g. "1h 30m", "24m", "45s"). */
const formatPlaytime = (seconds: number): string => {
  if (!seconds) return "";
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = seconds % 60;
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m`;
  return `${s}s`;
};

/* ============================
   Components
   ============================ */

const RA_SUPPORTED_CONSOLES = new Set([
  "NES", "Super Nintendo", "Nintendo 64", "Game Boy Advance", "Game Boy",
  "Game Boy Color", "Nintendo DS", "Virtual Boy", "PlayStation 1",
  "PlayStation 2", "PlayStation Portable", "Mega Drive", "Master System",
  "Game Gear", "Saturn", "Dreamcast", "Arcade", "Neo-Geo", "PC Engine",
  "Atari 2600", "WonderSwan",
]);

/**
 * Cover <img> for portrait (3:4) slots. iiDB art is square: cropping it to
 * 3:4 cut off the sides of the logo, so square or landscape images are shown
 * whole ("contain") over a blurred copy of themselves. Portrait box art is
 * unchanged.
 */
export const CoverImage = ({ src, alt }: { src: string; alt: string }) => {
  const [wide, setWide] = useState(false);
  useEffect(() => setWide(false), [src]);
  return (
    <>
      {wide && <img className="cover-backdrop" src={src} alt="" aria-hidden="true" />}
      <img
        src={src}
        alt={alt}
        className={wide ? "cover--contain" : undefined}
        onLoad={(e) => {
          const img = e.currentTarget;
          if (img.naturalHeight > 0) setWide(img.naturalWidth / img.naturalHeight >= 0.9);
        }}
      />
    </>
  );
};

/** style={{ "--console-hue" }} for a console's card: .v3-ring / tiles take its color. */
function consoleHueStyle(consoleName: string): React.CSSProperties | undefined {
  const hue = consoleHue(consoleName);
  return hue === null ? undefined : ({ "--console-hue": hue } as React.CSSProperties);
}

const DiscoverCover = ({ rom }: { rom: RomFile }) => {
  const [cover, setCover] = useState<string | null>(null);
  useEffect(() => {
    loadCover(rom.name, rom.console).then(setCover).catch(() => {});
  }, [rom.name, rom.console]);
  return (
    <div className="discover-card__cover">
      {cover ? <img src={cover} alt={rom.name} /> : <Gamepad2 size={24} />}
    </div>
  );
};

const SuggestionCover = ({ gameName, console: consoleName }: { gameName: string; console: string }) => {
  const [cover, setCover] = useState<string | null>(null);
  useEffect(() => {
    loadCover(gameName, consoleName).then(setCover).catch(() => {});
  }, [gameName, consoleName]);
  return (
    <div style={{ width: 56, height: 56, borderRadius: 10, overflow: "hidden", background: "var(--soft)", display: "flex", alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
      {cover ? <img src={cover} alt={gameName} style={{ width: "100%", height: "100%", objectFit: "cover" }} /> : <Gamepad2 size={22} style={{ opacity: 0.4 }} />}
    </div>
  );
};

/** Settings → last cover-search events. Owns its subscription, so only it re-renders. */
export const BoxartLogList = () => {
  const { t } = useTranslation();
  const logs = useBoxartLogs();
  const listRef = useRef<HTMLDivElement>(null);
  // The newest event in view, inside the list only: scrollIntoView also
  // scrolled the page, so Settings opened at its bottom.
  useEffect(() => {
    const list = listRef.current;
    if (list) list.scrollTop = list.scrollHeight;
  }, [logs]);
  if (logs.length === 0) return <p className="settings__field-desc">{t("settings.noLogs")}</p>;
  return (
    <div className="logs-container" ref={listRef}>
      {logs.map((log, i) => (
        <div key={i} className="log-item">
          <span className="log-game">[{log.game}]</span>
          <span className="log-url">{log.url}</span>
          <span className={`log-status log-status--${log.status.toLowerCase().includes("success") ? "success" : "info"}`}>
            {log.status}
          </span>
        </div>
      ))}
    </div>
  );
};

// Memoized: the library shows hundreds of these, and App re-renders often.
// Every prop passed to it must keep its identity between renders.
const GameCard = memo(({ rom, onLaunch, onDelete, entry, onToggleFavorite, onOpenRA, onRate, onNotes, onContextMenu, onChooseCover }: {
  rom: RomFile,
  onLaunch: (rom: RomFile) => void,
  onDelete: (rom: RomFile) => void,
  entry?: GameEntry,
  onToggleFavorite?: (rom: RomFile) => void,
  onOpenRA?: (rom: RomFile) => void,
  onRate?: (rom: RomFile, rating: number) => void,
  onNotes?: (rom: RomFile) => void,
  onContextMenu?: (rom: RomFile, x: number, y: number) => void,
  onChooseCover?: (rom: RomFile) => void,
}) => {
  const { t } = useTranslation();
  // The cover is only loaded once the card comes near the screen.
  const { ref: cardRef, cover, setCover, loading, retry } = useLazyCover(rom);
  useCoverChanges(rom, setCover);

  return (
    <motion.div
      ref={cardRef}
      initial={{ opacity: 0, scale: 0.9 }}
      animate={{ opacity: 1, scale: 1 }}
      whileHover={{ scale: 1.02, y: -4 }}
      whileTap={{ scale: 0.98 }}
      className="game-card"
      data-rom-path={rom.path}
      style={consoleHue(rom.console) !== null ? ({ "--console-hue": consoleHue(rom.console) } as React.CSSProperties) : undefined}
      onContextMenu={(e) => { e.preventDefault(); onContextMenu?.(rom, e.clientX, e.clientY); }}
    >
      <div className={`game-card__cover ${loading ? 'game-card__cover--loading' : ''}`} onClick={() => onLaunch(rom)}>
        {cover ? (
          <CoverImage src={cover} alt={rom.name} />
        ) : !loading ? (
          <div className="game-card__placeholder">
            <span className="game-card__placeholder-icon">🎮</span>
            <div className="game-card__placeholder-title">{rom.name}</div>
            <button
              className="game-card__retry"
              onClick={(e) => { e.stopPropagation(); retry(); }}
              title={t("card.retryTitle")}
            >
              <RefreshCw size={12} /> {t("card.retry")}
            </button>
          </div>
        ) : null}
        <div className="game-card__overlay">
          <Play size={24} fill="currentColor" />
        </div>
        {/* "Changer la cover": on the cover, always shown when there is none. */}
        {onChooseCover && !loading && (
          <button
            className={`game-card__cover-btn gamepad-nav-item${cover ? "" : " game-card__cover-btn--shown"}`}
            data-tour="cover"
            onClick={(e) => { e.stopPropagation(); onChooseCover(rom); }}
            title={t("coverPicker.menu")}
          >
            <ImagePlus size={13} /> {t(cover ? "card.changeCover" : "card.chooseCover")}
          </button>
        )}
      </div>

      {/* Favorite toggle */}
      {onToggleFavorite && (
        <button
          className={`game-card__fav ${entry?.favorite ? "game-card__fav--active" : ""}`}
          onClick={(e) => { e.stopPropagation(); onToggleFavorite(rom); }}
          title={entry?.favorite ? t("game.removeFavorite") : t("game.addFavorite")}
        >
          {entry?.favorite ? "★" : "☆"}
        </button>
      )}

      {/* More options (three dots) */}
      {onContextMenu && (
        <button
          className="game-card__more gamepad-nav-item"
          onClick={(e) => { e.stopPropagation(); onContextMenu(rom, e.clientX, e.clientY); }}
          title={t("card.moreOptions")}
        >
          ⋯
        </button>
      )}

      {/* Delete Button */}
      <button
        className="game-card__delete"
        onClick={(e) => {
          e.stopPropagation();
          if (confirm(t("game.deleteConfirm", { name: rom.name }))) {
            onDelete(rom);
          }
        }}
        title={t("game.delete")}
      >
        <Trash2 size={14} />
      </button>

      {/* Notes Button */}
      {onNotes && (
        <button
          className="game-card__notes"
          onClick={(e) => { e.stopPropagation(); onNotes(rom); }}
          title={t("game.notes")}
        >
          <StickyNote size={14} />
          {entry?.notes && <span className="game-card__notes-dot" />}
        </button>
      )}

      {/* RetroAchievements Button */}
      {onOpenRA && RA_SUPPORTED_CONSOLES.has(rom.console) && (
        <button
          className="game-card__ra"
          onClick={(e) => { e.stopPropagation(); onOpenRA(rom); }}
          title="RetroAchievements"
        >
          <Trophy size={14} />
        </button>
      )}

      {/* Playtime badge */}
      {entry && entry.seconds > 0 && (
        <div className="game-card__playtime" title={t("card.launchesTitle", { count: entry.launches })}>
          ⏱ {formatPlaytime(entry.seconds)}
        </div>
      )}

      <div className="game-card__info" onClick={() => onLaunch(rom)}>
        <div className="game-card__name">{rom.name}</div>
        <div className="game-card__rating" onClick={(e) => e.stopPropagation()}>
          {[1, 2, 3, 4, 5].map((star) => (
            <span
              key={star}
              className={`game-card__star ${(entry?.rating ?? 0) >= star ? "game-card__star--filled" : ""}`}
              onClick={() => onRate?.(rom, (entry?.rating ?? 0) === star ? 0 : star)}
            >★</span>
          ))}
        </div>
        <div className="game-card__meta">{rom.console} • {rom.extension.toUpperCase()}</div>
      </div>
    </motion.div>
  );
});

const BigPictureCard = ({ rom, focused, entry, onLaunch, onChooseCover }: {
  rom: RomFile;
  focused: boolean;
  entry?: GameEntry;
  onLaunch: () => void;
  onChooseCover?: () => void;
}) => {
  const [cover, setCover] = useState<string | null>(null);

  useEffect(() => {
    loadCover(rom.name, rom.console).then(setCover).catch(() => {});
  }, [rom.name, rom.console]);
  useCoverChanges(rom, setCover);

  return (
    <motion.div
      className={`bp-card gamepad-nav-item ${focused ? "bp-card--focused" : ""}`}
      data-rom-path={rom.path}
      style={consoleHueStyle(rom.console)}
      onClick={onLaunch}
      onContextMenu={(e) => { e.preventDefault(); onChooseCover?.(); }}
      whileHover={{ scale: 1.04 }}
      whileTap={{ scale: 0.96 }}
    >
      <div className="bp-card__cover">
        {cover ? (
          <img src={cover} alt={rom.name} />
        ) : (
          <div className="bp-card__placeholder">
            <span className="bp-card__placeholder-name">{rom.name}</span>
          </div>
        )}
      </div>
      <div className="bp-card__info">
        <div className="bp-card__name">{rom.name}</div>
        {entry && entry.seconds > 0 && (
          <div className="bp-card__playtime">⏱ {formatPlaytime(entry.seconds)}</div>
        )}
      </div>
    </motion.div>
  );
};

const RomStoreCard = ({ rom, onDownload, downloading, downloaded, stats }: {
  rom: RomStoreEntry,
  onDownload: (rom: RomStoreEntry) => void,
  downloading: boolean,
  downloaded: boolean,
  stats?: DownloadStats
}) => {
  const { t } = useTranslation();
  const [cover, setCover] = useState<string | null>(null);
  const [loadingCover, setLoadingCover] = useState(false);

  const formatBytes = (bytes: number) => {
    if (bytes === 0) return '0 B';
    const k = 1024;
    const sizes = ['B', 'KB', 'MB', 'GB'];
    const i = Math.floor(Math.log(bytes) / Math.log(k));
    return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i];
  };

  const formatTime = (seconds: number) => {
    if (seconds <= 0) return 'calculating...';
    if (seconds < 60) return `${seconds}s left`;
    const mins = Math.floor(seconds / 60);
    const secs = seconds % 60;
    return `${mins}m ${secs}s left`;
  };

  useEffect(() => {
    const fetchCover = async () => {
      // If we already have a direct site thumbnail from IA, use it immediately
      if (rom.thumbnail_url) return;

      try {
        setLoadingCover(true);
        const dataUrl: string = await invoke("fetch_boxart", { 
          gameName: rom.name, 
          console: rom.console 
        });
        setCover(dataUrl);
      } catch (e) {
        // No cover found
      } finally {
        setLoadingCover(false);
      }
    };
    fetchCover();
  }, [rom.name, rom.console, rom.thumbnail_url]);

  return (
    <motion.div
      layout
      initial={{ opacity: 0, scale: 0.9 }}
      animate={{ opacity: 1, scale: 1 }}
      className="store-card"
    >
      <div className="store-card__cover">
        {cover || rom.thumbnail_url ? (
          <img src={cover || rom.thumbnail_url} alt={rom.name} className="store-card__img" />
        ) : (
          <div className="store-card__placeholder">
            <span className="store-card__placeholder-icon">
              {loadingCover ? <RefreshCw className="animate-spin" size={24} /> : (CONSOLE_ICONS[rom.console] || "🎮")}
            </span>
            {!loadingCover && <div className="store-card__placeholder-text">{rom.console}</div>}
          </div>
        )}
        <div className="store-card__badge">{rom.region}</div>
      </div>
      <div className="store-card__info">
        <div className="store-card__name" title={rom.name}>{rom.name}</div>
        <div className="store-card__meta">
          <span>{rom.console}</span>
          <span className="store-card__size">{rom.size}</span>
        </div>
        <button 
          className={`btn btn--full ${downloaded ? 'btn--success' : downloading ? 'btn--loading' : 'btn--primary'}`}
          onClick={() => onDownload(rom)}
          disabled={downloading || downloaded}
        >
          {downloaded ? (
            <><Check size={14} /> {t("card.downloaded")}</>
          ) : downloading ? (
            <div className="download-stats-container">
              <div className="download-stats-row">
                <RefreshCw size={12} className="animate-spin" />
                <span>{stats?.progress || 0}%</span>
                <span className="download-stats-divider">•</span>
                <span>{formatTime(stats?.eta || 0)}</span>
              </div>
              <div className="download-stats-subtext">
                {formatBytes(stats?.downloaded_bytes || 0)} / {formatBytes(stats?.total_bytes || 0)} 
                {stats?.speed_bps ? ` • ${formatBytes(stats.speed_bps)}/s` : ""}
              </div>
            </div>
          ) : (
            <><Download size={14} /> {t("card.download")}</>
          )}
        </button>
      </div>
    </motion.div>
  );
};

/* ============================
   App Component
   ============================ */
function OverlayWindow() {
  const { t: tr } = useTranslation();
  const [tab, setTab] = useState<"achievements" | "friends" | "chat" | "notes">("achievements");
  const [notes, setNotes] = useState("");
  const [chatMessages, setChatMessages] = useState<any[]>([]);
  const [chatInput, setChatInput] = useState("");
  const [raInfo, setRaInfo] = useState<any>(null);
  const [friends, setFriends] = useState<any[]>([]);
  const [presences, setPresences] = useState<any[]>([]);
  const [currentGame, setCurrentGame] = useState<{ name: string; console: string } | null>(null);
  const [userId, setUserId] = useState<string | null>(null);
  const [chatTarget, setChatTarget] = useState<{ id: string; username: string } | null>(null);
  const chatEndRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    (async () => {
      const [gameName, consoleName] = await invoke<[string | null, string | null]>("get_current_playing");
      if (gameName && consoleName) {
        setCurrentGame({ name: gameName, console: consoleName });
        invoke<any>("get_ra_game_progress", { gameName, console: consoleName })
          .then(info => setRaInfo(info))
          .catch(() => {});
        const playtime = await invoke<any>("get_playtime");
        const key = `${consoleName}::${gameName}`;
        if (playtime?.games?.[key]?.notes) setNotes(playtime.games[key].notes);
      }

      const { data: { user } } = await supabase.auth.getUser();
      if (user) {
        setUserId(user.id);
        const { data } = await supabase
          .from("friendships")
          .select("*")
          .or(`requester_id.eq.${user.id},addressee_id.eq.${user.id}`)
          .eq("status", "accepted");
        if (data && data.length > 0) {
          const friendIds = data.map((f: any) => f.requester_id === user.id ? f.addressee_id : f.requester_id);
          const { data: profiles } = await supabase.from("profiles").select("id, username, avatar_url").in("id", friendIds);
          const profileMap = new Map((profiles || []).map((p: any) => [p.id, p]));
          const enriched = data.map((f: any) => {
            const otherId = f.requester_id === user.id ? f.addressee_id : f.requester_id;
            return { ...f, profile: profileMap.get(otherId) || { username: tr("overlay.anonymous"), avatar_url: null }, otherId };
          });
          setFriends(enriched);
          const { data: pres } = await supabase.from("presence").select("*").in("user_id", friendIds);
          setPresences(pres || []);
        }
      }
    })();
  }, []);

  useEffect(() => {
    if (!chatTarget || !userId) return;
    (async () => {
      const { data } = await supabase
        .from("messages")
        .select("*")
        .or(`and(sender_id.eq.${userId},receiver_id.eq.${chatTarget.id}),and(sender_id.eq.${chatTarget.id},receiver_id.eq.${userId})`)
        .order("created_at", { ascending: true })
        .limit(50);
      setChatMessages(data || []);
      setTimeout(() => chatEndRef.current?.scrollIntoView({ behavior: "smooth" }), 100);
    })();
  }, [chatTarget, userId]);

  const sendMessage = async () => {
    if (!userId || !chatTarget || !chatInput.trim()) return;
    const content = chatInput.trim();
    if (content.length > 2000) return;
    setChatInput("");
    const { data } = await supabase.from("messages").insert({ sender_id: userId, receiver_id: chatTarget.id, content }).select().single();
    if (data) {
      setChatMessages(prev => [...prev, data]);
      setTimeout(() => chatEndRef.current?.scrollIntoView({ behavior: "smooth" }), 50);
    }
  };

  const [notesSaved, setNotesSaved] = useState(false);
  const saveNotes = async () => {
    if (currentGame) {
      await invoke("set_game_notes", { console: currentGame.console, name: currentGame.name, notes });
      setNotesSaved(true);
      setTimeout(() => setNotesSaved(false), 2000);
    }
  };

  const closeOverlay = () => { invoke("close_overlay_window").catch(() => {}); };

  useEffect(() => {
    const handler = (e: KeyboardEvent) => { if (e.key === "Escape") closeOverlay(); };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, []);

  return (
    <div style={{ width: "100vw", height: "100vh", background: "rgba(0,0,0,0.7)", display: "flex", alignItems: "center", justifyContent: "center", fontFamily: "'Inter', 'Segoe UI', sans-serif" }}>
      <div style={{ width: 720, maxHeight: "85vh", background: "rgba(20,20,30,0.97)", borderRadius: 16, border: "1px solid rgba(255,255,255,0.1)", display: "flex", flexDirection: "column", overflow: "hidden", boxShadow: "0 25px 80px rgba(0,0,0,0.6)" }}>
        <div style={{ display: "flex", alignItems: "center", padding: "14px 20px", borderBottom: "1px solid rgba(255,255,255,0.08)", justifyContent: "space-between" }}>
          <div style={{ display: "flex", gap: 6 }}>
            {(["achievements", "friends", "chat", "notes"] as const).map(t => (
              <button key={t} onClick={() => setTab(t)} style={{ padding: "7px 14px", borderRadius: 8, border: "none", background: tab === t ? "rgba(99,102,241,0.85)" : "rgba(255,255,255,0.06)", color: tab === t ? "#fff" : "rgba(255,255,255,0.7)", cursor: "pointer", fontSize: 13, fontWeight: tab === t ? 600 : 400, transition: "all 0.15s" }}>
                {t === "achievements" ? tr("overlay.tabAchievements") : t === "friends" ? tr("overlay.tabFriends") : t === "chat" ? tr("overlay.tabChat") : tr("overlay.tabNotes")}
              </button>
            ))}
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
            {currentGame && <span style={{ fontSize: 12, color: "rgba(255,255,255,0.5)" }}>{currentGame.name}</span>}
            <button onClick={closeOverlay} style={{ background: "rgba(255,255,255,0.06)", border: "none", color: "#fff", cursor: "pointer", fontSize: 14, width: 28, height: 28, borderRadius: 6, display: "flex", alignItems: "center", justifyContent: "center" }}>✕</button>
          </div>
        </div>
        <PerfStrip />
        <div style={{ flex: 1, padding: 20, overflowY: "auto", color: "#fff", minHeight: 350 }}>
          {tab === "achievements" && (
            <div>
              {raInfo && raInfo.achievements && raInfo.achievements.length > 0 ? (
                <>
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 16, padding: "10px 14px", background: "rgba(99,102,241,0.1)", borderRadius: 10 }}>
                    <span style={{ fontSize: 13, fontWeight: 600 }}>{tr("overlay.unlockedCount", { earned: raInfo.num_earned || raInfo.achievements.filter((a: any) => a.date_earned).length, total: raInfo.achievements.length })}</span>
                    <span style={{ fontSize: 13, fontWeight: 600, color: "#a78bfa" }}>{raInfo.achievements.filter((a: any) => a.date_earned).reduce((sum: number, a: any) => sum + (a.points || 0), 0)} / {raInfo.achievements.reduce((sum: number, a: any) => sum + (a.points || 0), 0)} pts</span>
                  </div>
                  {raInfo.achievements.map((a: any, i: number) => (
                    <div key={i} style={{ display: "flex", gap: 12, padding: "10px 0", borderBottom: "1px solid rgba(255,255,255,0.04)", alignItems: "center" }}>
                      <img src={`https://media.retroachievements.org/Badge/${a.badge_name}.png`} alt="" style={{ width: 42, height: 42, borderRadius: 8, opacity: a.date_earned ? 1 : 0.4 }} />
                      <div style={{ flex: 1 }}>
                        <div style={{ fontWeight: 600, fontSize: 14 }}>{a.title}</div>
                        <div style={{ fontSize: 12, opacity: 0.6, marginTop: 2 }}>{a.description}</div>
                      </div>
                      <span style={{ fontSize: 12, opacity: 0.5, marginRight: 8 }}>{a.points} pts</span>
                      {a.date_earned && <span style={{ color: "#4ade80", fontSize: 11, fontWeight: 600, padding: "3px 8px", background: "rgba(74,222,128,0.1)", borderRadius: 6 }}>{tr("overlay.unlocked")}</span>}
                    </div>
                  ))}
                </>
              ) : (
                <div style={{ opacity: 0.4, textAlign: "center", paddingTop: 60, fontSize: 14 }}>{tr("overlay.noAchievements")}</div>
              )}
            </div>
          )}
          {tab === "friends" && (
            <div>
              {friends.length === 0 ? (
                <div style={{ opacity: 0.4, textAlign: "center", paddingTop: 60, fontSize: 14 }}>{tr("overlay.noFriendsAdded")}</div>
              ) : (
                friends.map((f: any) => {
                  const presence = presences.find((p: any) => p.user_id === f.otherId);
                  const isOnline = presence && presence.status !== "offline" && (Date.now() - new Date(presence.updated_at).getTime()) < 120000;
                  const isPlaying = presence?.status === "playing";
                  return (
                    <div key={f.id} style={{ display: "flex", alignItems: "center", gap: 12, padding: "10px 0", borderBottom: "1px solid rgba(255,255,255,0.04)" }}>
                      <div style={{ width: 36, height: 36, borderRadius: "50%", background: "rgba(99,102,241,0.3)", display: "flex", alignItems: "center", justifyContent: "center", fontSize: 13, fontWeight: 600, position: "relative" }}>
                        {f.profile?.avatar_url ? <img src={f.profile.avatar_url} alt="" style={{ width: 36, height: 36, borderRadius: "50%", objectFit: "cover" }} /> : (f.profile?.username || "?").slice(0, 2).toUpperCase()}
                        <span style={{ position: "absolute", bottom: 0, right: 0, width: 10, height: 10, borderRadius: "50%", background: isPlaying ? "#a78bfa" : isOnline ? "#4ade80" : "#6b7280", border: "2px solid rgba(20,20,30,0.97)" }} />
                      </div>
                      <div style={{ flex: 1 }}>
                        <div style={{ fontWeight: 600, fontSize: 14 }}>{f.profile?.username || tr("overlay.anonymous")}</div>
                        <div style={{ fontSize: 12, opacity: 0.5 }}>{isPlaying ? tr("overlay.playing", { game: presence.current_game }) : isOnline ? tr("overlay.online") : tr("overlay.offline")}</div>
                      </div>
                      <button onClick={() => { setChatTarget({ id: f.otherId, username: f.profile?.username || tr("overlay.anonymous") }); setTab("chat"); }} style={{ padding: "5px 12px", borderRadius: 6, border: "none", background: "rgba(99,102,241,0.3)", color: "#fff", cursor: "pointer", fontSize: 12 }}>{tr("overlay.chat")}</button>
                    </div>
                  );
                })
              )}
            </div>
          )}
          {tab === "chat" && (
            <div style={{ display: "flex", flexDirection: "column", height: "100%" }}>
              {!chatTarget ? (
                <div>
                  <div style={{ opacity: 0.5, marginBottom: 12, fontSize: 13 }}>{tr("overlay.pickFriend")}</div>
                  {friends.map((f: any) => (
                    <button key={f.id} onClick={() => setChatTarget({ id: f.otherId, username: f.profile?.username || tr("overlay.anonymous") })} style={{ display: "block", width: "100%", padding: "10px 14px", marginBottom: 6, borderRadius: 8, border: "none", background: "rgba(255,255,255,0.05)", color: "#fff", cursor: "pointer", fontSize: 13, textAlign: "left" }}>
                      {f.profile?.username || tr("overlay.anonymous")}
                    </button>
                  ))}
                  {friends.length === 0 && <div style={{ opacity: 0.4, textAlign: "center", paddingTop: 40, fontSize: 14 }}>{tr("overlay.noFriends")}</div>}
                </div>
              ) : (
                <>
                  <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", marginBottom: 12 }}>
                    <span style={{ fontWeight: 600, fontSize: 14 }}>{chatTarget.username}</span>
                    <button onClick={() => setChatTarget(null)} style={{ background: "none", border: "none", color: "rgba(255,255,255,0.5)", cursor: "pointer", fontSize: 12 }}>{tr("overlay.back")}</button>
                  </div>
                  <div style={{ flex: 1, overflowY: "auto", marginBottom: 12, maxHeight: 220 }}>
                    {chatMessages.map((m: any, i: number) => (
                      <div key={i} style={{ marginBottom: 6, textAlign: m.sender_id === userId ? "right" : "left" }}>
                        <span style={{ display: "inline-block", padding: "6px 12px", borderRadius: 12, background: m.sender_id === userId ? "rgba(99,102,241,0.7)" : "rgba(255,255,255,0.08)", fontSize: 13, maxWidth: "70%" }}>
                          {m.content?.startsWith("[img]") && m.content.slice(5).replace(/\[\/img\]$/, "").startsWith("https://yizxrntlerzfniqkdvfg.supabase.co/storage/") ? <img src={m.content.slice(5).replace(/\[\/img\]$/, "")} alt="" style={{ maxWidth: "100%", borderRadius: 6 }} /> : m.content?.startsWith("[img]") ? <span style={{ color: "#aaa", fontStyle: "italic" }}>{tr("overlay.image")}</span> : m.content}
                        </span>
                      </div>
                    ))}
                    <div ref={chatEndRef} />
                  </div>
                  <div style={{ display: "flex", gap: 8 }}>
                    <input value={chatInput} onChange={e => setChatInput(e.target.value)} onKeyDown={e => { if (e.key === "Enter") sendMessage(); }} placeholder={tr("overlay.messagePlaceholder")} style={{ flex: 1, padding: "9px 14px", borderRadius: 8, border: "1px solid rgba(255,255,255,0.1)", background: "rgba(255,255,255,0.05)", color: "#fff", fontSize: 13, outline: "none" }} />
                    <button onClick={sendMessage} style={{ padding: "9px 18px", borderRadius: 8, border: "none", background: "rgba(99,102,241,0.85)", color: "#fff", cursor: "pointer", fontSize: 13, fontWeight: 500 }}>{tr("overlay.send")}</button>
                  </div>
                </>
              )}
            </div>
          )}
          {tab === "notes" && (
            <div style={{ display: "flex", flexDirection: "column", height: "100%", gap: 10 }}>
              <textarea value={notes} onChange={e => { setNotes(e.target.value); setNotesSaved(false); }} placeholder={tr("overlay.notesPlaceholder")} style={{ width: "100%", flex: 1, minHeight: 220, background: "rgba(255,255,255,0.04)", border: "1px solid rgba(255,255,255,0.08)", borderRadius: 8, padding: 14, color: "#fff", fontSize: 13, resize: "none", outline: "none", lineHeight: 1.6 }} />
              <div style={{ display: "flex", justifyContent: "flex-end", alignItems: "center", gap: 10 }}>
                {notesSaved && <span style={{ fontSize: 12, color: "#4ade80" }}>{tr("overlay.saved")}</span>}
                <button onClick={saveNotes} style={{ padding: "8px 20px", borderRadius: 8, border: "none", background: "rgba(99,102,241,0.85)", color: "#fff", cursor: "pointer", fontSize: 13, fontWeight: 500 }}>{tr("overlay.save")}</button>
              </div>
            </div>
          )}
        </div>
        <div style={{ padding: "10px 20px", borderTop: "1px solid rgba(255,255,255,0.06)", textAlign: "center", opacity: 0.35, fontSize: 11 }}>
          {tr("overlay.closeHint")}
        </div>
      </div>
    </div>
  );
}

/** The speedrun timer window only needs translations. */
function SpeedrunRoot() {
  const { t } = useTranslation();
  return <SpeedrunWindow t={t} />;
}

export default function App() {
  // If loaded as overlay window, render only the overlay UI
  if (window.location.search.includes("overlay=1")) {
    return <OverlayWindow />;
  }
  if (window.location.search.includes("speedrun=1")) {
    return <SpeedrunRoot />;
  }

  // Cover-search events go to a store outside React state (see boxartLogs.ts):
  // one arrives per cover, and App must not re-render for each of them.
  useEffect(() => {
    const unlisten = listen<BoxartLog>("boxart-log", (event) => pushBoxartLog(event.payload));
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  const { t, locale, setLocale } = useTranslation();
  /** t() for keys built at runtime: `fallback` when the key does not exist. */
  const tOr = useCallback((key: string, fallback: string) => { const v = t(key); return v === key ? fallback : v; }, [t]);
  const dateLocale = locale === "en" ? "en-GB" : "fr-FR";

  const [page, setPage] = useState<Page>("discover");
  // Each page shares the same scroll container: without a reset, opening a
  // page after scrolling a long one (Stats → Wrap) landed mid-page with the
  // title hidden.
  const mainContentRef = useRef<HTMLElement>(null);
  useEffect(() => {
    mainContentRef.current?.scrollTo({ top: 0 });
  }, [page]);
  const [catalog, setCatalog] = useState<EmulatorInfo[]>([]);
  const [installed, setInstalled] = useState<string[]>([]);
  const [roms, setRoms] = useState<RomFile[]>([]);
  // Playtime / profile
  const [playtime, setPlaytime] = useState<PlaytimeStore>({ games: {}, emulators: {}, collections: [] });
  const [profileStats, setProfileStats] = useState<ProfileStats | null>(null);
  const [achievements, setAchievements] = useState<AchievementItem[]>([]);
  const [achievementRank, setAchievementRank] = useState<AchievementRank>({ count: 0, total: 23, rank: "Bronze", icon: "🥉" });
  const [config, setConfig] = useState<AppConfig>({
    roms_directory: "",
    emulators_directory: "",
    covers_directory: "",
    bandwidth_limit_kbps: 0,
  });
  const [showOnboarding, setShowOnboarding] = useState(false);
  const [onboardingStep, setOnboardingStep] = useState(0);
  const [tourStep, setTourStep] = useState<number | null>(null);
  const [search, setSearch] = useState("");
  const [categoryFilter, setCategoryFilter] = useState<string | null>(null);
  const [consoleFilter, setConsoleFilter] = useState<string | null>(null);
  const [viewMode, setViewMode] = useState<"grid" | "list">("grid");
  const [sortBy, setSortBy] = useState<"name" | "playtime" | "rating" | "last_played" | "launches">("name");
  const [filterMode, setFilterMode] = useState<"all" | "favorites" | "unplayed" | "rated" | SmartPlaylist>("all");
  const [collectionFilter, setCollectionFilter] = useState<string | null>(null);
  const [showCollectionModal, setShowCollectionModal] = useState(false);
  const [theme, setThemeState] = useState<string>(() => localStorage.getItem("emuworld_theme") || DEFAULT_THEME);
  const [accentHue, setAccentHueState] = useState<number | null>(() => {
    const saved = localStorage.getItem("emuworld_accent_hue");
    return saved ? parseInt(saved) : null;
  });
  const setTheme = (t: string) => {
    setThemeState(t);
    localStorage.setItem("emuworld_theme", t);
    if (t === "default") document.documentElement.removeAttribute("data-theme");
    else document.documentElement.setAttribute("data-theme", t);
  };
  const setAccentHue = (hue: number | null) => {
    setAccentHueState(hue);
    if (hue === null) {
      localStorage.removeItem("emuworld_accent_hue");
      document.documentElement.removeAttribute("data-accent-hue");
      document.documentElement.style.removeProperty("--custom-hue");
    } else {
      localStorage.setItem("emuworld_accent_hue", String(hue));
      document.documentElement.setAttribute("data-accent-hue", "");
      document.documentElement.style.setProperty("--custom-hue", String(hue));
    }
  };
  useEffect(() => {
    if (theme !== "default") document.documentElement.setAttribute("data-theme", theme);
    if (accentHue !== null) {
      document.documentElement.setAttribute("data-accent-hue", "");
      document.documentElement.style.setProperty("--custom-hue", String(accentHue));
    }
  }, []);

  const [consoleColors, setConsoleColorsState] = useState(consoleColorsEnabled);
  const setConsoleColors = (on: boolean) => {
    setConsoleColorsState(on);
    try { localStorage.setItem(CONSOLE_COLORS_KEY, on ? "on" : "off"); } catch { /* storage unavailable */ }
  };

  const [bigPictureMode, setBigPictureMode] = useState(false);
  // Big Picture: Start moves the pad into the lobby panel, B brings it back to the games.
  const [bpLobbyFocus, setBpLobbyFocus] = useState(false);
  const bpLobbyFocusRef = useRef(bpLobbyFocus);
  bpLobbyFocusRef.current = bpLobbyFocus;
  const bigPictureModeRef = useRef(bigPictureMode);
  bigPictureModeRef.current = bigPictureMode;
  const [bpSelectedIndex, setBpSelectedIndex] = useState(0);
  const [bpConsoleFilter, setBpConsoleFilter] = useState<string | null>(null);

  // Console colours: the accent follows the console being browsed.
  const browsedConsole = bigPictureMode ? bpConsoleFilter : page === "library" ? consoleFilter : null;
  useEffect(() => {
    applyConsoleAccent(document.documentElement, consoleColors ? consoleHue(browsedConsole) : null);
  }, [browsedConsole, consoleColors]);
  useEffect(() => () => applyConsoleAccent(document.documentElement, null), []);
  const [newCollectionName, setNewCollectionName] = useState("");
  const [romContextMenu, setRomContextMenu] = useState<{ rom: RomFile; x: number; y: number } | null>(null);
  // Stable callbacks for the memoized game cards: handleLaunch / handleDeleteRom
  // are re-created on every render, so the cards get these wrappers instead.
  const launchRef = useRef<(rom: RomFile) => void>(() => {});
  const deleteRef = useRef<(rom: RomFile) => void>(() => {});
  const launchFromCard = useCallback((rom: RomFile) => launchRef.current(rom), []);
  const deleteFromCard = useCallback((rom: RomFile) => deleteRef.current(rom), []);
  const openRomMenu = useCallback((rom: RomFile, x: number, y: number) => setRomContextMenu({ rom, x, y }), []);
  const chooseCoverFromCard = useCallback((rom: RomFile) => setCoverPickerRom(rom), []);
  const [expandedLibraryCategories, setExpandedLibraryCategories] = useState<string[]>(["NINTENDO", "SONY", "SEGA", "MICROSOFT"]);
  const [installing, setInstalling] = useState<string[]>([]);
  const [installChoiceModal, setInstallChoiceModal] = useState<{ standalone: string; retroarch: string } | null>(null);
  const [emuUpdates, setEmuUpdates] = useState<any[]>([]);
  const [updatingAll, setUpdatingAll] = useState(false);
  const [romHealthChecking, setRomHealthChecking] = useState(false);
  const [activeLibraryFilter, setActiveLibraryFilter] = useState<string | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [sessionRecap, setSessionRecap] = useState<{
    gameName: string;
    console: string;
    sessionSeconds: number;
    totalSeconds: number;
    totalLaunches: number;
  } | null>(null);

  // ---- Launch splash ----
  const [launchSplash, setLaunchSplash] = useState<{ gameName: string; console: string } | null>(null);
  const [currentPlayingGame, setCurrentPlayingGame] = useState<{ name: string; console: string } | null>(null);
  const [saveStatesRom, setSaveStatesRom] = useState<RomFile | null>(null);
  const [modsRom, setModsRom] = useState<RomFile | null>(null);
  const [coverPickerRom, setCoverPickerRom] = useState<RomFile | null>(null);
  const [speedrunRom, setSpeedrunRom] = useState<RomFile | null>(null);
  const [screenshotGallery, setScreenshotGallery] = useState<{ gameName: string; console: string; entries: { path: string; data_url: string }[] } | null>(null);
  const [allScreenshots, setAllScreenshots] = useState<{ game_name: string; console: string; screenshots: { path: string; data_url: string }[] }[]>([]);
  const [showAllScreenshots, setShowAllScreenshots] = useState(false);
  const [screenshotLightbox, setScreenshotLightbox] = useState<string | null>(null);
  const currentPlayingGameRef = useRef(currentPlayingGame);
  currentPlayingGameRef.current = currentPlayingGame;

  // ---- App update state ----
  // `null` = not checked yet / no update, object = newer version available
  const [updateAvailable, setUpdateAvailable] = useState<{ version: string } | null>(null);
  const [updateStatus, setUpdateStatus] = useState<"idle" | "downloading" | "ready" | "error">("idle");
  const [updateProgress, setUpdateProgress] = useState<{ done: number; total: number | null }>({ done: 0, total: null });

  // ---- ROM Store state ----
  const [storeRoms, setStoreRoms] = useState<RomStoreEntry[]>([]);
  const [storeSearch, setStoreSearch] = useState("");
  const [debouncedStoreSearch, setDebouncedStoreSearch] = useState("");
  const [storeConsoleFilter, setStoreConsoleFilter] = useState<string | null>(null);
  const [storeConsoles, setStoreConsoles] = useState<string[]>([]);
  const [downloading, setDownloading] = useState<string[]>([]);
  const [downloaded, setDownloaded] = useState<string[]>([]);
  const [downloadProgress, setDownloadProgress] = useState<Record<string, DownloadStats>>({});
  const [downloadNames, setDownloadNames] = useState<Record<string, string>>({});
  const [isSearchingStore, setIsSearchingStore] = useState(false);

  // ---- RetroAchievements state ----
  const [raUsername, setRaUsername] = useState("");
  const [raApiKey, setRaApiKey] = useState("");
  const [raModalRom, setRaModalRom] = useState<RomFile | null>(null);
  const [raGameInfo, setRaGameInfo] = useState<RAGameInfo | null>(null);
  const [raLoading, setRaLoading] = useState(false);
  const [raCompletedGames, setRaCompletedGames] = useState<RACompletedGame[]>([]);
  const [raProfileLoading, setRaProfileLoading] = useState(false);
  const [raPassword, setRaPassword] = useState("");
  const [raLoginLoading, setRaLoginLoading] = useState(false);
  const [raToken, setRaToken] = useState("");
  const [raDownloadingCores, setRaDownloadingCores] = useState(false);

  // ---- Cloud Backup state ----
  const [b2KeyId, setB2KeyId] = useState("");
  const [b2AppKey, setB2AppKey] = useState("");
  const [b2BucketId, setB2BucketId] = useState("");
  const [b2BucketName, setB2BucketName] = useState("");
  const [localSaves, setLocalSaves] = useState<{ emulator: string; game_name: string; file_name: string; size: number; modified: string }[]>([]);
  const [cloudBackups, setCloudBackups] = useState<{ file_name: string; file_id: string; size: number; upload_timestamp: number }[]>([]);
  const [backupLoading, setBackupLoading] = useState(false);

  // ---- Leaderboard state ----
  interface LeaderboardEntry {
    user_id: string;
    username: string;
    avatar_url: string | null;
    week_seconds: number;
    week_games: number;
    total_seconds: number;
    total_launches: number;
  }
  const [leaderboard, setLeaderboard] = useState<LeaderboardEntry[]>([]);
  const [leaderboardLoading, setLeaderboardLoading] = useState(false);

  // ---- Friends system ----
  interface Friendship {
    id: string;
    requester_id: string;
    addressee_id: string;
    status: "pending" | "accepted" | "blocked";
    created_at: string;
    profile?: { username: string | null; avatar_url: string | null };
  }
  interface PresenceEntry {
    user_id: string;
    status: "online" | "playing" | "offline";
    current_game: string | null;
    current_console: string | null;
    updated_at: string;
  }
  const [friends, setFriends] = useState<Friendship[]>([]);
  const [pendingRequests, setPendingRequests] = useState<Friendship[]>([]);
  const [friendPresences, setFriendPresences] = useState<PresenceEntry[]>([]);
  const [friendSearch, setFriendSearch] = useState("");
  const [friendSearchResults, setFriendSearchResults] = useState<{ id: string; username: string; avatar_url: string | null }[]>([]);
  const [friendProfile, setFriendProfile] = useState<{
    id: string;
    username: string;
    avatar_url: string | null;
    totalSeconds: number;
    totalLaunches: number;
    gamesPlayed: number;
    topGames: { name: string; console: string; seconds: number }[];
    topConsoles: { name: string; seconds: number }[];
    achievements: number;
    showcase: Showcase | null;
  } | null>(null);
  const [compareData, setCompareData] = useState<{
    friend: { username: string; avatar_url: string | null; totalSeconds: number; totalLaunches: number; gamesPlayed: number; achievements: number; topGames: { name: string; console: string; seconds: number }[]; topConsoles: { name: string; seconds: number }[] };
    me: { username: string; avatar_url: string | null; totalSeconds: number; totalLaunches: number; gamesPlayed: number; achievements: number; topGames: { name: string; console: string; seconds: number }[]; topConsoles: { name: string; seconds: number }[] };
    commonGames: { name: string; console: string; mySeconds: number; friendSeconds: number }[];
  } | null>(null);
  const [friendsLoading, setFriendsLoading] = useState(false);
  const [activityFeed, setActivityFeed] = useState<{ id: string; user_id: string; event_type: string; game_name: string | null; console: string | null; details: string | null; created_at: string; username?: string; avatar_url?: string | null }[]>([]);

  // ---- Logs state ----
  const [appLogs, setAppLogs] = useState<string[]>([]);

  // ---- Chat state ----
  interface ChatMessage {
    id: string;
    sender_id: string;
    receiver_id: string;
    content: string;
    created_at: string;
    read_at: string | null;
  }
  const [chatOpen, setChatOpen] = useState<{ id: string; username: string; avatar_url: string | null } | null>(null);
  const [chatMessages, setChatMessages] = useState<ChatMessage[]>([]);
  const [chatInput, setChatInput] = useState("");
  const [chatLoading, setChatLoading] = useState(false);
  const [unreadCounts, setUnreadCounts] = useState<Record<string, number>>({});
  const chatEndRef = useRef<HTMLDivElement>(null);

  // ---- Dynamic background ----

  // ---- Store state ----
  const [storeMode, setStoreMode] = useState<"rgs" | "vimm">("vimm");

  // ---- Vimm's Lair state ----
  const [vimmConsoles, setVimmConsoles] = useState<VimmConsole[]>([]);
  const [selectedVimmConsole, setSelectedVimmConsole] = useState<VimmConsole | null>(null);
  const [selectedVimmManufacturer, setSelectedVimmManufacturer] = useState<string | null>(null);
  const [vimmGames, setVimmGames] = useState<VimmGame[]>([]);
  const [vimmLoading, setVimmLoading] = useState(false);
  const [vimmSearch, setVimmSearch] = useState("");
  const [rgsConstructeurs, setRgsConstructeurs] = useState<RgsConstructeur[]>([]);
  const [rgsConsoles, setRgsConsoles] = useState<RgsConsole[]>([]);
  const [rgsLiens, setRgsLiens] = useState<RgsLien[]>([]);
  const [rgsFolderFiles, setRgsFolderFiles] = useState<RgsFile[]>([]);
  const [rgsLoading, setRgsLoading] = useState(false);
  const [rgsSearchQuery, setRgsSearchQuery] = useState("");
  const [rgsSearchResults, setRgsSearchResults] = useState<RgsSearchResult[]>([]);
  const [isSearchingRgs, setIsSearchingRgs] = useState(false);
  const [selectedRgsLien, setSelectedRgsLien] = useState<RgsLien | null>(null);
  const [rgsFolderSearch, setRgsFolderSearch] = useState("");
  const [downloadQueue, setDownloadQueue] = useState<DownloadQueueItem[]>([]);
  const [showDownloadPanel, setShowDownloadPanel] = useState(false);
  const isProcessingRef = useRef(false);
  const [showBatchModal, setShowBatchModal] = useState(false);
  const [batchUrls, setBatchUrls] = useState("");
  const [batchConsole, setBatchConsole] = useState("");
  const [batchPassword, setBatchPassword] = useState("");
  const [linkCollections, setLinkCollections] = useState<{ name: string; console: string; password?: string; builtin?: boolean; links: { url: string; name: string }[]; resolving?: boolean }[]>(() => {
    const customs: any[] = (() => { try { return JSON.parse(localStorage.getItem("emuworld_collections") || "[]"); } catch { return []; } })();
    const builtinNamesCache: Record<string, Record<string, string>> = (() => { try { return JSON.parse(localStorage.getItem("emuworld_builtin_names") || "{}"); } catch { return {}; } })();
    const builtins = DEFAULT_COLLECTIONS.map(dc => ({
      name: dc.name,
      console: dc.console,
      builtin: true,
      links: dc.links.map(url => {
        const cached = builtinNamesCache[dc.name]?.[url];
        return { url, name: cached || url.split('?')[1] || url };
      }),
    }));
    return [...builtins, ...customs];
  });
  const [showLinkCollectionModal, setShowLinkCollectionModal] = useState(false);
  const [linkColName, setLinkColName] = useState("");
  const [linkColConsole, setLinkColConsole] = useState("");
  const [linkColPwd, setLinkColPwd] = useState("");
  const [linkColLinks, setLinkColLinks] = useState("");
  const [activeCollection, setActiveCollection] = useState<number | null>(null);
  const [collectionSearch, setCollectionSearch] = useState("");
  const [selectedConstructeur, setSelectedConstructeur] = useState<string | null>(null);
  const [selectedConstructeurName, setSelectedConstructeurName] = useState<string | null>(null);
  const [selectedRgsConsole, setSelectedRgsConsole] = useState<string | null>(null);
  const [selectedRgsConsoleName, setSelectedRgsConsoleName] = useState<string | null>(null);
  const [pendingImportConsole, setPendingImportConsole] = useState<string | null>(null);
  const changelogs = CHANGELOG;

  // ---- Gamepad / Controller state ----
  const [gamepadConfig, setGamepadConfig] = useState<GamepadConfig>({
    selectedIndex: 0,
    deadzone: 0.2,
    mappings: [...DEFAULT_GAMEPAD_MAPPINGS],
  });
  const [gamepadActive, setGamepadActive] = useState(false);
  const [gamepadName, setGamepadName] = useState("");
  const [focusIndex, setFocusIndex] = useState(0);
  const [remappingAction, setRemappingAction] = useState<string | null>(null);
  const [gamepadContextMenu, setGamepadContextMenu] = useState<{ type: "rom"; romPath: string; x: number; y: number } | { type: "emu"; emuId: string; x: number; y: number } | null>(null);
  const [gamepadKeyboard, setGamepadKeyboard] = useState<{ inputEl: HTMLInputElement; keyIdx: number } | null>(null);
  const [gamepadTick, setGamepadTick] = useState(0);
  const lastGamepadButtonsRef = useRef<boolean[]>([]);
  const gamepadActiveRef = useRef(false);
  const lastAxisRef = useRef<{ x: number; y: number }>({ x: 0, y: 0 });

  // Synchronize 'downloaded' state with locally scanned 'roms'
  useEffect(() => {
    if (roms.length === 0 && storeRoms.length === 0) return;

    // Efficiently identify which Store ROMs are present locally
    const downloadedIds = storeRoms
      .filter(sr => {
        // Standardize names for comparison
        const srNameLower = sr.name.toLowerCase();
        return roms.some(local => {
          const localNameLower = local.name.toLowerCase();
          const localPathLower = local.path.toLowerCase();
          const srFileLower = sr.file_name.toLowerCase();
          
          return localNameLower === srNameLower || 
                 (srFileLower && localPathLower.includes(srFileLower)) ||
                 (localNameLower.includes(srNameLower) && local.console === sr.console);
        });
      })
      .map(sr => sr.id);
    
    setDownloaded(downloadedIds);
  }, [roms, storeRoms]);

  // ---- Toast helpers ----
  // Date.now() alone collided when two toasts fired in the same millisecond
  // (common at startup): duplicate React keys, and the first timeout removed both.
  const toastSeqRef = useRef(0);
  const showToast = useCallback(
    (message: string, type: Toast["type"] = "info") => {
      const id = Date.now() * 1000 + (toastSeqRef.current++ % 1000);
      setToasts((prev) => [...prev, { id, message, type }]);
      setTimeout(() => setToasts((prev) => prev.filter((t) => t.id !== id)), 4000);
    },
    []
  );

  // Full-screen achievement celebrations, shown one at a time.
  const [celebrations, setCelebrations] = useState<CelebratedAchievement[]>([]);
  const [achievementAnimation, setAchievementAnimationState] = useState(achievementAnimationEnabled);
  const achievementAnimationRef = useRef(achievementAnimation);
  achievementAnimationRef.current = achievementAnimation;
  const setAchievementAnimation = useCallback((on: boolean) => {
    setAchievementAnimationState(on);
    try { localStorage.setItem(ACHIEVEMENT_ANIMATION_KEY, on ? "on" : "off"); } catch { /* storage unavailable */ }
  }, []);
  const closeSaveStates = useCallback(() => setSaveStatesRom(null), []);
  const closeMods = useCallback(() => setModsRom(null), []);
  const openModsEmulators = useCallback(() => { setModsRom(null); setPage("installed"); }, []);
  const closeCoverPicker = useCallback(() => setCoverPickerRom(null), []);
  const closeSpeedrun = useCallback(() => setSpeedrunRom(null), []);
  const dismissCelebration = useCallback(() => setCelebrations((q) => q.slice(1)), []);

  // Stable translator for event handlers, callbacks and listeners: it reads the
  // current locale through a ref, so it never has to be a dependency and a
  // language change never re-runs effects that call the backend. Render code
  // keeps using `t` directly.
  const tRef = useRef(t);
  tRef.current = t;
  const tl = useCallback(
    (key: string, params?: Record<string, string | number>) => tRef.current(key, params),
    []
  );

  // ---- AUTH STATE ----
  const [user, setUser] = useState<User | null>(null);
  const [profile, setProfile] = useState<Profile | null>(null);
  // Cache-buster for the avatar <img>. Only changes when the user uploads a
  // new avatar — otherwise the browser can cache the URL across renders and
  // we stop re-downloading the same file from Supabase every frame.
  const [avatarCacheKey, setAvatarCacheKey] = useState<string>("");
  const [authLoading, setAuthLoading] = useState(false);
  const [showLoginModal, setShowLoginModal] = useState(false);
  const [showEmailConfirmModal, setShowEmailConfirmModal] = useState(false);
  const [loginEmail, setLoginEmail] = useState("");
  const [loginPassword, setLoginPassword] = useState("");
  const [loginPseudo, setLoginPseudo] = useState("");
  const [isSignUp, setIsSignUp] = useState(false);
  const [showPassword, setShowPassword] = useState(false);
  // "Mot de passe oublié ?": the login window's view, and the window opened
  // when a reset link brings the player back (passwordReset.ts).
  const [loginView, setLoginView] = useState<"auth" | "forgot">("auth");
  const [showNewPassword, setShowNewPassword] = useState(false);
  useEffect(() => {
    if (!showLoginModal) setLoginView("auth");
  }, [showLoginModal]);
  const logPassword = (level: "INFO" | "WARN" | "ERROR", message: string) =>
    invoke("log_event", { level, message: `Mot de passe: ${message}` }).catch(() => {});
  const sendPasswordReset = async (email: string) => {
    logPassword("INFO", "demande de réinitialisation");
    const failure = await requestPasswordReset(supabase.auth, email, authCallbackUrl());
    if (failure) {
      logPassword("WARN", `e-mail non envoyé: ${failure}`);
      return authErrorMessage(failure, t);
    }
    logPassword("INFO", "e-mail de réinitialisation demandé");
    return null;
  };
  const saveRecoveredPassword = async (password: string) => {
    const failure = await saveNewPassword(supabase.auth, password);
    if (failure) {
      logPassword("WARN", `nouveau mot de passe refusé: ${failure}`);
      return authErrorMessage(failure, t);
    }
    logPassword("INFO", "nouveau mot de passe enregistré");
    showToast(t("toast.passwordChanged"), "success");
    return null;
  };
  const [authError, setAuthError] = useState<string | null>(null);
  
  // Account settings
  const [showAccountModal, setShowAccountModal] = useState(false);
  const [myShowcase, setMyShowcase] = useState<Showcase | null>(null);
  const [myShowcaseLoaded, setMyShowcaseLoaded] = useState(false);
  const [myShowcaseLoadError, setMyShowcaseLoadError] = useState(false);
  const [myShowcaseReload, setMyShowcaseReload] = useState(0);
  const [newPseudo, setNewPseudo] = useState("");
  const [isUpdatingProfile, setIsUpdatingProfile] = useState(false);

  // Announcements system
  const [announcement, setAnnouncement] = useState<{ id: string; title: string; message: string; type: string; link_url?: string; link_label?: string } | null>(null);

  // Fetch profile from Supabase
  const fetchProfile = useCallback(async (userId: string) => {
    try {
      const { data, error } = await supabase
        .from('profiles')
        .select('*')
        .eq('id', userId)
        .single();
      if (error) {
        console.error("[EmuWorld] Error fetching profile:", error.message);
        return;
      }
      if (data) setProfile(data);
    } catch (e) {
      console.error("[EmuWorld] Unexpected fetch error:", e);
    }
  }, []);

  // Check session. Realtime postgres_changes were removed — the login-modal
  // banner ("cannot add postgres_changes callbacks after subscribe()") came
  // from Strict Mode re-mounting the effect and trying to attach a second
  // listener to the same channel. We already call fetchProfile() manually
  // after every mutation (username, avatar, public toggle), so the
  // realtime subscription added no real value.
  useEffect(() => {
    supabase.auth.getSession().then(({ data: { session } }) => {
      if (session?.user) {
        setUser(session.user);
        fetchProfile(session.user.id);
      }
    });

    const { data: { subscription } } = supabase.auth.onAuthStateChange((event, session) => {
      console.log(`[Auth] onAuthStateChange: event=${event}, hasSession=${!!session}, user=${session?.user?.email ?? "none"}`);
      const currentUser = session?.user ?? null;
      setUser(currentUser);
      if (currentUser) {
        fetchProfile(currentUser.id);
        const provider = currentUser.app_metadata?.provider;
        if (provider === "discord") triggerHiddenAchievement("login_discord");
        if (provider === "google") triggerHiddenAchievement("login_google");
      } else {
        setProfile(null);
      }
    });

    return () => {
      subscription.unsubscribe();
    };
  }, [fetchProfile]);

  // The real app version (tauri.conf.json), for the titlebar and announcements.
  const [appVersion, setAppVersion] = useState<string | null>(null);
  useEffect(() => {
    getVersion().then(setAppVersion).catch(() => {});
  }, []);

  // Fetch announcements at startup
  useEffect(() => {
    if (!appVersion) return;
    const dismissed = localStorage.getItem("emuworld_dismissed_announcements") || "";
    supabase.from("announcements").select("*").eq("active", true).then(({ data }) => {
      if (!data || data.length === 0) return;
      const now = new Date().toISOString();
      const valid = data.filter((a: { id: string; expires_at?: string; min_version?: string; max_version?: string }) => {
        if (a.expires_at && a.expires_at < now) return false;
        if (!versionInRange(appVersion, a.min_version, a.max_version)) return false;
        if (dismissed.includes(a.id)) return false;
        return true;
      });
      if (valid.length > 0) setAnnouncement(valid[0]);
    });
  }, [appVersion]);

  // OAuth return (loopback server or emuworld:// deep link). A link that
  // started the app (e-mail link clicked while EmuWorld was closed) never
  // reaches the listener: it is read once with the deep-link plugin.
  const startLinkCheckedRef = useRef(false);
  useEffect(() => {
    const log = (level: "INFO" | "WARN" | "ERROR", message: string) =>
      invoke("log_event", { level, message: `OAuth: ${message}` }).catch(() => {});
    const handleCallback = async (url: string) => {
      const callback = parseAuthCallback(url);
      if (!callback) {
        log("WARN", "retour sans code ni erreur, ignoré");
        return;
      }
      if (callback.kind === "error") {
        log("WARN", `connexion refusée: ${callback.message}`);
        const message = authErrorMessage(callback.message, tl);
        showToast(tl('toast.authError', { error: message }), 'error');
        setAuthError(message);
        setAuthLoading(false);
        return;
      }
      try {
        const { data, error } = await supabase.auth.exchangeCodeForSession(callback.code);
        if (error) throw error;
        if (isRecoveryExchange(data)) {
          // A "Mot de passe oublié ?" link: signed in, now ask for the new password.
          log("INFO", "lien de réinitialisation du mot de passe reçu");
          setShowLoginModal(false);
          setAuthLoading(false);
          setShowNewPassword(true);
          return;
        }
        log("INFO", "session ouverte");
        showToast(tl('toast.connected'), 'success');
        setShowLoginModal(false);
        setAuthLoading(false);
      } catch (e: any) {
        log("ERROR", `échange du code impossible: ${e?.message ?? e}`);
        const message = authErrorMessage(e?.message ?? String(e), tl);
        showToast(tl('toast.authError', { error: message }), 'error');
        setAuthError(message);
        setAuthLoading(false);
      }
    };
    const unlistenPromise = listen<string>('oauth-callback', (event) => handleCallback(event.payload));
    if (!startLinkCheckedRef.current) {
      startLinkCheckedRef.current = true;
      getStartDeepLinks()
        .then((urls) => {
          const url = urls?.find((u) => u.startsWith("emuworld://"));
          if (url) {
            log("INFO", "lien emuworld:// reçu au démarrage");
            handleCallback(url);
          }
        })
        .catch(() => {});
    }

    return () => {
      unlistenPromise.then(fn => fn());
    };
  }, [showToast, tl]);

  // Update profile
  const handleUpdateProfile = async () => {
    if (!user || !newPseudo.trim()) return;
    setIsUpdatingProfile(true);
    try {
      const { error } = await supabase
        .from('profiles')
        .update({
          username: newPseudo.trim(),
          updated_at: new Date().toISOString()
        })
        .eq('id', user.id);

      if (error) throw error;
      await fetchProfile(user.id);
      showToast(t('toast.usernameUpdated'), 'success');
    } catch (e: any) {
      showToast(tl('toast.updateError', { error: e.message }), 'error');
    } finally {
      setIsUpdatingProfile(false);
    }
  };

  // Upload avatar
  const handleAvatarUpload = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file || !user) return;

    setIsUpdatingProfile(true);
    try {
      const fileExt = file.name.split('.').pop();
      const fileName = `${user.id}-${Math.random()}.${fileExt}`;
      const filePath = `${fileName}`;

      // 1. Upload to Storage. We set a 1-year cacheControl because the file is
      // named with a random suffix — it's immutable, so browsers and CDN can
      // hold onto it indefinitely and we stop paying egress on every view.
      const { error: uploadError } = await supabase.storage
        .from('avatars')
        .upload(filePath, file, { cacheControl: '31536000', upsert: false });

      if (uploadError) throw uploadError;

      // 2. Get Public URL
      const { data } = supabase.storage
        .from('avatars')
        .getPublicUrl(filePath);

      // 3. Upsert Profile
      const { error: updateError } = await supabase
        .from('profiles')
        .upsert({ 
          id: user.id, 
          avatar_url: data.publicUrl,
          updated_at: new Date().toISOString()
        });

      if (updateError) throw updateError;

      // Only bump the cache key on actual upload, so the <img> fetches the new
      // file exactly once and the browser can cache subsequent renders.
      setAvatarCacheKey(Date.now().toString());
      await fetchProfile(user.id);
      showToast(tl('toast.avatarUpdated'), 'success');
      triggerHiddenAchievement("change_avatar");
    } catch (e: any) {
      console.error("[EmuWorld] Avatar upload error:", e);
      showToast(tl('toast.uploadError', { error: e.message }), 'error');
    } finally {
      setIsUpdatingProfile(false);
    }
  };

  // Social login: the browser comes back to the app's loopback server
  // (http://127.0.0.1:<port>/callback) with a PKCE code — no web page involved.
  const handleSocialLogin = async (provider: Provider) => {
    setAuthLoading(true);
    setAuthError(null);
    try {
      const port = await invoke<number>("start_oauth_server");
      const redirectUrl = oauthRedirectUrl(port);
      invoke("log_event", { level: "INFO", message: `OAuth: connexion ${provider} via ${redirectUrl}` }).catch(() => {});

      const { data, error } = await supabase.auth.signInWithOAuth({
        provider,
        options: {
          redirectTo: redirectUrl,
          skipBrowserRedirect: true,
        },
      });
      if (error) throw error;
      if (data.url) {
        await openUrl(data.url);
      }
      // Poll for session arrival (fallback if deep-link/localhost fails)
      let attempts = 0;
      const pollInterval = setInterval(async () => {
        attempts++;
        if (attempts > 60) { // 120s max
          clearInterval(pollInterval);
          setAuthLoading(false);
          return;
        }
        const { data: sessionData } = await supabase.auth.getSession();
        if (sessionData.session) {
          clearInterval(pollInterval);
          setAuthLoading(false);
          setShowLoginModal(false);
          showToast(tl('toast.connected'), 'success');
        }
      }, 2000);
    } catch (e: any) {
      setAuthError(e.message);
      setAuthLoading(false);
    }
  };

  const handleLogout = async () => {
    try {
      await supabase.auth.signOut();
      setUser(null);
      setProfile(null);
      showToast(tl('toast.signedOut'), 'info');
    } catch (e: any) {
      showToast(tl('toast.logoutError', { error: e.message }), 'error');
    }
  };

  // Email login/signup
  const handleEmailAuth = async () => {
    setAuthLoading(true);
    setAuthError(null);
    try {
      if (isSignUp) {
        if (loginPseudo.length < 3) {
          setAuthError(t("auth.usernameTooShort"));
          setAuthLoading(false);
          return;
        }
        const { data, error } = await supabase.auth.signUp({
          email: loginEmail,
          password: loginPassword,
          options: {
            emailRedirectTo: authCallbackUrl(),
          },
        });
        if (error) throw error;
        // Insert profile with pseudo
        if (data.user) {
          await supabase.from('profiles').upsert({
            id: data.user.id,
            username: loginPseudo,
            updated_at: new Date().toISOString(),
          });
          setProfile({ id: data.user.id, username: loginPseudo, public_profile: false, avatar_url: null } as any);
          setUser(data.user);
          setShowLoginModal(false);
          showToast(t('toast.connected'), 'success');
        }
      } else {
        const { error } = await supabase.auth.signInWithPassword({
          email: loginEmail,
          password: loginPassword,
        });
        if (error) throw error;
        showToast(tl('toast.welcomeBack'), 'success');
      }
      setShowLoginModal(false);
    } catch (e: any) {
      setAuthError(authErrorMessage(e?.message || String(e), t));
    } finally {
      setAuthLoading(false);
    }
  };

  // ---- Data loading ----

  /** The "Interface prête" log line is written once per launch. */
  const uiReadyLoggedRef = useRef(false);
  const loadData = useCallback(async () => {
    try {
      const [cat, inst, cfg] = await Promise.all([
        invoke<EmulatorInfo[]>("get_emulator_catalog"),
        invoke<string[]>("get_installed_emulators"),
        invoke<AppConfig>("get_config"),
      ]);
      setCatalog(cat);
      setInstalled(inst);
      setConfig(cfg);

      let found: RomFile[] = [];
      if (cfg.roms_directory) {
        try {
          found = await invoke<RomFile[]>("scan_roms", {
            directory: cfg.roms_directory,
          });
          setRoms(found);
        } catch (err) {
          // ROMs dir might not exist yet
          invoke("log_event", { level: "WARN", message: `Scan des ROMs impossible: ${String(err)}` }).catch(() => {});
        }
      }
      // Once per launch: what the interface starts with (next to the Rust header).
      if (!uiReadyLoggedRef.current) {
        uiReadyLoggedRef.current = true;
        const consoles = new Set(found.map((r) => r.console)).size;
        invoke("log_event", {
          level: "INFO",
          message: `Interface prête: langue ${localStorage.getItem("emuworld-locale") ?? "auto"}, thème ${localStorage.getItem("emuworld_theme") ?? "par défaut"}, fenêtre ${window.innerWidth}×${window.innerHeight}, ${found.length} jeu(x) sur ${consoles} console(s), ${inst.length} émulateur(s) installé(s)`,
        }).catch(() => {});
      }
    } catch (err) {
      console.error("Failed to load data:", err);
      invoke("log_event", { level: "ERROR", message: `Chargement initial échoué: ${String(err)}` }).catch(() => {});
    }
  }, []);

  useEffect(() => {
    loadData().then(() => {
      if (!localStorage.getItem("emuworld_onboarding_done")) {
        setShowOnboarding(true);
      }
    });
  }, [loadData]);


  // ROM directory watcher — auto-detect new files
  useEffect(() => {
    invoke("watch_roms_directory").catch(() => {});
  }, []);

  // Listener kept separate from the watcher start above so a language change
  // (new `t`) re-subscribes the listener without starting a second watcher.
  useEffect(() => {
    const unlisten = listen<string[]>("roms-detected", (event) => {
      const names = event.payload;
      if (names.length > 0) {
        showToast(
          names.length === 1
            ? t("library.romDetected", { name: names[0] })
            : t("library.romsDetected", { count: names.length }),
          "info"
        );
        loadData();
      }
    });
    return () => { unlisten.then(f => f()); };
  }, [loadData, showToast, t]);

  // Global screenshot events (from Ctrl+F12 global shortcut registered in Rust)
  useEffect(() => {
    const u1 = listen<string>("screenshot-taken", () => {
      showToast(tl("toast.screenshotSaved"), "success");
    });
    const u2 = listen<string>("screenshot-error", (event) => {
      if (event.payload === "no_game_running") {
        showToast(tl("toast.screenshotNoGame"), "info");
      } else {
        showToast(tl("toast.screenshotFailed"), "error");
      }
    });
    return () => { u1.then(f => f()); u2.then(f => f()); };
  }, [showToast]);

  // Overlay is now a separate window created by the Rust keyboard hook

  // Global keyboard shortcuts
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      // Ctrl+Shift+L → relaunch last played game
      if (e.ctrlKey && e.shiftKey && e.key === "L") {
        e.preventDefault();
        const allGames = Object.values(playtime.games || {});
        const lastGame = allGames
          .filter(g => g.last_played)
          .sort((a, b) => (b.last_played || "").localeCompare(a.last_played || ""))[0];
        if (lastGame) {
          const rom = roms.find(r => r.console === lastGame.console && r.name === lastGame.name);
          if (rom) handleLaunch(rom);
        }
      }
      // Ctrl+K → focus search bar
      if (e.ctrlKey && e.key === "k") {
        e.preventDefault();
        const input = document.querySelector<HTMLInputElement>(".search-bar input");
        if (input) input.focus();
      }
      // Ctrl+F12 → screenshot (fallback when app is focused; global shortcut handles background)
      if (e.ctrlKey && e.key === "F12") {
        e.preventDefault();
      }
      // F11 → toggle big picture / fullscreen
      if (e.key === "F11") {
        e.preventDefault();
        if (bigPictureModeRef.current) {
          setBigPictureMode(false);
          const win = getCurrentWindow();
          win.setFullscreen(false).then(() => setIsFullscreen(false)).catch(() => {});
        } else {
          setBigPictureMode(true);
          const win = getCurrentWindow();
          win.setFullscreen(true).then(() => setIsFullscreen(true)).catch(() => {});
        }
      }
      // Escape → exit big picture
      if (e.key === "Escape" && bigPictureModeRef.current) {
        e.preventDefault();
        setBigPictureMode(false);
        const win = getCurrentWindow();
        win.setFullscreen(false).then(() => setIsFullscreen(false)).catch(() => {});
      }
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [playtime, roms]);

  // ---- Load B2 config ----
  useEffect(() => {
    invoke<{ key_id: string; app_key: string; bucket_id: string; bucket_name: string }>("get_b2_config").then(cfg => {
      setB2KeyId(cfg.key_id || "");
      setB2AppKey(cfg.app_key || "");
      setB2BucketId(cfg.bucket_id || "");
      setB2BucketName(cfg.bucket_name || "");
    }).catch(() => {});
  }, []);

  // ---- Load RA credentials ----
  useEffect(() => {
    invoke<{ username: string; api_key: string; token: string }>("get_ra_credentials").then(creds => {
      setRaUsername(creds.username || "");
      setRaApiKey(creds.api_key || "");
      setRaToken(creds.token || "");
    }).catch(() => {});
  }, []);

  const handleSaveRaCredentials = useCallback(async () => {
    try {
      await invoke("save_ra_credentials", { username: raUsername, apiKey: raApiKey });
      showToast(tl("toast.raSaved"), "success");
    } catch (e: any) {
      showToast(tl("toast.saveFailed", { error: String(e) }), "error");
    }
  }, [raUsername, raApiKey, showToast]);

  const handleOpenRaModal = useCallback(async (rom: RomFile) => {
    setRaModalRom(rom);
    setRaGameInfo(null);
    setRaLoading(true);
    try {
      const info = await invoke<RAGameInfo>("get_ra_game_progress", { gameName: rom.name, console: rom.console });
      setRaGameInfo(info);
    } catch (e: any) {
      showToast(tl("toast.raError", { error: String(e) }), "error");
      setRaModalRom(null);
    } finally {
      setRaLoading(false);
    }
  }, [showToast]);

  const handleRaLogin = useCallback(async () => {
    if (!raUsername || !raPassword) return;
    setRaLoginLoading(true);
    try {
      const token = await invoke<string>("ra_login", { username: raUsername, password: raPassword });
      setRaToken(token);
      setRaPassword("");
      showToast(tl("toast.raConnected"), "success");
    } catch (e: any) {
      showToast(tl("toast.raLoginError", { error: String(e) }), "error");
    } finally {
      setRaLoginLoading(false);
    }
  }, [raUsername, raPassword, showToast]);

  const handleConfigureRaEmulators = useCallback(async () => {
    try {
      const configured = await invoke<string[]>("configure_ra_emulators");
      showToast(tl("toast.raConfigured", { emulators: configured.join(", ") }), "success");
    } catch (e: any) {
      showToast(`${e}`, "error");
    }
  }, [showToast]);

  const handleDownloadRaCores = useCallback(async () => {
    setRaDownloadingCores(true);
    try {
      const cores = await invoke<string[]>("download_ra_cores");
      showToast(tl("toast.coresInstalled", { cores: cores.join(", ") }), "success");
    } catch (e: any) {
      showToast(`${e}`, "error");
    } finally {
      setRaDownloadingCores(false);
    }
  }, [showToast]);

  // ---- Leaderboard handler ----
  const loadLeaderboard = useCallback(async () => {
    setLeaderboardLoading(true);
    try {
      // Get all public profiles
      const { data: profiles } = await supabase
        .from("profiles")
        .select("id, username, avatar_url")
        .eq("public_profile", true);
      if (!profiles || profiles.length === 0) { setLeaderboard([]); return; }

      // Get all playtime_games rows for these users
      const userIds = profiles.map(p => p.id);
      const { data: games } = await supabase
        .from("playtime_games")
        .select("user_id, seconds, launches, last_played")
        .in("user_id", userIds);

      const now = Date.now();
      const weekAgo = now - 7 * 24 * 60 * 60 * 1000;

      const entries: LeaderboardEntry[] = profiles.map(p => {
        const userGames = (games || []).filter(g => g.user_id === p.id);
        const weekGames = userGames.filter(g => g.last_played && new Date(g.last_played).getTime() > weekAgo);
        const weekSeconds = weekGames.reduce((s, g) => s + (g.seconds || 0), 0);
        const weekGamesCount = weekGames.length;
        const totalSeconds = userGames.reduce((s, g) => s + (g.seconds || 0), 0);
        const totalLaunches = userGames.reduce((s, g) => s + (g.launches || 0), 0);
        return {
          user_id: p.id,
          username: p.username || "Anonymous",
          avatar_url: p.avatar_url,
          week_seconds: weekSeconds,
          week_games: weekGamesCount,
          total_seconds: totalSeconds,
          total_launches: totalLaunches,
        };
      });

      entries.sort((a, b) => b.week_seconds - a.week_seconds);
      setLeaderboard(entries);
    } catch (err) {
      console.error("[Leaderboard]", err);
    } finally {
      setLeaderboardLoading(false);
    }
  }, []);

  // Accepted friends a save state can be sent to.
  const shareFriends = useMemo(
    () => (user ? friends.map(f => ({
      id: f.requester_id === user.id ? f.addressee_id : f.requester_id,
      username: f.profile?.username || "?",
    })) : []),
    [friends, user]
  );

  // ---- Friends handlers ----
  const loadFriends = useCallback(async () => {
    if (!user) return;
    setFriendsLoading(true);
    try {
      // Get all friendships involving this user
      const { data } = await supabase
        .from("friendships")
        .select("*")
        .or(`requester_id.eq.${user.id},addressee_id.eq.${user.id}`);

      if (!data) { setFriends([]); setPendingRequests([]); return; }

      // Collect all friend user IDs to fetch profiles
      const friendIds = data.map(f => f.requester_id === user.id ? f.addressee_id : f.requester_id);
      const { data: profiles } = await supabase
        .from("profiles")
        .select("id, username, avatar_url")
        .in("id", friendIds);

      const profileMap = new Map((profiles || []).map(p => [p.id, p]));

      const enriched: Friendship[] = data.map(f => {
        const otherId = f.requester_id === user.id ? f.addressee_id : f.requester_id;
        return { ...f, profile: profileMap.get(otherId) || { username: null, avatar_url: null } };
      });

      setFriends(enriched.filter(f => f.status === "accepted"));
      setPendingRequests(enriched.filter(f => f.status === "pending"));

      // Load presence for accepted friends
      const acceptedIds = enriched.filter(f => f.status === "accepted").map(f =>
        f.requester_id === user.id ? f.addressee_id : f.requester_id
      );
      if (acceptedIds.length > 0) {
        const { data: presences } = await supabase
          .from("presence")
          .select("*")
          .in("user_id", acceptedIds);
        setFriendPresences(presences || []);
      }
    } catch (err) {
      console.error("[Friends]", err);
    } finally {
      setFriendsLoading(false);
    }
  }, [user]);

  const postActivity = useCallback(async (eventType: string, gameName?: string, consoleName?: string, details?: string) => {
    if (!user) return;
    if (eventType === "game_started" && gameName) {
      const { data: existing } = await supabase
        .from("activity_feed")
        .select("id")
        .eq("user_id", user.id)
        .eq("event_type", "game_started")
        .eq("game_name", gameName)
        .limit(1);
      if (existing && existing.length > 0) return;
    }
    await supabase.from("activity_feed").insert({
      user_id: user.id,
      event_type: eventType,
      game_name: gameName || null,
      console: consoleName || null,
      details: details || null,
    }).then(() => {});
  }, [user]);

  const loadActivityFeed = useCallback(async () => {
    if (!user || friends.length === 0) { setActivityFeed([]); return; }
    const friendIds = friends.map(f => f.requester_id === user.id ? f.addressee_id : f.requester_id);
    const allIds = [user.id, ...friendIds];
    const { data } = await supabase
      .from("activity_feed")
      .select("*")
      .in("user_id", allIds)
      .order("created_at", { ascending: false })
      .limit(50);
    if (!data) { setActivityFeed([]); return; }
    const userIds = [...new Set(data.map(a => a.user_id))];
    const { data: profiles } = await supabase.from("profiles").select("id, username, avatar_url").in("id", userIds);
    const profileMap = new Map((profiles || []).map(p => [p.id, p]));
    setActivityFeed(data.map(a => ({ ...a, username: profileMap.get(a.user_id)?.username || t("friendsUi.anonymous"), avatar_url: profileMap.get(a.user_id)?.avatar_url })));
  }, [user, friends]);

  const searchFriends = useCallback(async (query: string) => {
    if (!user || query.trim().length < 2) { setFriendSearchResults([]); return; }
    const { data } = await supabase
      .from("profiles")
      .select("id, username, avatar_url")
      .ilike("username", `%${query}%`)
      .neq("id", user.id)
      .limit(10);
    setFriendSearchResults(data || []);
  }, [user]);

  const sendFriendRequest = useCallback(async (addresseeId: string) => {
    if (!user) return;
    const { error } = await supabase.from("friendships").insert({
      requester_id: user.id,
      addressee_id: addresseeId,
      status: "pending",
    });
    if (error) {
      if (error.code === "23505") showToast(tl("toast.friendRequestAlreadySent"), "info");
      else showToast(tl("toast.error", { error: error.message }), "error");
    } else {
      showToast(tl("toast.friendRequestSent"), "success");
      loadFriends();
    }
  }, [user, showToast, loadFriends]);

  const acceptFriendRequest = useCallback(async (friendshipId: string) => {
    await supabase.from("friendships").update({ status: "accepted" }).eq("id", friendshipId);
    showToast(tl("toast.friendRequestAccepted"), "success");
    loadFriends();
  }, [showToast, loadFriends]);

  const declineFriendRequest = useCallback(async (friendshipId: string) => {
    await supabase.from("friendships").delete().eq("id", friendshipId);
    showToast(tl("toast.friendRequestDeclined"), "info");
    loadFriends();
  }, [showToast, loadFriends]);

  const removeFriend = useCallback(async (friendshipId: string) => {
    await supabase.from("friendships").delete().eq("id", friendshipId);
    showToast(t("toast.friendRemoved"), "info");
    loadFriends();
  }, [showToast, loadFriends]);

  // Update own presence
  const viewFriendProfile = useCallback(async (friendId: string, username: string, avatar_url: string | null) => {
    try {
      // Fetch their playtime games, achievements count and showcase together
      const [{ data: games }, { count: achievementCount }, showcase] = await Promise.all([
        supabase
          .from("playtime_games")
          .select("name, console, seconds, launches")
          .eq("user_id", friendId),
        supabase
          .from("user_achievements")
          .select("*", { count: "exact", head: true })
          .eq("user_id", friendId),
        loadShowcase(friendId),
      ]);

      const allGames = games || [];
      const totalSeconds = allGames.reduce((s, g) => s + (g.seconds || 0), 0);
      const totalLaunches = allGames.reduce((s, g) => s + (g.launches || 0), 0);
      const gamesPlayed = allGames.filter(g => g.seconds > 0 || g.launches > 0).length;

      const topGames = [...allGames]
        .sort((a, b) => (b.seconds || 0) - (a.seconds || 0))
        .slice(0, 5)
        .map(g => ({ name: g.name, console: g.console, seconds: g.seconds || 0 }));

      const consoleMap: Record<string, number> = {};
      allGames.forEach(g => { consoleMap[g.console] = (consoleMap[g.console] || 0) + (g.seconds || 0); });
      const topConsoles = Object.entries(consoleMap)
        .sort((a, b) => b[1] - a[1])
        .slice(0, 5)
        .map(([name, seconds]) => ({ name, seconds }));

      setFriendProfile({
        id: friendId,
        username,
        avatar_url,
        totalSeconds,
        totalLaunches,
        gamesPlayed,
        topGames,
        topConsoles,
        achievements: achievementCount || 0,
        showcase,
      });
    } catch (err) {
      console.error("[FriendProfile]", err);
    }
  }, []);

  const compareWithFriend = useCallback(async (friendId: string, friendUsername: string, friendAvatarUrl: string | null) => {
    if (!user) return;
    try {
      const { data: friendGames } = await supabase
        .from("playtime_games")
        .select("name, console, seconds, launches")
        .eq("user_id", friendId);
      const { count: friendAchievements } = await supabase
        .from("user_achievements")
        .select("*", { count: "exact", head: true })
        .eq("user_id", friendId);

      const fGames = friendGames || [];
      const fTotal = fGames.reduce((s, g) => s + (g.seconds || 0), 0);
      const fLaunches = fGames.reduce((s, g) => s + (g.launches || 0), 0);
      const fPlayed = fGames.filter(g => g.seconds > 0).length;
      const fTopGames = [...fGames].sort((a, b) => (b.seconds || 0) - (a.seconds || 0)).slice(0, 5).map(g => ({ name: g.name, console: g.console, seconds: g.seconds || 0 }));
      const fConsoleMap: Record<string, number> = {};
      fGames.forEach(g => { fConsoleMap[g.console] = (fConsoleMap[g.console] || 0) + (g.seconds || 0); });
      const fTopConsoles = Object.entries(fConsoleMap).sort((a, b) => b[1] - a[1]).slice(0, 5).map(([name, seconds]) => ({ name, seconds }));

      const myGames = Object.entries(playtime.games).map(([key, entry]) => {
        const sep = key.indexOf("::");
        return { name: sep >= 0 ? key.slice(sep + 2) : key, console: sep >= 0 ? key.slice(0, sep) : entry.console, seconds: entry.seconds, launches: entry.launches };
      });
      const myTotal = myGames.reduce((s, g) => s + g.seconds, 0);
      const myLaunches = myGames.reduce((s, g) => s + g.launches, 0);
      const myPlayed = myGames.filter(g => g.seconds > 0).length;
      const myTopGames = [...myGames].sort((a, b) => b.seconds - a.seconds).slice(0, 5).map(g => ({ name: g.name, console: g.console, seconds: g.seconds }));
      const myConsoleMap: Record<string, number> = {};
      myGames.forEach(g => { myConsoleMap[g.console] = (myConsoleMap[g.console] || 0) + g.seconds; });
      const myTopConsoles = Object.entries(myConsoleMap).sort((a, b) => b[1] - a[1]).slice(0, 5).map(([name, seconds]) => ({ name, seconds }));

      const fGameMap = new Map(fGames.map(g => [`${g.console}::${g.name}`, g.seconds || 0]));
      const commonGames = myGames
        .filter(g => fGameMap.has(`${g.console}::${g.name}`) && (g.seconds > 0 || (fGameMap.get(`${g.console}::${g.name}`) || 0) > 0))
        .map(g => ({ name: g.name, console: g.console, mySeconds: g.seconds, friendSeconds: fGameMap.get(`${g.console}::${g.name}`) || 0 }))
        .sort((a, b) => (b.mySeconds + b.friendSeconds) - (a.mySeconds + a.friendSeconds))
        .slice(0, 10);

      setCompareData({
        friend: { username: friendUsername, avatar_url: friendAvatarUrl, totalSeconds: fTotal, totalLaunches: fLaunches, gamesPlayed: fPlayed, achievements: friendAchievements || 0, topGames: fTopGames, topConsoles: fTopConsoles },
        me: { username: profile?.username || "Moi", avatar_url: profile?.avatar_url || null, totalSeconds: myTotal, totalLaunches: myLaunches, gamesPlayed: myPlayed, achievements: achievements.filter(a => a.unlocked).length, topGames: myTopGames, topConsoles: myTopConsoles },
        commonGames,
      });
    } catch (err) {
      console.error("[Compare]", err);
    }
  }, [user, playtime, profile, achievements]);

  // ---- Chat handlers ----
  const loadChatMessages = useCallback(async (friendId: string) => {
    if (!user) return;
    setChatLoading(true);
    const { data } = await supabase
      .from("messages")
      .select("*")
      .or(`and(sender_id.eq.${user.id},receiver_id.eq.${friendId}),and(sender_id.eq.${friendId},receiver_id.eq.${user.id})`)
      .order("created_at", { ascending: true })
      .limit(100);
    setChatMessages(data || []);
    setChatLoading(false);
    // Mark unread as read
    await supabase
      .from("messages")
      .update({ read_at: new Date().toISOString() })
      .eq("sender_id", friendId)
      .eq("receiver_id", user.id)
      .is("read_at", null);
    setUnreadCounts(prev => ({ ...prev, [friendId]: 0 }));
    setTimeout(() => chatEndRef.current?.scrollIntoView({ behavior: "smooth" }), 100);
  }, [user]);

  const openChat = useCallback((friendId: string, username: string, avatar_url: string | null) => {
    setChatOpen({ id: friendId, username, avatar_url });
    loadChatMessages(friendId);
  }, [loadChatMessages]);

  const sendMessage = useCallback(async () => {
    if (!user || !chatOpen || !chatInput.trim()) return;
    const content = chatInput.trim();
    if (content.length > 2000) { showToast(t("chat.tooLong"), "error"); return; }
    setChatInput("");
    const { data } = await supabase.from("messages").insert({
      sender_id: user.id,
      receiver_id: chatOpen.id,
      content,
    }).select().single();
    if (data) {
      setChatMessages(prev => [...prev, data]);
      setTimeout(() => chatEndRef.current?.scrollIntoView({ behavior: "smooth" }), 50);
    }
  }, [user, chatOpen, chatInput]);

  const compressImage = (file: File, maxWidth = 800, quality = 0.7): Promise<Blob> => {
    return new Promise((resolve) => {
      const img = new Image();
      img.onload = () => {
        const canvas = document.createElement("canvas");
        const scale = Math.min(1, maxWidth / img.width);
        canvas.width = img.width * scale;
        canvas.height = img.height * scale;
        const ctx = canvas.getContext("2d")!;
        ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
        canvas.toBlob((blob) => resolve(blob!), "image/jpeg", quality);
      };
      img.src = URL.createObjectURL(file);
    });
  };

  const sendChatImage = useCallback(async (file: File) => {
    if (!user || !chatOpen) return;
    if (file.size > 10 * 1024 * 1024) { showToast(tl("toast.imageTooLarge"), "error"); return; }
    const compressed = await compressImage(file);
    const path = `chat/${user.id}/${Date.now()}.jpg`;
    const { error: uploadErr } = await supabase.storage.from("chat-images").upload(path, compressed, { contentType: "image/jpeg" });
    if (uploadErr) { showToast(tl("toast.imageUploadFailed"), "error"); return; }
    const { data: urlData } = supabase.storage.from("chat-images").getPublicUrl(path);
    const imageUrl = urlData.publicUrl;
    const { data } = await supabase.from("messages").insert({
      sender_id: user.id,
      receiver_id: chatOpen.id,
      content: `[img]${imageUrl}`,
    }).select().single();
    if (data) {
      setChatMessages(prev => [...prev, data]);
      setTimeout(() => chatEndRef.current?.scrollIntoView({ behavior: "smooth" }), 50);
    }
  }, [user, chatOpen, showToast]);

  const loadUnreadCounts = useCallback(async () => {
    if (!user) return;
    const { data } = await supabase
      .from("messages")
      .select("sender_id")
      .eq("receiver_id", user.id)
      .is("read_at", null);
    if (data) {
      const counts: Record<string, number> = {};
      data.forEach(m => { counts[m.sender_id] = (counts[m.sender_id] || 0) + 1; });
      setUnreadCounts(counts);
    }
  }, [user]);

  // Load unread counts when friends load
  useEffect(() => { if (user) loadUnreadCounts(); }, [user, loadUnreadCounts]);

  // Realtime chat subscription
  useEffect(() => {
    if (!user) return;
    const channel = supabase
      .channel("chat-realtime")
      .on("postgres_changes", {
        event: "INSERT",
        schema: "public",
        table: "messages",
        filter: `receiver_id=eq.${user.id}`,
      }, (payload) => {
        const msg = payload.new as ChatMessage;
        // If chat is open with this sender, add message and mark read
        if (chatOpen && msg.sender_id === chatOpen.id) {
          setChatMessages(prev => [...prev, msg]);
          setTimeout(() => chatEndRef.current?.scrollIntoView({ behavior: "smooth" }), 50);
          supabase.from("messages").update({ read_at: new Date().toISOString() }).eq("id", msg.id).then();
        } else {
          // Increment unread count
          setUnreadCounts(prev => ({ ...prev, [msg.sender_id]: (prev[msg.sender_id] || 0) + 1 }));
        }
      })
      .subscribe();
    return () => { supabase.removeChannel(channel); };
  }, [user, chatOpen]);

  const updatePresence = useCallback(async (status: "online" | "playing" | "offline", game?: string, console_name?: string) => {
    if (!user) return;
    await supabase.from("presence").upsert({
      user_id: user.id,
      status,
      current_game: game || null,
      current_console: console_name || null,
    });
  }, [user]);

  // Set online when logged in, offline on unmount
  useEffect(() => {
    if (user) {
      updatePresence("online");
      const interval = setInterval(() => updatePresence("online"), 60000);
      return () => { clearInterval(interval); updatePresence("offline"); };
    }
  }, [user, updatePresence]);

  // Handle app closing event from Tauri (force-close safety)
  useEffect(() => {
    if (!user) return;
    const unlistenPromise = listen("app-closing", () => { updatePresence("offline"); });
    return () => { unlistenPromise.then(fn => fn()); };
  }, [user, updatePresence]);

  // Load friends on login
  useEffect(() => { if (user) loadFriends(); }, [user, loadFriends]);
  useEffect(() => { loadActivityFeed(); }, [loadActivityFeed]);

  // Realtime subscription for friend requests
  useEffect(() => {
    if (!user) return;
    const channel = supabase
      .channel("friendships-realtime")
      .on("postgres_changes", { event: "*", schema: "public", table: "friendships", filter: `addressee_id=eq.${user.id}` }, () => {
        loadFriends();
      })
      .on("postgres_changes", { event: "*", schema: "public", table: "presence" }, (payload) => {
        setFriendPresences(prev => {
          const updated = payload.new as PresenceEntry;
          const without = prev.filter(p => p.user_id !== updated.user_id);
          return [...without, updated];
        });
      })
      .subscribe();
    return () => { supabase.removeChannel(channel); };
  }, [user, loadFriends]);

  // ---- Cloud Backup handlers ----
  const handleSaveB2Config = useCallback(async () => {
    try {
      await invoke("save_b2_config", { keyId: b2KeyId, appKey: b2AppKey, bucketId: b2BucketId, bucketName: b2BucketName });
      showToast(tl("toast.b2Saved"), "success");
      const saves = await invoke<typeof localSaves>("scan_local_saves");
      setLocalSaves(saves);
    } catch (e: any) {
      showToast(`${e}`, "error");
    }
  }, [b2KeyId, b2AppKey, b2BucketId, b2BucketName, showToast]);

  const handleBackupToCloud = useCallback(async () => {
    setBackupLoading(true);
    try {
      const result = await invoke<string>("backup_saves_to_cloud");
      showToast(result, "success");
    } catch (e: any) {
      showToast(tl("toast.backupFailed", { error: String(e) }), "error");
    } finally {
      setBackupLoading(false);
    }
  }, [showToast]);

  const handleListCloudBackups = useCallback(async () => {
    setBackupLoading(true);
    try {
      const files = await invoke<typeof cloudBackups>("list_cloud_backups");
      setCloudBackups(files);
    } catch (e: any) {
      showToast(`${e}`, "error");
    } finally {
      setBackupLoading(false);
    }
  }, [showToast]);

  const handleRestoreBackup = useCallback(async (fileId: string) => {
    setBackupLoading(true);
    try {
      const result = await invoke<string>("restore_cloud_backup", { fileId });
      showToast(result, "success");
    } catch (e: any) {
      showToast(tl("toast.restoreFailed", { error: String(e) }), "error");
    } finally {
      setBackupLoading(false);
    }
  }, [showToast]);

  const handleDeleteBackup = useCallback(async (fileId: string, fileName: string) => {
    setBackupLoading(true);
    try {
      await invoke<string>("delete_cloud_backup", { fileId, fileName });
      setCloudBackups(prev => prev.filter(b => b.file_id !== fileId));
      showToast(tl("toast.backupDeleted"), "success");
    } catch (e: any) {
      showToast(tl("toast.deleteFailed", { error: String(e) }), "error");
    } finally {
      setBackupLoading(false);
    }
  }, [showToast]);

  const handleLoadRaProfile = useCallback(async () => {
    setRaProfileLoading(true);
    try {
      const games = await invoke<RACompletedGame[]>("get_ra_completed_games");
      setRaCompletedGames(games);
    } catch (e: any) {
      showToast(tl("toast.raError", { error: String(e) }), "error");
    } finally {
      setRaProfileLoading(false);
    }
  }, [showToast]);

  const handleOpenRaFromCompleted = useCallback(async (game: RACompletedGame) => {
    setRaGameInfo(null);
    setRaModalRom({ name: game.title, path: "", console: game.console_name, extension: "", size: 0 });
    setRaLoading(true);
    try {
      const info = await invoke<RAGameInfo>("get_ra_game_progress", { gameName: game.title, console: game.console_name });
      setRaGameInfo(info);
    } catch (e: any) {
      showToast(tl("toast.raError", { error: String(e) }), "error");
      setRaModalRom(null);
    } finally {
      setRaLoading(false);
    }
  }, [showToast]);

  // ---- Playtime / profile stats ----
  const loadPlaytime = useCallback(async () => {
    try {
      const [pt, stats] = await Promise.all([
        invoke<PlaytimeStore>("get_playtime"),
        invoke<ProfileStats>("get_profile_stats"),
      ]);
      setPlaytime(pt);
      setProfileStats(stats);
    } catch (err) {
      console.error("Failed to load playtime:", err);
    }
  }, []);

  useEffect(() => { loadPlaytime(); }, [loadPlaytime]);

  const loadAchievements = useCallback(async () => {
    try {
      const [items, rank] = await Promise.all([
        invoke<AchievementItem[]>("get_achievements"),
        invoke<AchievementRank>("get_achievement_rank"),
      ]);
      setAchievements(items);
      setAchievementRank(rank);
    } catch (err) {
      console.error("Failed to load achievements:", err);
    }
  }, []);

  useEffect(() => { loadAchievements(); }, [loadAchievements]);

  // Own profile showcase: loaded each time the account modal opens.
  useEffect(() => {
    if (!showAccountModal || !user) { setMyShowcaseLoaded(false); setMyShowcaseLoadError(false); return; }
    let cancelled = false;
    setMyShowcaseLoadError(false);
    loadShowcaseResult(user.id).then((r) => {
      if (cancelled) return;
      if (r.ok) {
        setMyShowcase(r.showcase);
        setMyShowcaseLoaded(true);
      } else {
        // Never open the editor on a failed load: saving would overwrite the real showcase with blanks.
        setMyShowcaseLoaded(false);
        setMyShowcaseLoadError(true);
        invoke("log_event", { level: "WARN", message: `Profil: chargement de la personnalisation échoué: ${r.error}` }).catch(() => {});
      }
    });
    return () => { cancelled = true; };
  }, [showAccountModal, user?.id, myShowcaseReload]);

  const showcaseGames = useMemo(() => {
    const seen = new Set<string>();
    const out: { console: string; name: string }[] = [];
    for (const r of roms) {
      const key = `${r.console}\u0001${r.name}`;
      if (!seen.has(key)) { seen.add(key); out.push({ console: r.console, name: r.name }); }
    }
    out.sort((a, b) => a.name.localeCompare(b.name));
    return out;
  }, [roms]);

  const syncAchievementToCloud = useCallback(async (achievement: AchievementItem) => {
    if (!user) return;
    try {
      await supabase.from("user_achievements").upsert({
        user_id: user.id,
        achievement_id: achievement.id,
        unlocked_at: achievement.unlocked_at,
      }, { onConflict: "user_id,achievement_id" });
    } catch (err) {
      console.error("Achievement cloud sync failed:", err);
    }
  }, [user]);

  const syncAllAchievementsToCloud = useCallback(async () => {
    if (!user) return;
    const unlocked = achievements.filter(a => a.unlocked && a.unlocked_at);
    if (unlocked.length === 0) return;
    try {
      const rows = unlocked.map(a => ({
        user_id: user.id,
        achievement_id: a.id,
        unlocked_at: a.unlocked_at,
      }));
      await supabase.from("user_achievements").upsert(rows, { onConflict: "user_id,achievement_id" });
    } catch (err) {
      console.error("Bulk achievement sync failed:", err);
    }
  }, [user, achievements]);

  useEffect(() => {
    if (user && achievements.length > 0) {
      syncAllAchievementsToCloud();
    }
  }, [user, achievements.length, syncAllAchievementsToCloud]);

  const triggerHiddenAchievement = useCallback(async (id: string) => {
    try {
      const result = await invoke<AchievementItem | null>("unlock_achievement", { id });
      if (result) {
        if (achievementAnimationRef.current) setCelebrations((q) => [...q, result]);
        else showToast(tl("toast.secretAchievementUnlocked", { icon: result.icon, name: result.name }), "success");
        await loadAchievements();
        syncAchievementToCloud(result);
      }
    } catch (err) {
      console.error("Hidden achievement unlock failed:", err);
    }
  }, [showToast, loadAchievements, syncAchievementToCloud]);

  const checkAchievements = useCallback(async () => {
    try {
      const libraryCount = roms.length;
      const emulatorsInstalled = installed.length;
      const hasDownloaded = roms.length > 0;
      const newlyUnlocked = await invoke<AchievementItem[]>("check_achievements", {
        libraryCount,
        emulatorsInstalled,
        hasDownloaded,
      });
      if (newlyUnlocked.length > 0) {
        if (achievementAnimationRef.current) setCelebrations((q) => [...q, ...newlyUnlocked]);
        for (const a of newlyUnlocked) {
          if (!achievementAnimationRef.current) showToast(tl("toast.achievementUnlocked", { icon: a.icon, name: a.name }), "success");
          postActivity("achievement_unlocked", undefined, undefined, `${a.icon} ${a.name}`);
          syncAchievementToCloud(a);
        }
        await loadAchievements();
      }
    } catch (err) {
      console.error("Achievement check failed:", err);
    }
  }, [roms.length, installed.length, showToast, loadAchievements, syncAchievementToCloud]);

  useEffect(() => { checkAchievements(); }, [checkAchievements]);

  // Load gamepad config from localStorage
  useEffect(() => {
    const saved = localStorage.getItem("emuworld_gamepad_config");
    if (saved) {
      try { setGamepadConfig(JSON.parse(saved)); } catch { /* ignore */ }
    }
  }, []);

  // Save gamepad config on change
  useEffect(() => {
    localStorage.setItem("emuworld_gamepad_config", JSON.stringify(gamepadConfig));
  }, [gamepadConfig]);

  // === Gamepad via Rust (gilrs) — receives state via Tauri event ===
  const gamepadConfigRef = useRef(gamepadConfig);
  gamepadConfigRef.current = gamepadConfig;
  const remappingActionRef = useRef(remappingAction);
  remappingActionRef.current = remappingAction;
  const pageRef = useRef(page);
  pageRef.current = page;
  // LB / RB open a tab like a click (navigateTo is defined further down).
  const navigateToRef = useRef<(p: Page) => void>(setPage);
  /** Select opens Big Picture (enterBigPicture is defined further down). */
  const enterBigPictureRef = useRef<() => void>(() => {});
  /** LB/RB moved along the tabs: keep the pad on the tabs on the new page. */
  const padOnTabsRef = useRef(false);
  const gamepadContextMenuRef = useRef(gamepadContextMenu);
  gamepadContextMenuRef.current = gamepadContextMenu;
  const bpSelectedIndexRef = useRef(bpSelectedIndex);
  const coverPickerRomRef = useRef(coverPickerRom);
  coverPickerRomRef.current = coverPickerRom;
  // The gamepad listener is registered once: read the library through a ref.
  const romsRef = useRef(roms);
  romsRef.current = roms;
  bpSelectedIndexRef.current = bpSelectedIndex;
  const bpConsoleFilterRef = useRef(bpConsoleFilter);
  bpConsoleFilterRef.current = bpConsoleFilter;
  const gamepadKeyboardRef = useRef(gamepadKeyboard);
  gamepadKeyboardRef.current = gamepadKeyboard;
  const remapReadyRef = useRef(false);
  const VIRTUAL_KB_KEYS = [
    "a","b","c","d","e","f","g","h","i","j",
    "k","l","m","n","o","p","q","r","s","t",
    "u","v","w","x","y","z","0","1","2","3",
    "4","5","6","7","8","9"," ","⌫","OK",
  ];
  const VIRTUAL_KB_COLS = 10;
  const gamepadStateRef = useRef<{ buttons: boolean[]; axes: number[] }>({ buttons: [], axes: [] });

  // The mouse pointer leaves the screen while the pad drives the app, and
  // comes back when the mouse is used (padCursor.ts).
  useEffect(() => {
    const stopWatchingMouse = showCursorOnMouseUse();
    const unlisten = listen<{ connected: boolean; buttons: boolean[]; axes: number[] }>("gamepad-state", (event) => {
      if (event.payload.connected && padIsUsed(event.payload.buttons, event.payload.axes)) hideCursorForPad();
    });
    return () => {
      stopWatchingMouse();
      unlisten.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    let navCooldown = 0;

    const unlisten = listen<{ connected: boolean; name: string; buttons: boolean[]; axes: number[] }>("gamepad-state", (event) => {
      const { connected, name, buttons, axes } = event.payload;

      // Connection state
      if (connected && !gamepadActiveRef.current) {
        gamepadActiveRef.current = true;
        setGamepadActive(true);
        setGamepadName(name);
      } else if (!connected && gamepadActiveRef.current) {
        gamepadActiveRef.current = false;
        setGamepadActive(false);
        setGamepadName("");
        lastGamepadButtonsRef.current = [];
        gamepadStateRef.current = { buttons: [], axes: [] };
        return;
      }
      if (!connected) return;

      // Store raw state for live display
      gamepadStateRef.current = { buttons, axes };
      if (pageRef.current === "controller") {
        setGamepadTick(t => t + 1);
      }

      // Don't process navigation when a game is running (emulator handles input)
      if (currentPlayingGameRef.current) {
        lastGamepadButtonsRef.current = [...buttons];
        return;
      }

      const config = gamepadConfigRef.current;
      const prev = lastGamepadButtonsRef.current;
      const justPressed = buttons.map((pressed, i) => pressed && !(prev[i] ?? false));

      // Remap mode — wait for all buttons released first, then capture next press
      if (remappingActionRef.current) {
        const anyPressed = buttons.some(b => b);
        if (!remapReadyRef.current) {
          if (!anyPressed) remapReadyRef.current = true;
        } else {
          for (let i = 0; i < buttons.length; i++) {
            if (justPressed[i]) {
              const action = remappingActionRef.current;
              setGamepadConfig(c => ({
                ...c,
                mappings: c.mappings.map(m =>
                  m.action === action ? { ...m, buttonIndex: i, label: `Button ${i}` } : m
                ),
              }));
              setRemappingAction(null);
              remapReadyRef.current = false;
              break;
            }
          }
        }
        lastGamepadButtonsRef.current = [...buttons];
        return;
      }

      // Navigation actions
      const getAction = (action: string) => {
        const mapping = config.mappings.find(m => m.action === action);
        return mapping ? justPressed[mapping.buttonIndex] ?? false : false;
      };

      // D-pad (rising edge from buttons 12-15)
      const dpadUp = justPressed[12] ?? false;
      const dpadDown = justPressed[13] ?? false;
      const dpadLeft = justPressed[14] ?? false;
      const dpadRight = justPressed[15] ?? false;

      // Stick navigation with cooldown
      const stickX = Math.abs(axes[0] ?? 0) > config.deadzone ? axes[0] : 0;
      const stickY = Math.abs(axes[1] ?? 0) > config.deadzone ? axes[1] : 0;

      let stickMoveDown = false, stickMoveUp = false, stickMoveRight = false, stickMoveLeft = false;
      if (navCooldown <= 0) {
        if (stickY > 0.4) { stickMoveDown = true; navCooldown = 8; }
        else if (stickY < -0.4) { stickMoveUp = true; navCooldown = 8; }
        if (stickX > 0.4) { stickMoveRight = true; navCooldown = 8; }
        else if (stickX < -0.4) { stickMoveLeft = true; navCooldown = 8; }
      } else if (Math.abs(stickX) > 0.4 || Math.abs(stickY) > 0.4) {
        navCooldown--;
      } else {
        navCooldown = 0;
      }

      const moveDown = dpadDown || stickMoveDown;
      const moveUp = dpadUp || stickMoveUp;
      const moveRight = dpadRight || stickMoveRight;
      const moveLeft = dpadLeft || stickMoveLeft;

      // Virtual keyboard navigation
      if (gamepadKeyboardRef.current) {
        const kb = gamepadKeyboardRef.current;
        let keyIdx = kb.keyIdx;
        const cols = VIRTUAL_KB_COLS;
        if (moveRight) keyIdx = Math.min(keyIdx + 1, VIRTUAL_KB_KEYS.length - 1);
        if (moveLeft) keyIdx = Math.max(keyIdx - 1, 0);
        if (moveDown) keyIdx = Math.min(keyIdx + cols, VIRTUAL_KB_KEYS.length - 1);
        if (moveUp) keyIdx = Math.max(keyIdx - cols, 0);
        if (keyIdx !== kb.keyIdx) {
          setGamepadKeyboard({ ...kb, keyIdx });
        }
        // A = type key
        if (getAction("confirm")) {
          const key = VIRTUAL_KB_KEYS[keyIdx];
          if (key === "⌫") {
            const nativeInputValueSetter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value')!.set!;
            nativeInputValueSetter.call(kb.inputEl, kb.inputEl.value.slice(0, -1));
            kb.inputEl.dispatchEvent(new Event('input', { bubbles: true }));
          } else if (key === "OK") {
            setGamepadKeyboard(null);
          } else {
            const nativeInputValueSetter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value')!.set!;
            nativeInputValueSetter.call(kb.inputEl, kb.inputEl.value + key);
            kb.inputEl.dispatchEvent(new Event('input', { bubbles: true }));
          }
        }
        // X = backspace shortcut
        if (justPressed[2]) {
          const nativeInputValueSetter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value')!.set!;
          nativeInputValueSetter.call(kb.inputEl, kb.inputEl.value.slice(0, -1));
          kb.inputEl.dispatchEvent(new Event('input', { bubbles: true }));
        }
        // B = close keyboard
        if (getAction("back")) {
          setGamepadKeyboard(null);
        }
        lastGamepadButtonsRef.current = [...buttons];
        return;
      }

      // If context menu is open, navigate within it + handle A/B
      if (gamepadContextMenuRef.current) {
        if (moveDown || moveUp) {
          const menuBtns = document.querySelectorAll<HTMLElement>(".gamepad-context-menu__btn");
          if (menuBtns.length > 0) {
            const currentIdx = Array.from(menuBtns).findIndex(b => b.classList.contains("gamepad-ctx-focused"));
            let newIdx = currentIdx;
            if (moveDown) newIdx = Math.min(currentIdx + 1, menuBtns.length - 1);
            if (moveUp) newIdx = Math.max(currentIdx - 1, 0);
            menuBtns.forEach(b => b.classList.remove("gamepad-ctx-focused"));
            menuBtns[newIdx]?.classList.add("gamepad-ctx-focused");
          }
        }
        // A = confirm selection in menu
        if (getAction("confirm")) {
          const focusedBtn = document.querySelector<HTMLElement>(".gamepad-context-menu__btn.gamepad-ctx-focused");
          if (focusedBtn) focusedBtn.click();
          else {
            const firstBtn = document.querySelector<HTMLElement>(".gamepad-context-menu__btn");
            if (firstBtn) firstBtn.click();
          }
        }
        // B = close menu
        if (getAction("back")) {
          setGamepadContextMenu(null);
        }
        lastGamepadButtonsRef.current = [...buttons];
        return;
      }

      // Cover picker open (library or Big Picture): move between its items by
      // position, A picks, B closes.
      if (coverPickerRomRef.current) {
        const dir: Direction | null = moveDown ? "down" : moveUp ? "up" : moveLeft ? "left" : moveRight ? "right" : null;
        const items = Array.from(document.querySelectorAll<HTMLElement>(".cover-picker .gamepad-nav-item"));
        const current = items.findIndex(el => el.classList.contains("gamepad-focused"));
        if (dir && items.length > 0) {
          // First press: the first cover (or "From a file…"), not the close
          // button nor the source tabs (one move up from there).
          const firstCover = items.findIndex(el => el.classList.contains("cover-picker__cover"));
          const start = firstCover >= 0 ? firstCover : Math.max(0, items.findIndex(el => !el.closest(".screenshot-gallery__header") && !el.closest(".cover-picker__sources")));
          const next = current < 0
            ? start
            : spatialNext(items.map(el => { const r = el.getBoundingClientRect(); return { left: r.left, top: r.top, width: r.width, height: r.height }; }), current, dir);
          items.forEach(el => el.classList.remove("gamepad-focused"));
          items[next]?.classList.add("gamepad-focused");
          items[next]?.scrollIntoView({ block: "nearest", behavior: "smooth" });
        }
        if (getAction("confirm")) items[current]?.click();
        if (getAction("back")) setCoverPickerRom(null);
        lastGamepadButtonsRef.current = [...buttons];
        return;
      }

      // A dialog is open (profile, sign-in, notes, a friend's profile…): the
      // pad moves inside it only, A clicks, B closes it.
      const dialog = topDialog();
      if (dialog) {
        const items = dialogNavItems(dialog);
        const current = items.findIndex(el => el.classList.contains("gamepad-focused"));
        const dir: Direction | null = moveDown ? "down" : moveUp ? "up" : moveLeft ? "left" : moveRight ? "right" : null;
        const onSlider = items[current] instanceof HTMLInputElement && (items[current] as HTMLInputElement).type === "range";
        if (onSlider && (dir === "left" || dir === "right")) {
          nudgeRange(items[current] as HTMLInputElement, dir === "right" ? 1 : -1);
        } else if (dir && items.length > 0) {
          const next = current < 0 ? 0 : moveFocus(items.map(boxOf), current, dir);
          items.forEach(el => el.classList.remove("gamepad-focused"));
          items[next]?.classList.add("gamepad-focused");
          items[next]?.scrollIntoView({ block: "nearest", behavior: "smooth" });
        }
        if (getAction("confirm") && current >= 0) {
          const el = items[current];
          if (el instanceof HTMLInputElement && el.type !== "checkbox" && el.type !== "range") setGamepadKeyboard({ inputEl: el, keyIdx: 0 });
          else if (el instanceof HTMLSelectElement || el instanceof HTMLTextAreaElement) el.focus();
          else el.click();
        }
        if (getAction("back")) {
          // Its close button, else a click on the backdrop (closes every one of them).
          const close = dialog.querySelector<HTMLElement>("[class*='__close'], [class*='-close']");
          (close ?? dialog).click();
        }
        lastGamepadButtonsRef.current = [...buttons];
        return;
      }

      // Big Picture mode navigation
      if (bigPictureModeRef.current) {
        // The games grid, without the lobby panel (it has its own focus, below).
        const bpGridItems = () => Array.from(document.querySelectorAll<HTMLElement>(".big-picture .gamepad-nav-item")).filter(el => !el.closest(".bp-lobby"));
        const lobbyItems = Array.from(document.querySelectorAll<HTMLElement>(".big-picture .bp-lobby button:not(:disabled), .big-picture .bp-lobby input"));
        // Start = into the lobby panel (invitations or current lobby).
        if (getAction("settings") && lobbyItems.length > 0 && !bpLobbyFocusRef.current) {
          setBpLobbyFocus(true);
          lobbyItems.forEach(el => el.classList.remove("gamepad-focused"));
          lobbyItems[0].classList.add("gamepad-focused");
          lobbyItems[0].scrollIntoView({ block: "nearest", behavior: "smooth" });
          lastGamepadButtonsRef.current = [...buttons];
          return;
        }
        if (bpLobbyFocusRef.current) {
          const current = lobbyItems.findIndex(el => el.classList.contains("gamepad-focused"));
          const dir: Direction | null = moveDown ? "down" : moveUp ? "up" : moveLeft ? "left" : moveRight ? "right" : null;
          if (lobbyItems.length === 0 || getAction("back")) {
            // Lobby gone, or B: back to the games.
            lobbyItems.forEach(el => el.classList.remove("gamepad-focused"));
            setBpLobbyFocus(false);
          } else if (dir) {
            const next = current < 0 ? 0 : spatialNext(lobbyItems.map(el => { const r = el.getBoundingClientRect(); return { left: r.left, top: r.top, width: r.width, height: r.height }; }), current, dir);
            lobbyItems.forEach(el => el.classList.remove("gamepad-focused"));
            lobbyItems[next]?.classList.add("gamepad-focused");
            lobbyItems[next]?.scrollIntoView({ block: "nearest", behavior: "smooth" });
          } else if (getAction("confirm") && current >= 0) {
            const el = lobbyItems[current];
            if (el instanceof HTMLInputElement) el.focus(); else el.click();
          }
          lastGamepadButtonsRef.current = [...buttons];
          return;
        }
        if (moveDown || moveUp || moveRight || moveLeft) {
          const items = bpGridItems();
          if (items.length > 0) {
            // The item on screen in that direction (the back button is above the grid).
            const dir: Direction = moveDown ? "down" : moveUp ? "up" : moveLeft ? "left" : "right";
            const idx = Math.max(0, moveFocus(items.map(boxOf), Math.min(bpSelectedIndexRef.current, items.length - 1), dir));
            setBpSelectedIndex(idx);
            items.forEach(el => el.classList.remove("gamepad-focused"));
            items[idx]?.classList.add("gamepad-focused");
            items[idx]?.scrollIntoView({ block: "nearest", behavior: "smooth" });
          }
        }
        if (getAction("confirm")) {
          bpGridItems()[bpSelectedIndexRef.current]?.click();
        }
        if (getAction("back")) {
          if (bpConsoleFilterRef.current) { setBpConsoleFilter(null); setBpSelectedIndex(0); }
          else setBigPictureMode(false);
        }
        const focusedRom = () => {
          const romPath = bpGridItems()[bpSelectedIndexRef.current]?.getAttribute("data-rom-path");
          return romPath ? romsRef.current.find(r => r.path === romPath) : undefined;
        };
        // X = choose the focused game's cover
        if (getAction("details")) {
          const rom = focusedRom();
          if (rom) setCoverPickerRom(rom);
        }
        // Y = create a lobby for the focused game
        if (getAction("favorite")) {
          const rom = focusedRom();
          if (rom) handleCreateLobbyRef.current(rom);
        }
        lastGamepadButtonsRef.current = [...buttons];
        return;
      }

      const focusedSlider = document.querySelector<HTMLElement>(".main-content .gamepad-focused");
      if ((moveLeft || moveRight) && focusedSlider instanceof HTMLInputElement && focusedSlider.type === "range") {
        // Left / right change the slider the pad is on; up / down leave it.
        nudgeRange(focusedSlider, moveRight ? 1 : -1);
      } else if (moveDown || moveUp || moveRight || moveLeft) {
        // Two zones: the top bar (sections, account, tabs) and the page. The
        // pad goes to the item on screen in that direction (grids: up/down).
        const sidebarItems = document.querySelectorAll<HTMLElement>(TOP_NAV_SEL);
        const contentItems = document.querySelectorAll<HTMLElement>(CONTENT_NAV_SEL);
        const allItems = [...sidebarItems, ...contentItems];
        const dir: Direction = moveDown ? "down" : moveUp ? "up" : moveLeft ? "left" : "right";

        if (allItems.length > 0) {
          let idx = focusIndexRef.current;
          if (idx < sidebarItems.length) {
            const top = [...sidebarItems];
            const current = top[idx];
            const activeTab = top.findIndex(el => el.classList.contains("v3-tabs__item") && el.classList.contains("active"));
            const activeSection = top.findIndex(el => el.classList.contains("v3-dock__item") && el.classList.contains("active"));
            // Sections ↔ tabs: through the open ones.
            const boxes = top.map(boxOf);
            let next = dir === "up" && current?.classList.contains("v3-tabs__item") && activeSection >= 0 ? activeSection
              : dir === "down" && idx === activeSection && activeTab >= 0 ? activeTab
              // With a layout, only what is on screen that way (no page-order
              // fallback: right of the profile is not the first tab).
              : boxes.some(b => b.width > 0) ? spatialNext(boxes, idx, dir) : moveFocus(boxes, idx, dir);
            // The row of sections, Big Picture and the profile loops: left of
            // Accueil is the profile, right of the profile is Accueil.
            if (next === idx && (dir === "left" || dir === "right") && !current?.classList.contains("v3-tabs__item")) {
              const row = top.map((el, i) => i).filter(i => !top[i].classList.contains("v3-tabs__item"));
              if (row.length > 1) next = dir === "left" && idx === row[0] ? row[row.length - 1] : dir === "right" && idx === row[row.length - 1] ? row[0] : idx;
            }
            if (next !== idx) idx = next;
            else if (dir === "down" && contentItems.length > 0) {
              // Below the bar: the page's item nearest to it (else its first one).
              const boxes = contentNavBoxes(contentItems);
              const below = spatialNext([boxOf(current), ...boxes], 0, "down") - 1;
              idx = sidebarItems.length + (below >= 0 ? below : Math.max(0, boxes.findIndex(b => b.width > 0 || b.height > 0)));
            }
          } else {
            const contentIdx = Math.min(idx - sidebarItems.length, contentItems.length - 1);
            const next = moveFocus(contentNavBoxes(contentItems), contentIdx, dir);
            if (next === contentIdx && dir === "up") {
              // Top of the page → back to the top bar (the open tab, else the open section)
              const top = [...sidebarItems];
              const back = Math.max(0, top.findIndex(el => el.classList.contains("v3-tabs__item") && el.classList.contains("active")), top.findIndex(el => el.classList.contains("v3-dock__item") && el.classList.contains("active")));
              focusIndexRef.current = back;
              setFocusIndex(back);
              lastGamepadButtonsRef.current = [...buttons];
              return;
            }
            idx = sidebarItems.length + next;
          }

          idx = Math.max(0, Math.min(idx, allItems.length - 1));
          focusIndexRef.current = idx;
          setFocusIndex(idx);
        }
      }

      // A = confirm / open context menu on game or emu cards
      if (getAction("confirm")) {
        if (gamepadContextMenuRef.current) {
          // If context menu open, click focused button inside it
          const menuBtns = document.querySelectorAll<HTMLElement>(".gamepad-context-menu__btn");
          const focusedBtn = document.querySelector<HTMLElement>(".gamepad-context-menu__btn.gamepad-ctx-focused");
          if (focusedBtn) focusedBtn.click();
          else if (menuBtns[0]) menuBtns[0].click();
        } else {
          const el = document.querySelector<HTMLElement>(".gamepad-focused");
          if (el) {
            // Game card → open context menu
            const romPath = el.getAttribute("data-rom-path");
            if (romPath && el.classList.contains("game-card")) {
              const rect = el.getBoundingClientRect();
              setGamepadContextMenu({ type: "rom", romPath, x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 });
            }
            // Emu card → open context menu
            else if (el.classList.contains("emu-card")) {
              const emuId = el.getAttribute("data-emu-id");
              if (emuId) {
                const rect = el.getBoundingClientRect();
                setGamepadContextMenu({ type: "emu", emuId, x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 });
              }
            }
            // A text input → open virtual keyboard (not a slider or a checkbox)
            else if (el instanceof HTMLInputElement && el.type !== "range" && el.type !== "checkbox") {
              setGamepadKeyboard({ inputEl: el as unknown as HTMLInputElement, keyIdx: 0 });
            }
            // Vimm row → click the Download button inside
            else if (el.classList.contains("vimm-game-row")) {
              const btn = el.querySelector<HTMLElement>("button");
              if (btn) btn.click();
            }
            // Everything else → normal click
            else {
              el.click();
            }
          }
        }
      }

      // B = back / close context menu
      if (getAction("back")) {
        if (gamepadContextMenuRef.current) {
          setGamepadContextMenu(null);
        } else if (document.querySelector(".account-overlay")) {
          const closeBtn = document.querySelector<HTMLElement>(".account-modal__close");
          if (closeBtn) closeBtn.click();
        } else {
          setConsoleFilter(prev => {
            if (prev) return null;
            setCategoryFilter(cf => {
              if (cf) return null;
              setPage(p => p !== "catalog" ? "catalog" : p);
              return cf;
            });
            return prev;
          });
        }
      }

      // Y = toggle favorite on focused game card
      if (getAction("favorite")) {
        const el = document.querySelector<HTMLElement>(".game-card.gamepad-focused");
        if (el) {
          const romPath = el.getAttribute("data-rom-path") ?? "";
          const rom = romsRef.current.find(r => r.path === romPath);
          if (rom) handleToggleFavoriteRef.current(rom);
        }
      }

      // LB/RB = previous / next tab, in the order of the top bar
      // LB/RB = previous / next section; with the pad on the tabs of the
      // top bar, previous / next tab of the open section.
      if (getAction("prevPage") || getAction("nextPage")) {
        const step = getAction("prevPage") ? -1 : 1;
        // From the focus index, not the class (a re-render can drop it for a moment).
        const onTabs = !!document.querySelectorAll<HTMLElement>(TOP_NAV_SEL)[focusIndexRef.current]?.classList.contains("v3-tabs__item");
        const next = onTabs ? adjacentTabInSection(pageRef.current, step) : adjacentSectionPage(pageRef.current, step);
        if (next !== pageRef.current) {
          padOnTabsRef.current = onTabs;
          navigateToRef.current(next);
        }
      }
      if (getAction("settings")) {
        setPage("controller");
      }
      // Select = Big Picture, from any page.
      if (getAction("search")) {
        enterBigPictureRef.current();
      }

      lastGamepadButtonsRef.current = [...buttons];
    });

    return () => { unlisten.then(f => f()); };
  }, []);

  // Apply focus highlight — done directly in DOM to avoid re-render dependency issues
  const focusIndexRef = useRef(focusIndex);
  focusIndexRef.current = focusIndex;
  useEffect(() => {
    const applyFocus = () => {
      if (!gamepadActiveRef.current) return;
      const sidebarItems = document.querySelectorAll<HTMLElement>(TOP_NAV_SEL);
      const contentItems = document.querySelectorAll<HTMLElement>(CONTENT_NAV_SEL);
      const allItems = [...sidebarItems, ...contentItems];
      // A dialog has the pad: no focus ring (or scrolling) behind it.
      if (topDialog()) {
        allItems.forEach(el => el.classList.remove("gamepad-focused"));
        return;
      }
      allItems.forEach((el, i) => {
        if (i === focusIndexRef.current) {
          el.classList.add("gamepad-focused");
          el.scrollIntoView({ block: "nearest", behavior: "smooth" });
        } else {
          el.classList.remove("gamepad-focused");
        }
      });
    };
    const id = setInterval(applyFocus, 100);
    return () => clearInterval(id);
  }, []);

  useEffect(() => {
    if (gamepadActive) {
      // New page: the pad stays on the open section of the top bar (on the
      // open tab when LB/RB moved along the tabs).
      const top = [...document.querySelectorAll<HTMLElement>(TOP_NAV_SEL)];
      const onTab = padOnTabsRef.current ? top.findIndex(el => el.classList.contains("v3-tabs__item") && el.classList.contains("active")) : -1;
      padOnTabsRef.current = false;
      const idx = onTab >= 0 ? onTab : Math.max(0, top.findIndex(el => el.classList.contains("v3-dock__item") && el.classList.contains("active")));
      focusIndexRef.current = idx;
      setFocusIndex(idx);
    }
  }, [page]);

  // Discord Rich Presence — idle pub on boot. Failures are expected when
  // Discord is not running; swallow them so the app doesn't spam toasts.
  useEffect(() => {
    invoke("discord_set_idle").catch(() => {});
  }, []);

  // ---- Check for updates on boot ----
  // Tauri updater polls our GitHub Releases endpoint (latest.json). If a
  // newer version is published, we just expose it via a banner — nothing
  // downloads until the user clicks "Install".
  useEffect(() => {
    (async () => {
      try {
        const update = await checkForUpdate();
        if (update) {
          console.log("[EmuWorld] update available:", update.version);
          setUpdateAvailable({ version: update.version });
        }
      } catch (err) {
        // Offline, endpoint down, or running in dev mode without a signed
        // build. Non-fatal — silently swallow.
        console.log("[EmuWorld] update check skipped:", err);
      }
    })();
  }, []);

  const handleInstallUpdate = useCallback(async () => {
    setUpdateStatus("downloading");
    try {
      const update = await checkForUpdate();
      if (!update) {
        setUpdateStatus("idle");
        setUpdateAvailable(null);
        return;
      }
      await update.downloadAndInstall((event) => {
        if (event.event === "Started") {
          setUpdateProgress({ done: 0, total: event.data.contentLength ?? null });
        } else if (event.event === "Progress") {
          setUpdateProgress((prev) => ({
            done: prev.done + event.data.chunkLength,
            total: prev.total,
          }));
        } else if (event.event === "Finished") {
          setUpdateStatus("ready");
        }
      });
      triggerHiddenAchievement("install_update");
      await relaunch();
    } catch (err) {
      console.error("[EmuWorld] update install failed:", err);
      setUpdateStatus("error");
    }
  }, [triggerHiddenAchievement]);

  // ---- Cloud sync (Supabase) ----
  // Debounced upsert of the local playtime store to Supabase. Only runs when
  // the user is signed in. No-op otherwise — stats still work fully offline.
  // Must be declared BEFORE any effect/callback that references
  // scheduleCloudSync so the closures get the up-to-date version.
  const cloudSyncTimer = useRef<number | null>(null);
  const syncPlaytimeOnce = useCallback(async () => {
    if (!user) return;
    try {
      // Always pull the freshest store from Rust rather than relying on React state
      const pt = await invoke<PlaytimeStore>("get_playtime");
      console.log("[EmuWorld] syncPlaytimeToCloud · user", user.id, "games", Object.keys(pt.games).length);

      const gameRows = Object.values(pt.games).map((g) => playtimeGameRow(user.id, g));
      const emuRows = Object.entries(pt.emulators).map(([id, seconds]) => ({
        user_id: user.id,
        emulator_id: id,
        seconds,
      }));

      if (gameRows.length > 0) {
        const error = await upsertPlaytimeGames(gameRows);
        if (error) throw error;
      }
      if (emuRows.length > 0) {
        const { error } = await supabase
          .from("playtime_emulators")
          .upsert(emuRows, { onConflict: "user_id,emulator_id" });
        if (error) throw error;
      }
      await syncCloudNotes(user.id, pt.games).catch((e) => console.warn("[EmuWorld] notes sync failed:", e));
      console.log("[EmuWorld] sync ok — pushed", gameRows.length, "games,", emuRows.length, "emulators");
    } catch (err: any) {
      console.error("[EmuWorld] Cloud sync failed:", err?.message || err);
    }
  }, [user]);
  // One sync at a time; one asked for during a sync runs right after it.
  const syncPlaytimeToCloud = useMemo(() => serialRun(syncPlaytimeOnce), [syncPlaytimeOnce]);

  // Coalesce many quick updates (ex: rapid favorite toggles) into a single network call.
  const scheduleCloudSync = useCallback(() => {
    if (cloudSyncTimer.current !== null) {
      window.clearTimeout(cloudSyncTimer.current);
    }
    cloudSyncTimer.current = window.setTimeout(() => {
      cloudSyncTimer.current = null;
      void syncPlaytimeToCloud();
    }, 2000);
  }, [syncPlaytimeToCloud]);

  // Refresh playtime whenever an emulator child process exits.
  // `scheduleCloudSync` has to be in the dep array — otherwise the closure
  // captures the version from before login (when user was null) and every
  // sync becomes a no-op because of the `if (!user) return;` early exit.
  useEffect(() => {
    const unlisten = listen<{ console: string; name: string; seconds: number }>(
      "game-closed",
      async (event) => {
        const sessionSecs = event.payload.seconds;
        if (sessionSecs >= 3) {
          const pt = await invoke<PlaytimeStore>("get_playtime").catch(() => null);
          const gameKey = `${event.payload.console}::${event.payload.name}`;
          const gameData = pt?.games?.[gameKey];
          const totalSecs = gameData?.seconds ?? sessionSecs;
          const totalLaunches = gameData?.launches ?? 1;
          const gameName = event.payload.name.replace(/\[.*?\]/g, '').replace(/\(.*?\)/g, '').replace(/\.[^.]+$/, '').trim();

          setSessionRecap({
            gameName,
            console: event.payload.console,
            sessionSeconds: sessionSecs,
            totalSeconds: totalSecs,
            totalLaunches,
          });
          // Auto-dismiss after 8 seconds
          setTimeout(() => setSessionRecap(null), 8000);
          scheduleCloudSync();

          // Challenges move on from the session journal (src/challenges.ts).
          loadSessionLogRef.current();
        }
        loadPlaytime();
        setCurrentPlayingGame(null);
        invoke("set_current_playing", { gameName: null, console: null });
        updatePresence("online");
        invoke("discord_set_idle").catch(() => {});
        setTimeout(() => checkAchievements(), 500);
        if (sessionSecs > 0 && sessionSecs < 30) {
          triggerHiddenAchievement("speed_runner");
        }
        if (sessionSecs >= 14400) {
          triggerHiddenAchievement("marathon");
        }
        const hour = new Date().getHours();
        if (hour >= 2 && hour < 5) {
          triggerHiddenAchievement("night_owl");
        }
      }
    );
    return () => { unlisten.then((fn) => fn()); };
  }, [loadPlaytime, showToast, scheduleCloudSync, checkAchievements, triggerHiddenAchievement, user]);

  // Listen for background 7z extraction completion
  useEffect(() => {
    const unlisten = listen<{ file: string; status: string; message?: string }>(
      "import-extract-done",
      (event) => {
        if (event.payload.status === "success") {
          showToast(tl("toast.extractDone", { file: event.payload.file.replace(".7z", "") }), "success");
          loadData();
        } else {
          showToast(tl("toast.extractFailed", { error: event.payload.message || event.payload.file }), "error");
        }
      }
    );
    return () => { unlisten.then((fn) => fn()); };
  }, [showToast, loadData]);

  const handleToggleFavorite = useCallback(async (rom: RomFile) => {
    try {
      const isFav = await invoke<boolean>("toggle_favorite", { console: rom.console, name: rom.name });
      loadPlaytime();
      scheduleCloudSync();
      if (isFav) {
        triggerHiddenAchievement("first_favorite");
        setTimeout(() => checkAchievements(), 300);
      }
    } catch (err: any) {
      showToast(tl("toast.favoriteFailed", { error: String(err) }), "error");
    }
  }, [loadPlaytime, showToast, scheduleCloudSync, triggerHiddenAchievement, checkAchievements]);
  // For the gamepad listener, registered once (Y = favorite).
  const handleToggleFavoriteRef = useRef(handleToggleFavorite);
  handleToggleFavoriteRef.current = handleToggleFavorite;

  const handleSetRating = useCallback(async (rom: RomFile, rating: number) => {
    try {
      await invoke("set_game_rating", { console: rom.console, name: rom.name, rating });
      loadPlaytime();
      scheduleCloudSync();
    } catch (err: any) {
      showToast(tl("toast.ratingFailed", { error: String(err) }), "error");
    }
  }, [loadPlaytime, showToast, scheduleCloudSync]);

  const [notesModal, setNotesModal] = useState<{ rom: RomFile; text: string } | null>(null);
  const [recsModal, setRecsModal] = useState<{ rom: RomFile; recs: { name: string; console: string; tags: string[] }[] } | null>(null);

  const handleOpenNotes = useCallback((rom: RomFile) => {
    const entry = playtime.games[`${rom.console}::${rom.name}`];
    setNotesModal({ rom, text: entry?.notes ?? "" });
  }, [playtime]);

  const GAME_RECS_DB: { name: string; console: string; tags: string[] }[] = [
    // Platformers
    { name: "Super Mario World", console: "SNES", tags: ["platformer", "mario", "nintendo"] },
    { name: "Super Mario Bros. 3", console: "NES", tags: ["platformer", "mario", "nintendo"] },
    { name: "Super Mario 64", console: "Nintendo 64", tags: ["platformer", "mario", "3d", "nintendo"] },
    { name: "Donkey Kong Country 2", console: "SNES", tags: ["platformer", "donkey kong", "nintendo"] },
    { name: "Crash Bandicoot 3: Warped", console: "PlayStation", tags: ["platformer", "3d", "sony"] },
    { name: "Rayman 2", console: "Nintendo 64", tags: ["platformer", "3d"] },
    { name: "Kirby Super Star", console: "SNES", tags: ["platformer", "kirby", "nintendo"] },
    { name: "Mega Man X", console: "SNES", tags: ["platformer", "action", "mega man"] },
    { name: "Sonic the Hedgehog 2", console: "Mega Drive", tags: ["platformer", "sonic", "sega"] },
    { name: "Sonic Adventure 2", console: "Dreamcast", tags: ["platformer", "sonic", "3d", "sega"] },
    { name: "Celeste", console: "Nintendo Switch", tags: ["platformer", "indie", "precision"] },
    { name: "Hollow Knight", console: "Nintendo Switch", tags: ["platformer", "metroidvania", "indie"] },
    // RPGs
    { name: "Chrono Trigger", console: "SNES", tags: ["rpg", "jrpg", "squaresoft"] },
    { name: "Final Fantasy VI", console: "SNES", tags: ["rpg", "jrpg", "final fantasy"] },
    { name: "Final Fantasy VII", console: "PlayStation", tags: ["rpg", "jrpg", "final fantasy", "3d"] },
    { name: "Pokémon Emerald", console: "Game Boy Advance", tags: ["rpg", "pokemon", "nintendo"] },
    { name: "Pokémon HeartGold", console: "Nintendo DS", tags: ["rpg", "pokemon", "nintendo"] },
    { name: "Golden Sun", console: "Game Boy Advance", tags: ["rpg", "jrpg", "nintendo"] },
    { name: "Fire Emblem", console: "Game Boy Advance", tags: ["rpg", "strategy", "tactical", "nintendo"] },
    { name: "Persona 4", console: "PlayStation 2", tags: ["rpg", "jrpg", "persona", "social"] },
    { name: "Kingdom Hearts II", console: "PlayStation 2", tags: ["rpg", "action", "disney", "square"] },
    { name: "Paper Mario", console: "Nintendo 64", tags: ["rpg", "mario", "nintendo"] },
    { name: "Earthbound", console: "SNES", tags: ["rpg", "jrpg", "quirky", "nintendo"] },
    { name: "Xenoblade Chronicles", console: "Nintendo Switch", tags: ["rpg", "jrpg", "open world"] },
    // Action/Adventure
    { name: "The Legend of Zelda: A Link to the Past", console: "SNES", tags: ["action", "adventure", "zelda", "nintendo"] },
    { name: "Ocarina of Time", console: "Nintendo 64", tags: ["action", "adventure", "zelda", "3d", "nintendo"] },
    { name: "Majora's Mask", console: "Nintendo 64", tags: ["action", "adventure", "zelda", "3d", "nintendo"] },
    { name: "Wind Waker", console: "GameCube / Wii", tags: ["action", "adventure", "zelda", "3d", "nintendo"] },
    { name: "Metroid Prime", console: "GameCube / Wii", tags: ["action", "adventure", "fps", "metroid", "nintendo"] },
    { name: "Super Metroid", console: "SNES", tags: ["action", "metroidvania", "metroid", "nintendo"] },
    { name: "Metroid Fusion", console: "Game Boy Advance", tags: ["action", "metroidvania", "metroid", "nintendo"] },
    { name: "Castlevania: Symphony of the Night", console: "PlayStation", tags: ["action", "metroidvania", "castlevania"] },
    { name: "Castlevania: Aria of Sorrow", console: "Game Boy Advance", tags: ["action", "metroidvania", "castlevania"] },
    { name: "Metal Gear Solid", console: "PlayStation", tags: ["action", "stealth", "story"] },
    { name: "Shadow of the Colossus", console: "PlayStation 2", tags: ["action", "adventure", "boss", "artistic"] },
    { name: "God of War II", console: "PlayStation 2", tags: ["action", "adventure", "hack and slash"] },
    { name: "Resident Evil 4", console: "GameCube / Wii", tags: ["action", "horror", "survival"] },
    { name: "Breath of the Wild", console: "Nintendo Switch", tags: ["action", "adventure", "zelda", "open world"] },
    // Racing
    { name: "Mario Kart DS", console: "Nintendo DS", tags: ["racing", "mario", "kart", "nintendo"] },
    { name: "Mario Kart 64", console: "Nintendo 64", tags: ["racing", "mario", "kart", "nintendo"] },
    { name: "F-Zero GX", console: "GameCube / Wii", tags: ["racing", "futuristic", "fast"] },
    { name: "Burnout 3: Takedown", console: "PlayStation 2", tags: ["racing", "arcade", "crash"] },
    { name: "Gran Turismo 4", console: "PlayStation 2", tags: ["racing", "simulation"] },
    // Fighting
    { name: "Super Smash Bros. Melee", console: "GameCube / Wii", tags: ["fighting", "smash", "party", "nintendo"] },
    { name: "Street Fighter III: 3rd Strike", console: "Dreamcast", tags: ["fighting", "street fighter", "2d"] },
    { name: "Tekken 3", console: "PlayStation", tags: ["fighting", "3d", "tekken"] },
    { name: "Soul Calibur", console: "Dreamcast", tags: ["fighting", "3d", "weapons"] },
    // Puzzle
    { name: "Tetris DS", console: "Nintendo DS", tags: ["puzzle", "tetris"] },
    { name: "Professor Layton", console: "Nintendo DS", tags: ["puzzle", "story", "adventure"] },
    { name: "Phoenix Wright: Ace Attorney", console: "Nintendo DS", tags: ["puzzle", "visual novel", "story", "court"] },
    // Others
    { name: "Advance Wars: Dual Strike", console: "Nintendo DS", tags: ["strategy", "tactical", "nintendo"] },
    { name: "Animal Crossing", console: "GameCube / Wii", tags: ["simulation", "life", "relaxing", "nintendo"] },
    { name: "Harvest Moon: Friends of Mineral Town", console: "Game Boy Advance", tags: ["simulation", "farming", "life"] },
    { name: "Banjo-Kazooie", console: "Nintendo 64", tags: ["platformer", "3d", "collectathon", "rare"] },
    { name: "GoldenEye 007", console: "Nintendo 64", tags: ["fps", "action", "shooter", "rare"] },
    { name: "Jet Set Radio", console: "Dreamcast", tags: ["action", "skating", "stylish", "sega"] },
  ];

  const handleShowRecommendations = useCallback((rom: RomFile) => {
    const name = rom.name.toLowerCase();
    const tags: string[] = [];
    // Derive tags from game name
    if (/mario|luigi/.test(name)) tags.push("mario", "platformer", "nintendo");
    if (/zelda|link/.test(name)) tags.push("zelda", "action", "adventure", "nintendo");
    if (/pokemon|pok[eé]mon/.test(name)) tags.push("pokemon", "rpg", "nintendo");
    if (/metroid/.test(name)) tags.push("metroid", "metroidvania", "action");
    if (/sonic/.test(name)) tags.push("sonic", "platformer", "sega");
    if (/final fantasy|ff\d/.test(name)) tags.push("final fantasy", "rpg", "jrpg");
    if (/castlevania/.test(name)) tags.push("castlevania", "metroidvania", "action");
    if (/kirby/.test(name)) tags.push("kirby", "platformer", "nintendo");
    if (/donkey kong|dk/.test(name)) tags.push("donkey kong", "platformer", "nintendo");
    if (/fire emblem/.test(name)) tags.push("fire emblem", "strategy", "rpg", "tactical");
    if (/persona/.test(name)) tags.push("persona", "rpg", "jrpg", "social");
    if (/kingdom hearts/.test(name)) tags.push("rpg", "action", "disney");
    if (/resident evil/.test(name)) tags.push("horror", "action", "survival");
    if (/mega man|megaman/.test(name)) tags.push("mega man", "platformer", "action");
    if (/smash/.test(name)) tags.push("fighting", "smash", "party");
    if (/kart|racing|gran turismo|need for speed/.test(name)) tags.push("racing");
    if (/street fighter|tekken|mortal kombat|soul calibur/.test(name)) tags.push("fighting");
    if (/tetris|puyo|puzzle/.test(name)) tags.push("puzzle");
    if (/rpg|quest|dragon/.test(name)) tags.push("rpg");
    // Fallback: match by console
    if (tags.length === 0) tags.push(rom.console.toLowerCase());

    // Score each game in DB
    const scored = GAME_RECS_DB
      .filter(g => g.name.toLowerCase() !== name.replace(/\[.*?\]|\(.*?\)/g, "").trim().toLowerCase())
      .map(g => {
        let score = 0;
        for (const t of tags) {
          if (g.tags.includes(t)) score += 2;
        }
        // Bonus for same console family
        if (g.console === rom.console) score += 1;
        return { ...g, score };
      })
      .filter(g => g.score > 0)
      .sort((a, b) => b.score - a.score)
      .slice(0, 6);

    setRecsModal({ rom, recs: scored });
  }, []);

  const [reviewsModal, setReviewsModal] = useState<{ rom: RomFile; reviews: any[]; loading: boolean } | null>(null);
  const [reviewDraft, setReviewDraft] = useState<{ rating: number; comment: string }>({ rating: 0, comment: "" });

  const handleOpenReviews = useCallback(async (rom: RomFile) => {
    setReviewsModal({ rom, reviews: [], loading: true });
    setReviewDraft({ rating: 0, comment: "" });
    const { data: reviews } = await supabase
      .from("game_reviews")
      .select("*")
      .eq("game_name", rom.name)
      .eq("game_console", rom.console)
      .order("created_at", { ascending: false });
    let enriched = reviews || [];
    if (enriched.length > 0) {
      const uids = [...new Set(enriched.map((r: any) => r.user_id))];
      const { data: profiles } = await supabase.from("profiles").select("id, username, avatar_url").in("id", uids);
      const pMap = new Map((profiles || []).map((p: any) => [p.id, p]));
      enriched = enriched.map((r: any) => ({ ...r, profiles: pMap.get(r.user_id) || null }));
    }
    setReviewsModal({ rom, reviews: enriched, loading: false });
    if (user?.id && enriched.length > 0) {
      const mine = enriched.find((r: any) => r.user_id === user.id);
      if (mine) setReviewDraft({ rating: mine.rating, comment: mine.comment || "" });
    }
  }, [user]);

  const handleSubmitReview = useCallback(async () => {
    if (!reviewsModal || !user?.id || reviewDraft.rating === 0) return;
    const { rom } = reviewsModal;
    const { error } = await supabase.from("game_reviews").upsert({
      user_id: user.id,
      game_name: rom.name,
      game_console: rom.console,
      rating: reviewDraft.rating,
      comment: reviewDraft.comment.trim() || null,
      updated_at: new Date().toISOString(),
    }, { onConflict: "user_id,game_name,game_console" });
    if (error) { showToast(tl("toast.error", { error: error.message }), "error"); return; }
    showToast(tl("reviews.submitted"), "success");
    handleOpenReviews(rom);
  }, [reviewsModal, user, reviewDraft, showToast, handleOpenReviews]);

  const handleDeleteReview = useCallback(async () => {
    if (!reviewsModal || !user?.id) return;
    const { rom } = reviewsModal;
    await supabase.from("game_reviews").delete().eq("user_id", user.id).eq("game_name", rom.name).eq("game_console", rom.console);
    setReviewDraft({ rating: 0, comment: "" });
    showToast(tl("reviews.deleted"), "success");
    handleOpenReviews(rom);
  }, [reviewsModal, user, showToast, handleOpenReviews]);

  // --- Challenges v2 (src/challenges.ts): computed from the session journal ---
  const [sessionLog, setSessionLog] = useState<Session[]>([]);
  const loadSessionLog = useCallback(() => {
    // The month, plus 30 days before it for the "comeback" challenges.
    const since = new Date();
    since.setDate(since.getDate() - 70);
    invoke<Session[]>("get_sessions", { since: since.toISOString() })
      .then((s) => setSessionLog(Array.isArray(s) ? s : []))
      .catch(() => setSessionLog([]));
  }, []);
  const loadSessionLogRef = useRef(loadSessionLog);
  useEffect(() => { loadSessionLog(); }, [loadSessionLog]);

  const challengeItems = useMemo(() => {
    const now = new Date();
    const lib = { games: roms.map((r) => ({ name: r.name, console: r.console })), playtime: playtime.games };
    return (["day", "week", "month"] as const).flatMap((rhythm) => {
      const period = periodOf(rhythm, now);
      // Drawn once per period and kept: a new ROM must not swap a challenge mid-week.
      const draw = () => drawChallenges(period, lib, user?.id ?? "local");
      // Not before the library is known: the personal challenges come from it.
      const list = roms.length > 0 ? drawnChallenges(period, draw) : draw();
      return list.map((challenge) => ({ challenge, period, value: progress(challenge, period, sessionLog, lib) }));
    });
  }, [roms, playtime.games, sessionLog, user?.id]);

  const [challengeHistory, setChallengeHistory] = useState<ChallengeHistory>(() => readChallengeHistory());
  const challengeRewards = useMemo(() => challengeRewardsOf(challengeHistory, new Date()), [challengeHistory]);
  useEffect(() => {
    const fresh = newCompletions(challengeHistory, challengeItems, new Date());
    if (fresh.length === 0) return;
    const next = { ...challengeHistory, ...Object.fromEntries(fresh.map((c) => [c.key, c])) };
    setChallengeHistory(next);
    saveChallengeHistory(next);
    for (const done of fresh) {
      invoke("log_event", { level: "INFO", message: `Défi réussi: ${done.key} (+${done.points})` }).catch(() => {});
      const item = challengeItems.find((i) => i.challenge.key === done.key);
      if (done.kind === "bonus") showToast(t("challenges2.weekBonus", { points: done.points }), "success");
      else if (item) showToast(t("challenges2.completed", { title: describeChallenge(item.challenge, t, formatHomePlaytime).title, points: done.points }), "success");
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [challengeItems]);

  // Common challenges with friends: my progress goes to challenge_progress,
  // the ranking reads my friends' (supabase/archive/supabase_challenges_v2.sql).
  const [challengeCloud, setChallengeCloud] = useState<"on" | "missing">("on");
  const lastPushedRef = useRef("");
  useEffect(() => {
    if (!user?.id || challengeCloud === "missing") return;
    const rows = commonProgressRows(user.id, challengeItems);
    const signature = JSON.stringify(rows);
    if (signature === lastPushedRef.current) return;
    lastPushedRef.current = signature;
    pushProgress(supabase as unknown as SyncClient, rows).then((result) => {
      if (result === "missing") {
        setChallengeCloud("missing");
        invoke("log_event", { level: "WARN", message: "Défis: table challenge_progress absente (supabase_challenges_v2.sql non appliqué)" }).catch(() => {});
      } else if (result === "error") {
        invoke("log_event", { level: "WARN", message: "Défis: progression non envoyée" }).catch(() => {});
      }
    }).catch(() => {});
  }, [challengeItems, user?.id, challengeCloud]);

  const [friendsProgress, setFriendsProgress] = useState<FriendProgress[]>([]);
  const [rankProfiles, setRankProfiles] = useState<Map<string, { username: string | null; avatar_url: string | null }>>(new Map());
  const loadChallengeRanking = useCallback(async () => {
    if (!user?.id) return;
    const ids = [user.id, ...friends.filter((f) => f.status === "accepted").map((f) => (f.requester_id === user.id ? f.addressee_id : f.requester_id))];
    const keys = [...new Set(challengeItems.map((i) => i.period.key))];
    const rows = await loadFriendsProgress(supabase as unknown as SyncClient, keys, ids);
    if (rows === "missing") {
      setChallengeCloud("missing");
      return;
    }
    setFriendsProgress(rows);
    const { data } = await supabase.from("profiles").select("id, username, avatar_url").in("id", ids);
    setRankProfiles(new Map((data || []).map((p: { id: string; username: string | null; avatar_url: string | null }) => [p.id, p])));
  }, [user?.id, friends, challengeItems]);
  useEffect(() => { if (page === "challenges") loadChallengeRanking(); }, [page, loadChallengeRanking]);
  const challengeRanks = useMemo(() => Object.fromEntries(
    challengeItems
      .filter((i) => i.challenge.family === "common" && i.challenge.rhythm !== "day")
      .map((i) => [i.challenge.key, challengeRanking(friendsProgress, i.challenge, i.period.key, rankProfiles, user?.id ?? "")]),
  ), [challengeItems, friendsProgress, rankProfiles, user?.id]);
  const rankingState: RankingState = !user ? "signedOut" : challengeCloud === "missing" ? "unavailable" : "on";

  // --- Guides ---
  const [guideModal, setGuideModal] = useState<{ rom: RomFile; guides: any[]; loading: boolean; tab: "presentation" | "tips" | "achievements" | "secrets"; writing: boolean; scraped?: { summary?: string; achievements?: { title: string; description: string; points: number; badge_url: string }[] } } | null>(null);
  const [guideDraft, setGuideDraft] = useState<{ title: string; content: string }>({ title: "", content: "" });
  const [guideVotes, setGuideVotes] = useState<string[]>([]);

  const handleOpenGuide = useCallback(async (rom: RomFile) => {
    setGuideModal({ rom, guides: [], loading: true, tab: "presentation", writing: false });
    setGuideDraft({ title: "", content: "" });

    const [guidesRes, scrapedRes] = await Promise.all([
      supabase
        .from("game_guides")
        .select("*")
        .eq("game_name", rom.name)
        .eq("game_console", rom.console)
        .order("upvotes", { ascending: false }),
      invoke<{ summary: string | null; achievements: { title: string; description: string; points: number; badge_url: string }[] }>("fetch_game_guide_data", { gameName: rom.name, console: rom.console }).catch(() => null),
    ]);

    let enriched = guidesRes.data || [];
    if (enriched.length > 0) {
      const uids = [...new Set(enriched.map((g: any) => g.user_id))];
      const { data: profiles } = await supabase.from("profiles").select("id, username, avatar_url").in("id", uids);
      const pMap = new Map((profiles || []).map((p: any) => [p.id, p]));
      enriched = enriched.map((g: any) => ({ ...g, profile: pMap.get(g.user_id) || null }));
    }
    if (user?.id) {
      const guideIds = enriched.map((g: any) => g.id);
      if (guideIds.length > 0) {
        const { data: votes } = await supabase.from("guide_votes").select("guide_id").eq("user_id", user.id).in("guide_id", guideIds);
        setGuideVotes((votes || []).map((v: any) => v.guide_id));
      } else {
        setGuideVotes([]);
      }
    }
    setGuideModal({
      rom, guides: enriched, loading: false, tab: "presentation", writing: false,
      scraped: scrapedRes ? { summary: scrapedRes.summary || undefined, achievements: scrapedRes.achievements } : undefined,
    });
  }, [user]);

  const handleSubmitGuide = useCallback(async () => {
    if (!guideModal || !user?.id || !guideDraft.title.trim() || !guideDraft.content.trim()) return;
    const { rom, tab } = guideModal;
    const { error } = await supabase.from("game_guides").insert({
      user_id: user.id,
      game_name: rom.name,
      game_console: rom.console,
      section: tab,
      title: guideDraft.title.trim(),
      content: guideDraft.content.trim(),
    });
    if (error) { showToast(tl("toast.error", { error: error.message }), "error"); return; }
    showToast(tl("guides.published"), "success");
    setGuideDraft({ title: "", content: "" });
    handleOpenGuide(rom);
  }, [guideModal, user, guideDraft, showToast, handleOpenGuide]);

  const handleVoteGuide = useCallback(async (guideId: string) => {
    if (!user?.id) return;
    const hasVoted = guideVotes.includes(guideId);
    if (hasVoted) {
      await supabase.from("guide_votes").delete().eq("user_id", user.id).eq("guide_id", guideId);
      await supabase.from("game_guides").update({ upvotes: Math.max(0, (guideModal?.guides.find(g => g.id === guideId)?.upvotes || 1) - 1) }).eq("id", guideId);
    } else {
      await supabase.from("guide_votes").insert({ user_id: user.id, guide_id: guideId });
      await supabase.from("game_guides").update({ upvotes: (guideModal?.guides.find(g => g.id === guideId)?.upvotes || 0) + 1 }).eq("id", guideId);
    }
    if (guideModal) handleOpenGuide(guideModal.rom);
  }, [user, guideVotes, guideModal, handleOpenGuide]);

  const handleDeleteGuide = useCallback(async (guideId: string) => {
    if (!user?.id) return;
    await supabase.from("game_guides").delete().eq("id", guideId).eq("user_id", user.id);
    showToast(tl("guides.deleted"), "success");
    if (guideModal) handleOpenGuide(guideModal.rom);
  }, [user, guideModal, showToast, handleOpenGuide]);

  // ─── Versus Mode ───
  type VersusChallenge = VersusView;
  const [versusChallenges, setVersusChallenges] = useState<VersusChallenge[]>([]);
  const [versusModal, setVersusModal] = useState<{ friendId: string; friendName: string } | null>(null);
  const [versusForm, setVersusForm] = useState({ type: "playtime" as string, game: "", console: "", days: 7, description: "" });

  const loadVersusChallenges = useCallback(async () => {
    if (!user) return;
    const { data } = await supabase.from("versus_challenges").select("*").or(`challenger_id.eq.${user.id},opponent_id.eq.${user.id}`).in("status", ["pending", "active", "completed"]).order("created_at", { ascending: false }).limit(20);
    if (data) {
      const userIds = [...new Set(data.flatMap((v: any) => [v.challenger_id, v.opponent_id]))];
      const { data: profiles } = await supabase.from("profiles").select("id, username, avatar_url").in("id", userIds);
      const profileMap = new Map((profiles || []).map((p: any) => [p.id, p]));
      setVersusChallenges(data.map((v: any) => ({ ...v, challenger_profile: profileMap.get(v.challenger_id), opponent_profile: profileMap.get(v.opponent_id) })));
    }
  }, [user]);

  const handleCreateVersus = useCallback(async () => {
    if (!user || !versusModal) return;
    const desc = versusForm.description || (versusForm.type === "playtime" ? (versusForm.game ? t("versus.descPlaytimeGame", { game: versusForm.game, days: versusForm.days }) : t("versus.descPlaytime", { days: versusForm.days })) : versusForm.type === "launches" ? t("versus.descLaunches", { days: versusForm.days }) : t("versus.descStreak"));
    const endsAt = new Date(Date.now() + versusForm.days * 86400000).toISOString();
    // The rules the challenges engine scores it with (challengeSync.ts).
    const kind: VersusKind = versusForm.type === "launches" ? "sessions" : versusForm.type === "streak" ? "days" : "time";
    const error = await insertVersus(supabase as unknown as SyncClient, {
      challenger_id: user.id,
      opponent_id: versusModal.friendId,
      game_name: versusForm.game || null,
      game_console: versusForm.console || null,
      challenge_type: versusForm.type,
      goal_description: desc,
      duration_days: versusForm.days,
      ends_at: endsAt,
      rules: { kind, ...(versusForm.console ? { console: versusForm.console } : {}), ...(versusForm.game ? { game: versusForm.game } : {}) },
    });
    if (error) { showToast(tl("toast.error", { error: error.message ?? "" }), "error"); return; }
    showToast(tl("toast.versusSent", { name: versusModal.friendName }), "success");
    setVersusModal(null);
    setVersusForm({ type: "playtime", game: "", console: "", days: 7, description: "" });
    loadVersusChallenges();
  }, [user, versusModal, versusForm, showToast, loadVersusChallenges]);

  const handleAcceptVersus = useCallback(async (id: string) => {
    await supabase.from("versus_challenges").update({ status: "active" }).eq("id", id);
    showToast(t("versus.accepted"), "success");
    loadVersusChallenges();
  }, [showToast, loadVersusChallenges]);

  const handleDeclineVersus = useCallback(async (id: string) => {
    await supabase.from("versus_challenges").update({ status: "declined" }).eq("id", id);
    showToast(t("versus.declined"), "success");
    loadVersusChallenges();
  }, [showToast, loadVersusChallenges]);

  useEffect(() => { if (user) loadVersusChallenges(); }, [user, loadVersusChallenges]);

  /** "Revanche": the same versus again, against the same friend. */
  const handleRematch = useCallback((v: VersusChallenge) => {
    const other = v.challenger_id === user?.id ? v.opponent_id : v.challenger_id;
    const name = (v.challenger_id === user?.id ? v.opponent_profile : v.challenger_profile)?.username || t("friendsUi.anonymous");
    setVersusForm({ type: v.challenge_type, game: v.game_name ?? "", console: v.game_console ?? "", days: v.duration_days || 7, description: "" });
    setVersusModal({ friendId: other, friendName: name });
  }, [user?.id, t]);

  // My score in each running versus comes from my session journal; a versus
  // whose time is up is closed (close_versus, supabase/archive/supabase_challenges_v2.sql).
  useEffect(() => {
    if (!user?.id || versusChallenges.length === 0) return;
    const lib = { games: roms.map((r) => ({ name: r.name, console: r.console })), playtime: playtime.games };
    syncVersus(supabase as unknown as SyncClient, user.id, versusChallenges, sessionLog, lib, new Date()).then(({ updated, closed }) => {
      if (updated === 0 && closed === 0) return;
      invoke("log_event", { level: "INFO", message: `Versus: ${updated} score(s) envoyé(s), ${closed} clôturé(s)` }).catch(() => {});
      loadVersusChallenges();
    }).catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sessionLog, versusChallenges, user?.id]);

  // ─── Lobby / Multiplayer ───
  // Flow: the host launches first; for RetroArch EmuWorld finds the host's
  // relay room and publishes it in the lobby, then friends join it
  // (src/netplay.ts, src-tauri/src/netplay.rs).
  interface Lobby { id: string; host_id: string; game_name: string; game_console: string; status: string; max_players: number; netplay_code: string | null; created_at: string; members?: LobbyMember[]; host_profile?: { username: string; avatar_url: string } }
  interface LobbyMember { id?: string; lobby_id: string; user_id: string; is_ready: boolean; profile?: { username: string | null; avatar_url?: string | null } | null }
  const [currentLobby, setCurrentLobby] = useState<Lobby | null>(null);
  const [lobbyInvites, setLobbyInvites] = useState<Lobby[]>([]);
  const [lobbyBusy, setLobbyBusy] = useState<"launching" | "joining" | null>(null);
  // Host launched Dolphin/Azahar and still has to paste the emulator's code.
  const [hostAwaitingCode, setHostAwaitingCode] = useState<string | null>(null);
  // Lobbies this player already joined the game of: one launch per lobby.
  const joinedLobbiesRef = useRef<Set<string>>(new Set());
  const lobbyChatApi = useMemo(() => supabaseLobbyChat(), []);
  const lobbyLog = useCallback((level: "INFO" | "WARN" | "ERROR", message: string) => {
    invoke("log_event", { level, message: `Lobby: ${message}` }).catch(() => {});
  }, []);
  const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

  const loadLobbyMembers = useCallback(async (lobbyId: string): Promise<LobbyMember[]> => {
    const { data: members } = await supabase.from("lobby_members").select("*").eq("lobby_id", lobbyId);
    const list = (members || []) as LobbyMember[];
    if (list.length === 0) return [];
    const { data: profiles } = await supabase.from("profiles").select("id, username, avatar_url").in("id", list.map(m => m.user_id));
    const byId = new Map(((profiles || []) as { id: string; username: string | null; avatar_url: string | null }[]).map(p => [p.id, p]));
    return list.map(m => ({ ...m, profile: byId.get(m.user_id) ?? null }));
  }, []);

  const refreshLobbyMembers = useCallback(async (lobbyId: string) => {
    const members = await loadLobbyMembers(lobbyId);
    setCurrentLobby(prev => (prev && prev.id === lobbyId ? { ...prev, members } : prev));
  }, [loadLobbyMembers]);

  const loadLobbyInvites = useCallback(async () => {
    if (!user) return;
    const { data } = await supabase.from("lobby_members").select("lobby_id").eq("user_id", user.id);
    const lobbyIds = ((data || []) as { lobby_id: string }[]).map(m => m.lobby_id);
    if (lobbyIds.length === 0) { setLobbyInvites([]); return; }
    const { data: lobbies } = await supabase.from("lobbies").select("*").in("id", lobbyIds).neq("host_id", user.id);
    // Abandoned or closed lobbies are no longer offered.
    const open = ((lobbies || []) as Lobby[]).filter(l => isLobbyOpen(l));
    if (open.length === 0) { setLobbyInvites([]); return; }
    const hostIds = [...new Set(open.map(l => l.host_id))];
    const { data: profiles } = await supabase.from("profiles").select("id, username, avatar_url").in("id", hostIds);
    const byId = new Map(((profiles || []) as { id: string; username: string; avatar_url: string }[]).map(p => [p.id, p]));
    setLobbyInvites(open.map(l => ({ ...l, host_profile: byId.get(l.host_id) })));
  }, [user]);

  // After a restart, the host gets their open lobby back.
  useEffect(() => {
    if (!user) return;
    let cancelled = false;
    (async () => {
      const { data } = await supabase.from("lobbies").select("*").eq("host_id", user.id).neq("status", "closed").order("created_at", { ascending: false }).limit(1);
      const lobby = ((data || []) as Lobby[]).find(l => isLobbyOpen(l));
      if (!lobby || cancelled) return;
      const members = await loadLobbyMembers(lobby.id);
      if (!cancelled) setCurrentLobby(prev => prev ?? { ...lobby, members });
    })();
    return () => { cancelled = true; };
  }, [user, loadLobbyMembers]);

  // Emulators that play online (netplay.rs): lobbies only for their consoles.
  const [netplayIds, setNetplayIds] = useState<string[]>([]);
  useEffect(() => { invoke<string[]>("netplay_emulators").then(setNetplayIds).catch(() => {}); }, []);
  const lobbyEmulatorFor = useCallback((console: string) =>
    pickLobbyEmulator(catalog, installed, netplayIds, console), [catalog, installed, netplayIds]);
  /** Why this console can't be played online here yet, or null when it can. */
  const lobbyEmulatorProblem = useCallback((console: string): string | null => {
    const choice = lobbyEmulatorFor(console);
    if (!choice) return tl("lobby.noNetplay", { console });
    if (choice.missing) return tl("lobby.installForOnline", { console, emulators: choice.missing.map(e => e.name).join(", ") });
    return null;
  }, [lobbyEmulatorFor, tl]);

  const handleCreateLobby = useCallback(async (rom: RomFile) => {
    if (!user) { showToast(tl("lobby.signInRequired"), "info"); return; }
    // The host launches first: refuse before inviting friends to a game that can't start.
    const problem = lobbyEmulatorProblem(rom.console);
    if (problem) {
      lobbyLog("WARN", `lobby refusé pour ${rom.name} (${rom.console}): ${problem}`);
      showToast(problem, "error");
      return;
    }
    const { data, error } = await supabase.from("lobbies").insert({
      host_id: user.id,
      game_name: rom.name,
      game_console: rom.console,
    }).select().single();
    if (error || !data) { showToast(tl("toast.error", { error: error?.message ?? "?" }), "error"); return; }
    await supabase.from("lobby_members").insert({ lobby_id: data.id, user_id: user.id, is_ready: true });
    setCurrentLobby({ ...data, members: await loadLobbyMembers(data.id) });
    lobbyLog("INFO", `lobby ${data.id} créé pour ${rom.name} (${rom.console})`);
    showToast(tl("lobby.created"), "success");
  }, [user, showToast, tl, loadLobbyMembers, lobbyLog, lobbyEmulatorProblem]);
  const handleCreateLobbyRef = useRef(handleCreateLobby);
  handleCreateLobbyRef.current = handleCreateLobby;

  const handleInviteToLobby = useCallback(async (friendId: string) => {
    if (!currentLobby) return;
    const { error } = await supabase.from("lobby_members").insert({ lobby_id: currentLobby.id, user_id: friendId });
    if (error) { showToast(tl("toast.error", { error: error.message }), "error"); return; }
    lobbyLog("INFO", `invitation envoyée pour le lobby ${currentLobby.id}`);
    showToast(tl("lobby.inviteSent"), "success");
    refreshLobbyMembers(currentLobby.id);
  }, [currentLobby, showToast, tl, lobbyLog, refreshLobbyMembers]);

  // Accepting: the host already created our row (the access rules refuse a
  // player adding themselves), so this only opens the lobby.
  const handleJoinLobby = useCallback(async (lobbyId: string) => {
    if (!user) return;
    setLobbyInvites(prev => prev.filter(l => l.id !== lobbyId));
    try {
      const lobby = await acceptLobbyInvite<Lobby>(lobbyId, user.id);
      setCurrentLobby({ ...lobby, members: await loadLobbyMembers(lobbyId) });
      lobbyLog("INFO", `lobby ${lobbyId} rejoint`);
    } catch (e) {
      const gone = e instanceof LobbyInviteGone;
      lobbyLog(gone ? "WARN" : "ERROR", `invitation au lobby ${lobbyId} inutilisable: ${errorText(e)}`);
      showToast(gone ? tl("lobby.inviteGone") : tl("lobby.launchFailed", { error: errorText(e) }), gone ? "info" : "error");
      loadLobbyInvites();
    }
  }, [user, loadLobbyMembers, lobbyLog, showToast, tl, loadLobbyInvites]);

  const handleReadyLobby = useCallback(async () => {
    if (!currentLobby || !user) return;
    if (!findLobbyRom(roms, currentLobby)) {
      showToast(tl("toast.lobbyMissingRom", { game: currentLobby.game_name }), "error");
      setPage("store");
      return;
    }
    await supabase.from("lobby_members").update({ is_ready: true }).eq("lobby_id", currentLobby.id).eq("user_id", user.id);
    refreshLobbyMembers(currentLobby.id);
  }, [currentLobby, user, roms, showToast, tl, refreshLobbyMembers]);

  // Host: start the game, then publish how to join it.
  const handleLaunchLobby = useCallback(async () => {
    if (!currentLobby || !user || lobbyBusy) return;
    const rom = findLobbyRom(roms, currentLobby);
    const emu = lobbyEmulatorFor(currentLobby.game_console)?.emulator;
    if (!rom || !emu) {
      const problem = rom ? lobbyEmulatorProblem(currentLobby.game_console) : tl("toast.lobbyMissingRom", { game: currentLobby.game_name });
      lobbyLog("WARN", `lancement hôte du lobby ${currentLobby.id} impossible: ${problem}`);
      showToast(problem ?? "", "error");
      return;
    }
    const lobbyId = currentLobby.id;
    setLobbyBusy("launching");
    try {
      const started = await startHostNetplay({
        launch: () => invoke<NetplayLaunch>("launch_netplay", {
          emulatorId: emu.id, romPath: rom.path, role: "host", lobbyId,
          username: profile?.username || "Host", maxPlayers: Math.max(2, (currentLobby.members || []).length), relay: null, hostCode: null,
        }),
        findSession: (nick) => invoke<RelaySession>("find_netplay_session", { nick, timeoutSecs: 60 }),
        publish: async (code) => {
          const netplay_code = JSON.stringify(code);
          const { error } = await supabase.from("lobbies").update({ status: "playing", netplay_code }).eq("id", lobbyId);
          if (error) throw new Error(error.message);
          setCurrentLobby(prev => (prev && prev.id === lobbyId ? { ...prev, status: "playing", netplay_code } : prev));
        },
      });
      if (needsHostCode(started.method)) {
        setHostAwaitingCode(started.method);
        lobbyLog("INFO", `lobby ${lobbyId}: ${started.method} lancé, en attente du code de l'hôte`);
        showToast(tl("lobby.waitingHostCode"), "info");
      } else {
        lobbyLog("INFO", `partie du lobby ${lobbyId} publiée`);
        showToast(tl("lobby.hostReady"), "success");
      }
    } catch (e) {
      lobbyLog("ERROR", `lancement hôte du lobby ${lobbyId} impossible: ${errorText(e)}`);
      showToast(tl("lobby.launchFailed", { error: errorText(e) }), "error");
    } finally {
      setLobbyBusy(null);
    }
  }, [currentLobby, user, lobbyBusy, roms, lobbyEmulatorFor, lobbyEmulatorProblem, profile, showToast, tl, lobbyLog]);

  // Friend: join the game the host published.
  const joinLobbyGame = useCallback(async (lobby: Lobby) => {
    if (!user) return;
    const code = parseNetplayCode(lobby.netplay_code);
    if (!code) return;
    const rom = findLobbyRom(roms, lobby);
    const emu = lobbyEmulatorFor(lobby.game_console)?.emulator;
    if (!rom || !emu) {
      // Missing game or missing emulator: say which, not always "missing game".
      const problem = rom ? lobbyEmulatorProblem(lobby.game_console) : tl("toast.lobbyMissingRom", { game: lobby.game_name });
      lobbyLog("WARN", `impossible de rejoindre le lobby ${lobby.id}: ${problem}`);
      showToast(problem ?? "", "error");
      return;
    }
    joinedLobbiesRef.current.add(lobby.id);
    setLobbyBusy("joining");
    try {
      await invoke<NetplayLaunch>("launch_netplay", {
        emulatorId: emu.id, romPath: rom.path, role: "client", lobbyId: lobby.id,
        username: profile?.username || "Player", maxPlayers: 2, relay: code.relay ?? null, hostCode: code.host_code ?? null,
      });
      lobbyLog("INFO", `partie du lobby ${lobby.id} rejointe (${code.method})`);
      showToast(tl("lobby.joined"), "success");
    } catch (e) {
      joinedLobbiesRef.current.delete(lobby.id);
      lobbyLog("ERROR", `impossible de rejoindre le lobby ${lobby.id}: ${errorText(e)}`);
      showToast(tl("lobby.launchFailed", { error: errorText(e) }), "error");
    } finally {
      setLobbyBusy(null);
    }
  }, [user, roms, lobbyEmulatorFor, lobbyEmulatorProblem, profile, showToast, tl, lobbyLog]);

  // Host of a Dolphin/Azahar game: share the code the emulator shows.
  const publishHostCode = useCallback(async (hostCode: string) => {
    if (!currentLobby || !hostAwaitingCode || !isValidHostCode(hostAwaitingCode, hostCode)) return;
    const lobbyId = currentLobby.id;
    const netplay_code = JSON.stringify({ method: hostAwaitingCode, host_code: hostCode });
    const { error } = await supabase.from("lobbies").update({ status: "playing", netplay_code }).eq("id", lobbyId);
    if (error) {
      lobbyLog("ERROR", `code de l'hôte non publié pour ${lobbyId}: ${error.message}`);
      showToast(tl("lobby.launchFailed", { error: error.message }), "error");
      return;
    }
    setHostAwaitingCode(null);
    setCurrentLobby(prev => (prev && prev.id === lobbyId ? { ...prev, status: "playing", netplay_code } : prev));
    lobbyLog("INFO", `code ${hostAwaitingCode} de l'hôte publié pour ${lobbyId}`);
    showToast(tl("lobby.hostReady"), "success");
  }, [currentLobby, hostAwaitingCode, showToast, tl, lobbyLog]);

  // Friends start on their own as soon as the host's game is published.
  useEffect(() => {
    if (currentLobby && user && lobbyBusy === null && shouldAutoJoin(currentLobby, user.id, joinedLobbiesRef.current)) {
      joinLobbyGame(currentLobby);
    }
  }, [currentLobby, user, lobbyBusy, joinLobbyGame]);

  const handleLeaveLobby = useCallback(async () => {
    if (!currentLobby || !user) return;
    const lobbyId = currentLobby.id;
    if (currentLobby.host_id === user.id) {
      // "closed" first: friends are told through the lobby's realtime update.
      await supabase.from("lobbies").update({ status: "closed" }).eq("id", lobbyId);
      await supabase.from("lobby_members").delete().eq("lobby_id", lobbyId);
      await supabase.from("lobbies").delete().eq("id", lobbyId);
      showToast(tl("lobby.dissolved"), "success");
    } else {
      await supabase.from("lobby_members").delete().eq("lobby_id", lobbyId).eq("user_id", user.id);
      showToast(tl("lobby.left"), "success");
    }
    lobbyLog("INFO", `lobby ${lobbyId} quitté`);
    joinedLobbiesRef.current.delete(lobbyId);
    setHostAwaitingCode(null);
    setCurrentLobby(null);
  }, [currentLobby, user, showToast, tl, lobbyLog]);

  useEffect(() => { if (user) loadLobbyInvites(); }, [user, loadLobbyInvites]);

  // Realtime: invitations addressed to this player.
  useEffect(() => {
    if (!user) return;
    const channel = supabase.channel("lobby-invites")
      .on("postgres_changes", { event: "INSERT", schema: "public", table: "lobby_members", filter: `user_id=eq.${user.id}` }, () => {
        loadLobbyInvites();
        showToast(tl("lobby.inviteReceived"), "success");
      })
      .subscribe();
    return () => { supabase.removeChannel(channel); };
  }, [user, loadLobbyInvites, showToast, tl]);

  // Realtime: members of the current lobby, and the lobby itself (game published, closed).
  useEffect(() => {
    if (!user || !currentLobby) return;
    const lobbyId = currentLobby.id;
    const isHost = currentLobby.host_id === user.id;
    const channel = supabase.channel(`lobby-${lobbyId}`)
      .on("postgres_changes", { event: "*", schema: "public", table: "lobby_members", filter: `lobby_id=eq.${lobbyId}` }, () => {
        refreshLobbyMembers(lobbyId);
      })
      .on("postgres_changes", { event: "UPDATE", schema: "public", table: "lobbies", filter: `id=eq.${lobbyId}` }, (payload: any) => {
        const next = payload.new as Lobby;
        if (next.status === "closed" && !isHost) {
          joinedLobbiesRef.current.delete(lobbyId);
          setCurrentLobby(null);
          showToast(tl("lobby.dissolvedByHost"), "info");
          return;
        }
        setCurrentLobby(prev => (prev && prev.id === lobbyId ? { ...prev, ...next, members: prev.members } : prev));
      })
      .subscribe();
    return () => { supabase.removeChannel(channel); };
  }, [user, currentLobby?.id, currentLobby?.host_id, refreshLobbyMembers, showToast, tl]);

  // ─── Marketplace ───
  interface CommunityTheme { id: string; user_id: string; name: string; description: string; base_theme: string; accent_hue: number | null; custom_css: Record<string, string>; downloads: number; created_at: string; profile?: { username: string; avatar_url: string } }
  const [marketplaceThemes, setMarketplaceThemes] = useState<CommunityTheme[]>([]);
  const [marketplaceLoading, setMarketplaceLoading] = useState(false);
  const [publishingTheme, setPublishingTheme] = useState(false);
  const [newThemeName, setNewThemeName] = useState("");
  const [newThemeDesc, setNewThemeDesc] = useState("");

  const loadMarketplaceThemes = useCallback(async () => {
    setMarketplaceLoading(true);
    const { data } = await supabase.from("community_themes").select("*").order("downloads", { ascending: false }).limit(50);
    if (data) {
      const userIds = [...new Set(data.map((t: any) => t.user_id))];
      const { data: profiles } = await supabase.from("profiles").select("id, username, avatar_url").in("id", userIds);
      const profileMap = new Map((profiles || []).map((p: any) => [p.id, p]));
      setMarketplaceThemes(data.map((t: any) => ({ ...t, profile: profileMap.get(t.user_id) })));
    }
    setMarketplaceLoading(false);
  }, []);

  const handlePublishTheme = useCallback(async () => {
    if (!user || !newThemeName.trim()) return;
    const themeData = {
      user_id: user.id,
      name: newThemeName.trim(),
      description: newThemeDesc.trim(),
      base_theme: theme,
      accent_hue: accentHue,
      custom_css: {},
    };
    const { error } = await supabase.from("community_themes").insert(themeData);
    if (error) { showToast(tl("toast.error", { error: error.message }), "error"); return; }
    showToast(tl("marketplace.published"), "success");
    setPublishingTheme(false);
    setNewThemeName("");
    setNewThemeDesc("");
    loadMarketplaceThemes();
  }, [user, newThemeName, newThemeDesc, theme, accentHue, loadMarketplaceThemes]);

  const handleApplyMarketplaceTheme = useCallback(async (th: CommunityTheme) => {
    setTheme(th.base_theme);
    if (th.accent_hue !== null) setAccentHue(th.accent_hue);
    else setAccentHue(null);
    await supabase.rpc("increment_theme_downloads", { theme_id: th.id });
    showToast(tl("toast.themeApplied", { name: th.name }), "success");
  }, [setTheme, setAccentHue]);

  const handleDeleteMarketplaceTheme = useCallback(async (id: string) => {
    await supabase.from("community_themes").delete().eq("id", id);
    loadMarketplaceThemes();
  }, [loadMarketplaceThemes]);

  useEffect(() => { if (page === "marketplace") loadMarketplaceThemes(); }, [page, loadMarketplaceThemes]);

  const handleSaveNotes = useCallback(async () => {
    if (!notesModal) return;
    try {
      await invoke("set_game_notes", { console: notesModal.rom.console, name: notesModal.rom.name, notes: notesModal.text });
      loadPlaytime();
      scheduleCloudSync();
      setNotesModal(null);
    } catch (err: any) {
      showToast(tl("toast.notesFailed", { error: String(err) }), "error");
    }
  }, [notesModal, loadPlaytime, showToast, scheduleCloudSync]);

  const handleCreateCollection = useCallback(async (name: string) => {
    try {
      await invoke("create_collection", { name });
      loadPlaytime();
      setNewCollectionName("");
    } catch (err: any) {
      showToast(err, "error");
    }
  }, [loadPlaytime, showToast]);

  const handleDeleteCollection = useCallback(async (name: string) => {
    try {
      await invoke("delete_collection", { name });
      loadPlaytime();
      if (collectionFilter === name) setCollectionFilter(null);
    } catch (err: any) {
      showToast(tl("toast.deleteFailed", { error: String(err) }), "error");
    }
  }, [loadPlaytime, showToast, collectionFilter]);

  const handleAddToCollection = useCallback(async (collectionName: string, rom: RomFile) => {
    try {
      await invoke("add_to_collection", { collectionName, gameKey: `${rom.console}::${rom.name}` });
      loadPlaytime();
      showToast(tl("toast.addedToCollection", { name: collectionName }), "success");
    } catch (err: any) {
      showToast(tl("toast.failed", { error: String(err) }), "error");
    }
  }, [loadPlaytime, showToast]);

  const handleRemoveFromCollection = useCallback(async (collectionName: string, rom: RomFile) => {
    try {
      await invoke("remove_from_collection", { collectionName, gameKey: `${rom.console}::${rom.name}` });
      loadPlaytime();
    } catch (err: any) {
      showToast(tl("toast.failed", { error: String(err) }), "error");
    }
  }, [loadPlaytime, showToast]);

  // Sign-in / sign-out transitions reset the local playtime file so two
  // users on the same machine never inherit each other's stats. On sign-in
  // we pull the cloud rows for this user and overwrite the local store with
  // them, then refresh UI state. On sign-out we wipe the file.
  const lastSyncedUserId = useRef<string | null>(null);
  useEffect(() => {
    const currentId = user?.id ?? null;
    if (currentId === lastSyncedUserId.current) return;
    lastSyncedUserId.current = currentId;

    (async () => {
      if (!currentId) {
        // Sign-out: drop local history so the next signed-in user gets a clean slate.
        await invoke("clear_playtime").catch(() => {});
        await invoke("clear_achievements").catch(() => {});
        await loadPlaytime();
        await loadAchievements();
        return;
      }
      // Sign-in: fetch this user's playtime and achievements from cloud.
      try {
        const [gamesRes, emusRes, achievRes, cloudNotes] = await Promise.all([
          supabase.from("playtime_games").select("*").eq("user_id", currentId),
          supabase.from("playtime_emulators").select("*").eq("user_id", currentId),
          supabase.from("user_achievements").select("*").eq("user_id", currentId),
          fetchCloudNotes(currentId),
        ]);

        const cloudIsEmpty = (gamesRes.data || []).length === 0 && (emusRes.data || []).length === 0;
        const localPt = await invoke<PlaytimeStore>("get_playtime").catch(() => null);
        const localHasData = localPt && Object.keys(localPt.games).length > 0;

        if (cloudIsEmpty && localHasData) {
          // First sign-in with existing local data: push local → cloud
          const gameRows = Object.values(localPt.games).map((g) => playtimeGameRow(currentId, g));
          const emuRows = Object.entries(localPt.emulators).map(([id, seconds]) => ({
            user_id: currentId,
            emulator_id: id,
            seconds,
          }));
          if (gameRows.length > 0) {
            await upsertPlaytimeGames(gameRows);
          }
          if (emuRows.length > 0) {
            await supabase.from("playtime_emulators").upsert(emuRows, { onConflict: "user_id,emulator_id" });
          }
          await syncCloudNotes(currentId, localPt.games).catch((e) => console.warn("[EmuWorld] notes sync failed:", e));
          await loadPlaytime();
        } else {
          const cloud: PlaytimeStore = { games: {}, emulators: {}, collections: [] };
          for (const row of gamesRes.data || []) {
            const gameKey = `${row.console}::${row.name}`;
            // `undefined` (not `null`) means the monthly columns don't exist yet on
            // this database: keep what this machine already tracked instead of
            // wiping it on every sign-in.
            const local = row.monthly === undefined ? localPt?.games[gameKey] : undefined;
            cloud.games[gameKey] = {
              console: row.console,
              name: row.name,
              seconds: row.seconds || 0,
              launches: row.launches || 0,
              last_played: row.last_played,
              first_played: row.first_played,
              favorite: !!row.favorite,
              last_emulator_id: row.last_emulator_id,
              rating: row.rating ?? undefined,
              notes: cloudNotes[gameKey] ?? row.notes ?? undefined,
              monthly: (local ? local.monthly : row.monthly) ?? {},
              active_days: (local ? local.active_days : row.active_days) ?? [],
              longest_session: (local ? local.longest_session : row.longest_session) ?? 0,
            };
          }
          for (const row of emusRes.data || []) {
            cloud.emulators[row.emulator_id] = row.seconds || 0;
          }
          await invoke("overwrite_playtime", { store: cloud });
          await loadPlaytime();
        }

        // Restore achievements from cloud
        const unlocked: Record<string, string> = {};
        for (const row of achievRes.data || []) {
          unlocked[row.achievement_id] = row.unlocked_at;
        }
        await invoke("overwrite_achievements", { unlocked });
        await loadAchievements();
      } catch (err) {
        console.error("[EmuWorld] Cloud pull failed:", err);
      }
    })();
  }, [user, loadPlaytime, loadAchievements]);

  const [isTogglingPublic, setIsTogglingPublic] = useState(false);
  const handleTogglePublicProfile = useCallback(async () => {
    if (!user) return;
    setIsTogglingPublic(true);
    const next = !profile?.public_profile;
    try {
      // upsert (not update) so the row is created on the fly if this user
      // has never had a `profiles` entry yet — otherwise `.update().eq()`
      // succeeds with 0 rows affected and nothing changes.
      const { error } = await supabase
        .from("profiles")
        .upsert(
          {
            id: user.id,
            username: profile?.username ?? null,
            avatar_url: profile?.avatar_url ?? null,
            public_profile: next,
            updated_at: new Date().toISOString(),
          },
          { onConflict: "id" }
        );
      if (error) throw error;
      await fetchProfile(user.id);
      showToast(tl(next ? "toast.profilePublic" : "toast.profilePrivate"), "success");
      if (next) void syncPlaytimeToCloud();
    } catch (err: any) {
      console.error("[EmuWorld] togglePublic error:", err);
      showToast(tl("toast.updateFailed", { error: String(err?.message || err) }), "error");
    } finally {
      setIsTogglingPublic(false);
    }
  }, [user, profile?.public_profile, profile?.username, profile?.avatar_url, fetchProfile, showToast, syncPlaytimeToCloud]);

  // ---- ROM Store ----
  const loadStoreData = useCallback(async () => {
    try {
      const consoles = await invoke<string[]>("get_store_consoles");
      setStoreConsoles(consoles);
    } catch (e) {
      console.error("Failed to load store consoles:", e);
    }
  }, []);

  useEffect(() => {
    loadStoreData();
  }, [loadStoreData]);

  // ---- RetroGameSets ----
  const loadRgsConstructeurs = useCallback(async () => {
    try {
      const data = await invoke<RgsConstructeur[]>("get_rgs_constructeurs");
      setRgsConstructeurs(data);
    } catch (e) {
      console.error("Failed to load RGS constructeurs:", e);
    }
  }, []);

  useEffect(() => {
    loadRgsConstructeurs();
  }, [loadRgsConstructeurs]);

  const handleSelectConstructeur = useCallback(async (id: string, nom: string) => {
    setSelectedConstructeur(id);
    setSelectedConstructeurName(nom);
    setSelectedRgsConsole(null);
    setSelectedRgsConsoleName(null);
    setRgsLiens([]);
    setRgsFolderFiles([]);
    setSelectedRgsLien(null);
    setRgsLoading(true);
    try {
      const data = await invoke<RgsConsole[]>("get_rgs_consoles", { constructeurId: id });
      setRgsConsoles(data);
    } catch (e: any) {
      showToast(tl("toast.loadConsolesFailed", { error: String(e) }), "error");
    } finally {
      setRgsLoading(false);
    }
  }, [showToast]);

  const RGS_ALLOWED_DOMAINS = ["1fichier.com", "pixeldrain.com", "gofile.io", "buzzheavier.com", "datanodes.to"];

  const handleOpenRgsLink = useCallback(async (urlOrLien: string | RgsLien) => {
    const isString = typeof urlOrLien === "string";
    let url = isString ? urlOrLien : urlOrLien.url;
    const lien = isString ? null : urlOrLien;

    if (!url.startsWith("https://")) { showToast(tl("toast.linkHttpsOnly"), "error"); return; }
    try {
      const hostname = new URL(url).hostname.replace(/^www\./, "");
      if (!RGS_ALLOWED_DOMAINS.some(d => hostname === d || hostname.endsWith(`.${d}`))) {
        showToast(tl("toast.domainNotAllowed", { host: hostname }), "error"); return;
      }
    } catch { showToast(tl("toast.invalidUrl"), "error"); return; }

    // Add 1fichier affiliate tag
    if (url.includes("1fichier.com") && !url.includes("af=")) {
      url += (url.includes("?") ? "&" : "?") + "af=3186111";
    }
    
    // 1fichier directories: open in system browser (scraping is blocked by anti-bot)
    if (url.includes("1fichier.com/dir/")) {
      showToast(tl("store.openingFolder"), "info");
      try {
        await openUrl(url).catch(() => window.open(url, "_blank"));
      } catch {
        window.open(url, "_blank");
      }
      const currentConsole = selectedRgsConsoleName || "Nintendo Switch";
      setPendingImportConsole(currentConsole);
      return;
    }

    // Individual file links: copy password and open in system browser
    if (lien && lien.mot_de_passe) {
      try {
        await navigator.clipboard.writeText(lien.mot_de_passe);
        showToast(tl("toast.passwordCopiedOpening"), "success");
      } catch {
        showToast(tl("toast.passwordShown", { password: lien.mot_de_passe }), "info");
      }
    } else {
      showToast(tl("toast.openingDownloadLink"), "info");
    }
    
    // Open in system browser to bypass anti-embedding protections
    try {
      await openUrl(url).catch(() => window.open(url, "_blank"));
    } catch (e) {
      console.error("Failed to open URL:", e);
      // Even if opening fails, we set the pending state so the user can import manually
    }
    
    // Set pending import state to help the user finalize
    const currentConsole = selectedRgsConsoleName || "Nintendo Switch";
    setPendingImportConsole(currentConsole);
    showToast(tl("toast.finalizeHint", { console: currentConsole }), "info");
  }, [showToast, selectedRgsConsoleName]);

  const handleBatchDownload = useCallback(async (urls: string[], consoleName: string, password?: string) => {
    const items: DownloadQueueItem[] = urls.map((url, i) => ({
      id: `dl_${Date.now()}_${i}`,
      url,
      status: 'pending' as const,
      progress: 0,
    }));
    setDownloadQueue(prev => [...prev, ...items]);
    setShowDownloadPanel(true);

    if (isProcessingRef.current) return;
    isProcessingRef.current = true;

    for (const item of items) {
      setDownloadQueue(prev => prev.map(d => d.id === item.id ? { ...d, status: 'downloading', progress: 5, message: "Resolving..." } : d));
      try {
        const fileName = await invoke<string>("download_1fichier", {
          url: item.url,
          console: consoleName,
          password: password || null,
          queueId: item.id,
        });
        setDownloadQueue(prev => prev.map(d => d.id === item.id ? { ...d, status: 'complete', progress: 100, fileName, message: fileName } : d));
      } catch (e: any) {
        const errMsg = String(e);
        if (errMsg.includes("OPEN_BROWSER")) {
          await openUrl(item.url).catch(() => window.open(item.url, "_blank"));
          setDownloadQueue(prev => prev.map(d => d.id === item.id ? { ...d, status: 'error', message: t("store.openedInBrowser") } : d));
        } else if (errMsg.includes("cancelled")) {
          setDownloadQueue(prev => prev.map(d => d.id === item.id ? { ...d, status: 'error', message: t("store.cancelled") } : d));
        } else if (errMsg.includes("must wait") || errMsg.includes("patienter")) {
          setDownloadQueue(prev => prev.map(d => d.id === item.id ? { ...d, status: 'waiting', message: t("store.waitingRetry") } : d));
          await new Promise(r => setTimeout(r, 65000));
          try {
            const fileName = await invoke<string>("download_1fichier", {
              url: item.url,
              console: consoleName,
              password: password || null,
              queueId: item.id,
            });
            setDownloadQueue(prev => prev.map(d => d.id === item.id ? { ...d, status: 'complete', progress: 100, fileName, message: fileName } : d));
          } catch (e2: any) {
            setDownloadQueue(prev => prev.map(d => d.id === item.id ? { ...d, status: 'error', message: String(e2) } : d));
          }
        } else {
          setDownloadQueue(prev => prev.map(d => d.id === item.id ? { ...d, status: 'error', message: errMsg } : d));
        }
      }
    }
    isProcessingRef.current = false;
    showToast(t("store.batchComplete"), "success");
  }, [showToast, t]);

  useEffect(() => {
    const unlisten = listen<{ queue_id: string; status: string; progress: number; message?: string; speed_bps?: number; eta?: number; file_name?: string }>("1fichier-progress", (event) => {
      const { queue_id, status, progress, message, speed_bps, eta, file_name } = event.payload;
      setDownloadQueue(prev => prev.map(d => d.id === queue_id ? {
        ...d,
        status: status as any,
        progress,
        message: message || d.message,
        speed: speed_bps,
        eta,
        fileName: file_name || d.fileName,
      } : d));
    });
    return () => { unlisten.then(f => f()); };
  }, []);

  const saveCollection = useCallback((name: string, consoleName: string, linksText: string, password?: string) => {
    const lines = linksText.split('\n').map(l => l.trim()).filter(l => l.startsWith('http'));
    const links = lines.map(line => {
      const spaceIdx = line.indexOf(' ');
      if (spaceIdx > 0) {
        return { url: line.substring(0, spaceIdx), name: line.substring(spaceIdx + 1).trim() };
      }
      const id = line.split('?')[1] || line.split('/').pop() || 'file';
      return { url: line, name: id };
    });
    const newCol = { name, console: consoleName, password, links, resolving: true, builtin: false as const };
    setLinkCollections(prev => {
      const updated = [...prev, newCol];
      const customs = updated.filter(c => !c.builtin);
      localStorage.setItem("emuworld_collections", JSON.stringify(customs));
      return updated;
    });
    showToast(t("store.collectionCreated"), "success");
    // Auto-resolve names for links that don't have manual names
    const urlsToResolve = links.filter(l => !l.name.includes('.')).map(l => l.url);
    if (urlsToResolve.length > 0) {
      resolveCollectionNames(name, urlsToResolve);
    }
  }, [showToast, t]);

  const resolveCollectionNames = useCallback(async (collectionName: string, urls: string[]) => {
    if (urls.length === 0) return;
    try {
      setLinkCollections(prev => prev.map(col => col.name === collectionName ? { ...col, resolving: true } : col));
      const resolved = await invoke<[string, string][]>("resolve_1fichier_names", { urls, collectionName });
      setLinkCollections(prev => {
        const updated = prev.map(col => {
          if (col.name !== collectionName) return col;
          const updatedLinks = col.links.map(link => {
            if (link.name.includes('.')) return link;
            const found = resolved.find(([u]) => u === link.url);
            return found ? { ...link, name: found[1] } : link;
          });
          return { ...col, links: updatedLinks, resolving: false };
        });
        const customs = updated.filter(c => !c.builtin);
        localStorage.setItem("emuworld_collections", JSON.stringify(customs));
        const builtinNamesCache: Record<string, Record<string, string>> = (() => { try { return JSON.parse(localStorage.getItem("emuworld_builtin_names") || "{}"); } catch { return {}; } })();
        updated.filter(c => c.builtin).forEach(col => {
          if (!builtinNamesCache[col.name]) builtinNamesCache[col.name] = {};
          col.links.forEach(l => { if (l.name.includes('.')) builtinNamesCache[col.name][l.url] = l.name; });
        });
        localStorage.setItem("emuworld_builtin_names", JSON.stringify(builtinNamesCache));
        return updated;
      });
    } catch (e) {
      console.error("Failed to resolve names:", e);
      setLinkCollections(prev => prev.map(col => col.name === collectionName ? { ...col, resolving: false } : col));
    }
  }, []);

  useEffect(() => {
    if (activeCollection === null) return;
    const col = linkCollections[activeCollection];
    if (!col || !col.builtin || col.resolving) return;
    const unresolved = col.links.filter(l => !l.name.includes('.'));
    if (unresolved.length > 0) {
      resolveCollectionNames(col.name, unresolved.map(l => l.url));
    }
  }, [activeCollection]);

  useEffect(() => {
    const unlisten = listen<{ collection: string; batch: { url: string; name: string }[]; done: number; total: number }>("resolve-names-batch", (event) => {
      const { collection, batch } = event.payload;
      setLinkCollections(prev => prev.map(col => {
        if (col.name !== collection) return col;
        const updatedLinks = col.links.map(link => {
          const found = batch.find(b => b.url === link.url);
          return found && found.name.includes('.') ? { ...link, name: found.name } : link;
        });
        return { ...col, links: updatedLinks };
      }));
      const builtinNamesCache: Record<string, Record<string, string>> = (() => { try { return JSON.parse(localStorage.getItem("emuworld_builtin_names") || "{}"); } catch { return {}; } })();
      if (!builtinNamesCache[collection]) builtinNamesCache[collection] = {};
      batch.forEach(b => { if (b.name.includes('.')) builtinNamesCache[collection][b.url] = b.name; });
      localStorage.setItem("emuworld_builtin_names", JSON.stringify(builtinNamesCache));
    });
    return () => { unlisten.then(fn => fn()); };
  }, []);

  const deleteCollection = useCallback((index: number) => {
    setLinkCollections(prev => {
      const updated = prev.filter((_, i) => i !== index);
      const customs = updated.filter(c => !c.builtin);
      localStorage.setItem("emuworld_collections", JSON.stringify(customs));
      return updated;
    });
    if (activeCollection === index) setActiveCollection(null);
  }, [activeCollection]);

  const shareCollection = useCallback(async (index: number) => {
    const col = linkCollections[index];
    if (!col || !user) return;
    try {
      const { error } = await supabase.from("shared_collections").insert({
        user_id: user.id,
        name: col.name,
        console: col.console,
        links: col.links,
        password: col.password || null,
      });
      if (error) throw error;
      showToast(t("store.collectionShared"), "success");
    } catch (e: any) {
      showToast(tl("toast.error", { error: String(e.message || e) }), "error");
    }
  }, [linkCollections, user, showToast, t]);

  const importSharedCollection = useCallback(async () => {
    try {
      const { data, error } = await supabase.from("shared_collections")
        .select("*")
        .order("created_at", { ascending: false })
        .limit(20);
      if (error) throw error;
      return data || [];
    } catch {
      return [];
    }
  }, []);

  const handleImportRom = useCallback(async (targetConsole: string) => {
    try {
      const selected = await open({
        multiple: false,
        filters: [{ name: 'ROM Archives', extensions: ['zip', '7z', 'iso', 'bin', 'nes', 'sfc', 'n64', 'z64', 'rvz', 'wbfs', 'chd', 'xci', 'nsp', 'pbp', 'cso', 'rvz', 'wud', 'wux', 'rpx'] }]
      });

      if (!selected) return;
      
      setRgsLoading(true);
      const path = Array.isArray(selected) ? selected[0] : selected;
      
      const result = await invoke<string>("finalize_rgs_import", { 
        srcPath: path, 
        console: targetConsole 
      });

      showToast(result, "success");
      setPendingImportConsole(null);
      // Refresh library
      loadData();
    } catch (e: any) {
      showToast(tl("toast.importFailed", { error: String(e) }), "error");
    } finally {
      setRgsLoading(false);
    }
  }, [showToast, loadData]);

  const handleSelectRgsConsole = useCallback(async (id: string, nom: string) => {
    setSelectedRgsConsole(id);
    setSelectedRgsConsoleName(nom);
    setRgsFolderFiles([]);
    setSelectedRgsLien(null);
    setRgsLoading(true);
    try {
      const data = await invoke<RgsLien[]>("get_rgs_liens", { consoleId: id });
      setRgsLiens(data);
    } catch (e: any) {
      showToast(tl("toast.loadLinksFailed", { error: String(e) }), "error");
    } finally {
      setRgsLoading(false);
    }
  }, [showToast]);

  const handleSelectRgsSearchResult = useCallback(async (result: RgsSearchResult) => {
    if (result.type_result === 'console') {
      await handleSelectRgsConsole(result.id, result.nom);
      setRgsSearchQuery("");
      setRgsSearchResults([]);
    } else if (result.url) {
      // It's a direct link result
      const lienMock: RgsLien = {
        id: result.lien_id || result.id,
        url: result.url,
        nb_fichiers: "1",
        taille: "Unknown",
        mot_de_passe: null,
        createur: "RGS Search",
        informations: result.nom, 
        dossier: null,
        is_signaled: "0",
        date_creation: null
      };
      handleOpenRgsLink(lienMock);
    }
  }, [handleSelectRgsConsole, handleOpenRgsLink]);

  // Debounced Search Effect for RGS
  useEffect(() => {
    if (rgsSearchQuery.trim().length < 2) {
      setRgsSearchResults([]);
      return;
    }

    const timer = setTimeout(async () => {
      setIsSearchingRgs(true);
      try {
        const results = await invoke<RgsSearchResult[]>("search_rgs", { query: rgsSearchQuery });
        setRgsSearchResults(results);
      } catch (e) {
        console.error("RGS Search failed:", e);
      } finally {
        setIsSearchingRgs(false);
      }
    }, 500);

    return () => clearTimeout(timer);
  }, [rgsSearchQuery]);

  const searchStore = useCallback(async (query: string, consoleF: string | null) => {
    setIsSearchingStore(true);
    try {
      if (!query && !consoleF) {
        // Load featured/popular games when store is first opened or search cleared
        const results = await invoke<RomStoreEntry[]>("get_featured_games");
        setStoreRoms(results);
      } else {
        const results = await invoke<RomStoreEntry[]>("search_rom_store", { 
          query, 
          consoleFilter: consoleF 
        });
        setStoreRoms(results);
      }
    } catch (e) {
      console.error("Store search failed:", e);
      showToast(tl("toast.storeSearchFailed"), "error");
    } finally {
      setIsSearchingStore(false);
    }
  }, [showToast]);

  useEffect(() => {
    const handler = setTimeout(() => {
      setDebouncedStoreSearch(storeSearch);
    }, 600);
    return () => clearTimeout(handler);
  }, [storeSearch]);

  useEffect(() => {
    searchStore(debouncedStoreSearch, storeConsoleFilter);
  }, [debouncedStoreSearch, storeConsoleFilter, searchStore]);

  const handleDownloadRom = async (rom: RomStoreEntry) => {
    if (downloading.includes(rom.id) || downloaded.includes(rom.id)) return;
    showToast(tl("toast.romDownloading", { name: rom.name }), "info");
    setDownloading(prev => [...prev, rom.id]);
    setDownloadNames(prev => ({ ...prev, [rom.id]: rom.name }));
    try {
      const result = await invoke<string>("download_rom", {
        downloadUrlArg: rom.download_url,
        console: rom.console,
        romName: rom.name,
        fileNameArg: rom.file_name,
        iaId: rom.ia_id || null,
        storeId: rom.id,
      });
      showToast(tl("toast.romDownloaded", { name: rom.name }), "success");
      postActivity("game_added", rom.name, rom.console);
      loadData();
      triggerHiddenAchievement("first_download");
    } catch (err: any) {
      showToast(tl("toast.romDownloadFailed", { error: String(err) }), "error");
    } finally {
      setDownloading(prev => prev.filter(id => id !== rom.id));
      setDownloadNames(prev => { const n = { ...prev }; delete n[rom.id]; return n; });
      setDownloadProgress(prev => { const n = { ...prev }; delete n[rom.id]; return n; });
    }
  };

  // ---- Listen for install progress events ----
  useEffect(() => {
    const unlisten = listen<{ emulator_id: string; status: string }>(
      "install-progress",
      (event) => {
        if (event.payload.status === "done") {
          setInstalling((prev) => prev.filter((id) => id !== event.payload.emulator_id));
          loadData();
          showToast(t("toast.emulatorInstalled"), "success");
        }
      }
    );
    return () => {
      unlisten.then((fn) => fn());
    };
  }, [loadData, showToast, t]);

  useEffect(() => {
    const unlisten = listen<DownloadStats & { file_name?: string; file_id?: string; store_id?: string; status: string }>(
      "rom-download-progress",
      (event) => {
        const { store_id, file_id, file_name } = event.payload;
        const id = store_id || file_id || file_name;
        if (id) {
          setDownloadProgress(prev => {
            const current = prev[id] || { progress: 0, downloaded_bytes: 0, total_bytes: 0, speed_bps: 0, eta: 0 };
            return {
              ...prev,
              [id]: {
                ...current,
                ...event.payload
              }
            };
          });
        }
      }
    );
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    const unlisten = listen<{ game_id?: string; status: string; progress?: number; downloaded_bytes?: number; total_bytes?: number; speed_bps?: number; eta?: number }>(
      "vimm-download-progress",
      (event) => {
        const { game_id, status, progress, downloaded_bytes, total_bytes, speed_bps, eta } = event.payload;
        // Vimm answered the Download button with a page, not a file.
        if (status === "no_file") showToast(tl("store.vimmNoFile"), "error");
        // Keep every status, not only "downloading": the store button and the
        // download banner switch to "Extracting..." on status === "extracting".
        // Dropping it left the bar frozen at 99% during long extractions.
        if (game_id) {
          setDownloadProgress(prev => {
            const current = prev[game_id];
            return {
              ...prev,
              [game_id]: {
                progress: progress ?? current?.progress ?? 0,
                downloaded_bytes: downloaded_bytes ?? current?.downloaded_bytes ?? 0,
                total_bytes: total_bytes ?? current?.total_bytes ?? 0,
                speed_bps: status === "downloading" ? (speed_bps ?? 0) : 0,
                eta: status === "downloading" ? (eta ?? 0) : 0,
                status,
              }
            };
          });
        }
      }
    );
    return () => { unlisten.then((fn) => fn()); };
  }, []);

  // ---- Vimm loaders ----
  const loadVimmConsoles = useCallback(async () => {
    try {
      const data = await invoke<VimmConsole[]>("get_vimm_consoles");
      setVimmConsoles(data);
    } catch (e) {
      console.error("Failed to load Vimm consoles:", e);
    }
  }, []);

  useEffect(() => { loadVimmConsoles(); }, [loadVimmConsoles]);

  const handleSelectVimmConsole = useCallback((c: VimmConsole) => {
    setSelectedVimmConsole(c);
    setVimmGames([]);
    setVimmSearch("");
  }, []);

  // Synchronous in-flight set: the `downloading` state read inside the
  // callback is a stale closure, so a fast double-click passed the check
  // twice and started the same download two or three times in a row.
  const vimmInFlightRef = useRef<Set<string>>(new Set());

  const handleOpenVimmGame = useCallback(async (game: VimmGame) => {
    const targetConsole = selectedVimmConsole?.target_console || "Mixed";
    if (vimmInFlightRef.current.has(game.id)) return;
    vimmInFlightRef.current.add(game.id);
    setDownloading(prev => [...prev, game.id]);
    setDownloadNames(prev => ({ ...prev, [game.id]: game.name }));
    showToast(t("store.downloadStarted", { name: game.name }), "info");
    try {
      await invoke<string>("download_vimm_rom", {
        gameId: game.id,
        gameName: game.name,
        console: targetConsole,
      });
      showToast(t("store.downloadSuccess", { name: game.name }), "success");
      postActivity("game_added", game.name, targetConsole);
      loadData();
      triggerHiddenAchievement("first_download");
    } catch (err: any) {
      const msg = String(err);
      if (msg === "Download cancelled by user") {
        showToast(t("store.cancelled"), "info");
      } else if (msg === "VIMM_HUMAN_CHECK") {
        // Vimm now shows a Cloudflare "are you human" check to the app: the
        // user passes it and downloads in their own browser.
        showToast(t("store.vimmHumanCheck"), "info");
        const url = `https://vimm.net/vault/${game.id}`;
        await openUrl(url).catch(() => window.open(url, "_blank"));
      } else {
        showToast(t("store.downloadFailed", { error: msg }), "error");
      }
    } finally {
      vimmInFlightRef.current.delete(game.id);
      setDownloading(prev => prev.filter(id => id !== game.id));
      setDownloadNames(prev => { const n = { ...prev }; delete n[game.id]; return n; });
      setDownloadProgress(prev => { const n = { ...prev }; delete n[game.id]; return n; });
    }
  }, [selectedVimmConsole, showToast, loadData, triggerHiddenAchievement, t]);

  // Debounced Vimm search — scoped to the currently selected console when available,
  // or global across all Vimm consoles otherwise.
  useEffect(() => {
    let stale = false;
    if (vimmSearch.trim().length < 2) {
      setVimmGames([]);
      setVimmLoading(false);
      return;
    }
    setVimmLoading(true);
    const timer = setTimeout(async () => {
      try {
        const data = await invoke<VimmGame[]>("search_vimm", {
          query: vimmSearch.trim(),
          consoleSlug: selectedVimmConsole?.id ?? null,
        });
        if (!stale) setVimmGames(data);
      } catch (e) {
        console.error("Vimm search failed:", e);
      } finally {
        if (!stale) setVimmLoading(false);
      }
    }, 400);
    return () => { stale = true; clearTimeout(timer); };
  }, [vimmSearch, selectedVimmConsole]);

  // ---- Actions ----
  // Mapping: standalone emulator ID → RetroArch core ID (for install choice)
  const RETROARCH_ALTERNATIVES: Record<string, string> = {
    mesen: "retroarch-nes",
    mgba: "retroarch-gba",
    snes9x: "retroarch-snes",
    project64: "retroarch-n64",
    melonds: "retroarch-nds",
    flycast: "retroarch-dc",
  };

  const handleInstall = async (id: string) => {
    // If standalone has a RetroArch alternative, show choice modal
    const raAlt = RETROARCH_ALTERNATIVES[id];
    if (raAlt && !installed.includes(id) && !installed.includes(raAlt)) {
      setInstallChoiceModal({ standalone: id, retroarch: raAlt });
      return;
    }
    doInstall(id);
  };

  /** Emulator updates in the daily log file (log_event → push_log). */
  const logUpdate = (level: "INFO" | "WARN" | "ERROR", message: string) => {
    invoke("log_event", { level, message: `Mises à jour émulateurs : ${message}` }).catch(() => {});
  };

  const doInstall = async (id: string) => {
    setInstallChoiceModal(null);
    setInstalling((prev) => [...prev, id]);
    showToast(t("emulators.downloading"), "info");
    try {
      await invoke("install_emulator", { emulatorId: id });
    } catch (err: any) {
      setInstalling((prev) => prev.filter((i) => i !== id));
      showToast(tl("toast.installFailed", { error: String(err) }), "error");
    }
  };

  const handleUninstall = async (id: string) => {
    try {
      await invoke("uninstall_emulator", { emulatorId: id });
      showToast(tl("toast.emulatorUninstalled"), "success");
      loadData();
    } catch (err: any) {
      showToast(tl("toast.uninstallFailed", { error: String(err) }), "error");
    }
  };

  /** Reinstalls an emulator at its latest version (uninstall, install, save the version). */
  const updateEmulator = async (update: { id: string; latest_version: string; download_url: string }) => {
    logUpdate("INFO", `${update.id} → ${update.latest_version}`);
    setInstalling((prev) => [...prev, update.id]);
    showToast(t("emulators.downloading"), "info");
    try {
      // One backend command: it keeps the saves and settings stored in the
      // emulator's folder, and puts the previous version back if it fails.
      // download_url is the file of the release that was found: without it the
      // catalog's older archive would be installed again.
      await invoke("update_emulator", { emulatorId: update.id, downloadUrl: update.download_url });
    } catch (err) {
      setInstalling((prev) => prev.filter((i) => i !== update.id));
      showToast(tl("toast.installFailed", { error: String(err) }), "error");
      logUpdate("ERROR", `${update.id} non mis à jour : ${err}`);
      // Still listed as an update to install, and its version is not recorded.
      throw err;
    }
    await invoke("save_emulator_version", { emulatorId: update.id, version: update.latest_version })
      .catch((err) => logUpdate("ERROR", `version de ${update.id} non enregistrée : ${err}`));
    setEmuUpdates(prev => prev.filter(u => u.id !== update.id));
  };

  /** "Install all updates": one emulator after the other (one download at a time). */
  const handleUpdateAllEmulators = async () => {
    const updates = [...emuUpdates];
    setUpdatingAll(true);
    logUpdate("INFO", `tout mettre à jour (${updates.length})`);
    showToast(t("updates.installingAll", { count: updates.length }), "info");
    try {
      for (const update of updates) await updateEmulator(update);
      showToast(t("updates.allInstalled", { count: updates.length }), "success");
      logUpdate("INFO", `installées : ${updates.map(u => u.id).join(", ")}`);
    } catch (err) {
      logUpdate("ERROR", `mise à jour groupée interrompue : ${err}`);
    } finally {
      setUpdatingAll(false);
    }
  };

  const handleDeleteRom = async (rom: RomFile) => {
    try {
      await invoke("delete_rom", { path: rom.path });
      showToast(tl("toast.romDeleted", { name: rom.name }), "success");
      loadData(); // This will trigger the reactive useEffect to update 'downloaded' state
    } catch (err: any) {
      showToast(tl("toast.deleteFailed", { error: String(err) }), "error");
    }
  };

  const handleClearCache = async () => {
    if (!confirm(tl("toast.confirmClearCache"))) return;
    try {
      await invoke("clear_cover_cache");
      clearCoverCache();
      showToast(tl("toast.cacheClearedRescan"), "success");
      await loadData();
      triggerHiddenAchievement("clear_covers");
    } catch (e: any) {
      showToast(tl("toast.error", { error: e.message }), "error");
    }
  };

  const handleExportConfig = async () => {
    try {
      const json: string = await invoke("export_config");
      const blob = new Blob([json], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `emuworld-backup-${new Date().toISOString().slice(0, 10)}.json`;
      a.click();
      URL.revokeObjectURL(url);
      showToast(tl("toast.exportSaved"), "success");
    } catch (e: any) {
      showToast(tl("toast.exportFailed", { error: String(e) }), "error");
    }
  };

  const handleImportConfig = async () => {
    const result = await open({ filters: [{ name: "JSON", extensions: ["json"] }], multiple: false });
    if (!result) return;
    try {
      const json: string = await invoke("read_text_file", { path: result as string });
      await invoke("import_config", { json });
      showToast(tl("toast.importDone"), "success");
      await loadData();
    } catch (e: any) {
      showToast(tl("toast.importFailed", { error: String(e) }), "error");
    }
  };

  const handleLaunch = async (rom: RomFile, entrySlot?: number) => {
    try {
      console.log("handleLaunch triggered for ROM:", rom);
      const emulator = catalog.find(e => e.console === rom.console);
      if (!emulator) {
        showToast(tl("toast.noEmulatorFor", { console: rom.console }), "error");
        return;
      }

      // Check if installed
      if (!installed.includes(emulator.id)) {
        showToast(tl("toast.installEmulatorFirst", { console: rom.console }), "info");
        setPage("catalog");
        setConsoleFilter(rom.console);
        setCategoryFilter(null); // Clear category filter to show the console
        return;
      }

      console.log("Found Emulator:", emulator.name, "(ID:", emulator.id, ") for console:", rom.console);
      const res: string = await invoke("launch_emulator", {
        emulatorId: emulator.id,
        romPath: rom.path || null,
        romName: rom.name || null,
        romConsole: rom.console || null,
        entrySlot: entrySlot ?? null,
      });
      console.log("Backend Launch Success:", res);
      updatePresence("playing", rom.name, rom.console);
      postActivity("game_started", rom.name, rom.console);
      setCurrentPlayingGame({ name: rom.name, console: rom.console });
      invoke("set_current_playing", { gameName: rom.name, console: rom.console });
      if (rom.name) {
        setLaunchSplash({ gameName: rom.name, console: rom.console });
        setTimeout(() => setLaunchSplash(null), 2500);
      }
      showToast(tl("toast.launching", { name: rom.name }), "success");
      if (rom.name) {
        invoke<string | null>("get_cover_url", { gameName: rom.name, console: rom.console })
          .then((coverUrl) => {
            invoke("discord_set_playing", { gameName: rom.name, console: rom.console, coverUrl: coverUrl || "" }).catch(() => {});
          })
          .catch(() => {
            invoke("discord_set_playing", { gameName: rom.name, console: rom.console, coverUrl: "" }).catch(() => {});
          });
      }
    } catch (err: any) {
      console.error("Launch Exception:", err);
      showToast(tl("toast.launchFailed", { error: String(err) }), "error");
    }
  };
  launchRef.current = handleLaunch;
  deleteRef.current = handleDeleteRom;

  const handleSaveConfig = async (newConfig: AppConfig) => {
    try {
      await invoke("save_config", { config: newConfig });
      setConfig(newConfig);
      showToast(tl("toast.settingsSaved"), "success");
      loadData();
    } catch (err: any) {
      showToast(tl("toast.saveFailed", { error: String(err) }), "error");
    }
  };

  const handleBrowseFolder = async (field: keyof AppConfig) => {
    const selected = await open({ directory: true });
    if (selected) {
      const newConfig = { ...config, [field]: selected as string };
      handleSaveConfig(newConfig);
      if (field === "roms_directory") triggerHiddenAchievement("change_roms_dir");
    }
  };



  const toggleLibraryCategory = (cat: string) => {
    setExpandedLibraryCategories(prev =>
      prev.includes(cat) ? prev.filter(c => c !== cat) : [...prev, cat]
    );
  };

  // ---- Derived data ----
  const consolesByCategory = catalog.reduce((acc, emu) => {
    if (!acc[emu.category]) acc[emu.category] = [];
    if (!acc[emu.category].includes(emu.console)) {
      acc[emu.category].push(emu.console);
    }
    return acc;
  }, {} as Record<string, string[]>);

  const installedCount = installed.length;

  const filteredCatalog = catalog.filter((emu) => {
    const matchesSearch =
      !search ||
      emu.name.toLowerCase().includes(search.toLowerCase()) ||
      emu.console.toLowerCase().includes(search.toLowerCase());
    const matchesCategory = !categoryFilter || emu.category === categoryFilter;
    const matchesConsole = !consoleFilter || emu.console === consoleFilter;
    return matchesSearch && matchesCategory && matchesConsole;
  });

  const filteredGames = roms.filter((g) => {
    const matchesSearch = !search || g.name.toLowerCase().includes(search.toLowerCase());
    const emu = catalog.find((e) => e.console === g.console);
    const matchesCategory = !categoryFilter || (emu && emu.category === categoryFilter);
    const matchesConsole = !consoleFilter || g.console === consoleFilter;
    if (!matchesSearch || !matchesCategory || !matchesConsole) return false;
    const entry = playtime.games[`${g.console}::${g.name}`];
    if (filterMode === "favorites" && !entry?.favorite) return false;
    if (filterMode === "unplayed" && entry?.launches) return false;
    if (filterMode === "rated" && !entry?.rating) return false;
    if (isSmartPlaylist(filterMode) && !matchesSmartPlaylist(filterMode, entry)) return false;
    if (collectionFilter) {
      const col = playtime.collections.find(c => c.name === collectionFilter);
      if (col && !col.games.includes(`${g.console}::${g.name}`)) return false;
    }
    return true;
  }).sort((a, b) => {
    const ea = playtime.games[`${a.console}::${a.name}`];
    const eb = playtime.games[`${b.console}::${b.name}`];
    switch (sortBy) {
      case "playtime": return (eb?.seconds ?? 0) - (ea?.seconds ?? 0);
      case "rating": return (eb?.rating ?? 0) - (ea?.rating ?? 0);
      case "last_played": return (eb?.last_played ?? "").localeCompare(ea?.last_played ?? "");
      case "launches": return (eb?.launches ?? 0) - (ea?.launches ?? 0);
      default: return a.name.localeCompare(b.name);
    }
  });

  // ---- Window controls ----
  const [appWindow, setAppWindow] = useState<ReturnType<typeof getCurrentWindow> | null>(null);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    try {
      const win = getCurrentWindow();
      setAppWindow(win);
      win.isFullscreen().then(setIsFullscreen).catch(() => {});
      win.isMaximized().then(setIsMaximized).catch(() => {});
    } catch {
      setAppWindow(null);
    }
  }, []);

  const minimize = () => appWindow?.minimize();
  const maximize = async () => {
    if (!appWindow) return;
    await appWindow.toggleMaximize();
    setIsMaximized(await appWindow.isMaximized());
  };
  const close = () => appWindow?.close();

  const toggleFullscreen = async () => {
    if (!appWindow) return;
    try {
      const current = await appWindow.isFullscreen();
      await appWindow.setFullscreen(!current);
      setIsFullscreen(!current);
    } catch (err) {
      console.error("Fullscreen error:", err);
    }
  };

  const enterBigPicture = useCallback(async () => {
    setBigPictureMode(true);
    if (appWindow) {
      try { await appWindow.setFullscreen(true); setIsFullscreen(true); } catch (_) {}
    }
  }, [appWindow]);
  enterBigPictureRef.current = enterBigPicture;

  const exitBigPicture = useCallback(async () => {
    setBigPictureMode(false);
    if (appWindow) {
      try { await appWindow.setFullscreen(false); setIsFullscreen(false); } catch (_) {}
    }
  }, [appWindow]);

  useEffect(() => {
    if (bigPictureMode) {
      setBpSelectedIndex(0);
      setBpConsoleFilter(null);
    }
    setBpLobbyFocus(false);
  }, [bigPictureMode]);

  const bpRoms = bpConsoleFilter ? roms.filter(r => r.console === bpConsoleFilter) : roms;
  const bpConsoles = [...new Set(roms.map(r => r.console))].sort();

  // ─── v3 home (HomePage.tsx): data computed from what is already loaded ───
  const homeRecent = recentGames(roms, playtime.games, 7);
  const homeDayIndex = Math.abs(new Date().toISOString().slice(0, 10).split("").reduce((a, c) => ((a << 5) - a + c.charCodeAt(0)) | 0, 0));
  const homeGameOfTheDay = roms.length > 0 ? roms[homeDayIndex % roms.length] : null;
  const homeResume = homeRecent[0]
    ? { rom: homeRecent[0].rom, seconds: homeRecent[0].seconds, lastPlayed: homeRecent[0].lastPlayed, kind: "resume" as const }
    : homeGameOfTheDay
      ? { rom: homeGameOfTheDay, seconds: playtime.games[`${homeGameOfTheDay.console}::${homeGameOfTheDay.name}`]?.seconds ?? 0, lastPlayed: null, kind: "gameOfTheDay" as const }
      : null;
  const homeFriends = user
    ? friendsOnline(
        friends.map(f => {
          const otherId = f.requester_id === user.id ? f.addressee_id : f.requester_id;
          return { id: otherId, name: f.profile?.username || t("friendsUi.anonymous"), avatarUrl: f.profile?.avatar_url ?? null };
        }),
        friendPresences,
        Date.now(),
      ).map(({ friend, playing }) => ({ ...friend, playing }))
    : null;
  const homeChallenges = challengeItems
    .filter((i) => i.challenge.rhythm !== "month")
    .map(({ challenge, value }) => ({
      key: challenge.key,
      when: t(`challenges2.rhythm.${challenge.rhythm}`),
      ...describeChallenge(challenge, t, formatHomePlaytime),
      progressText: challengeProgressText(challenge, value, formatHomePlaytime),
      value,
      goal: challenge.goal,
    }));
  /** Opens one console of the library (its manufacturer, then the console). */
  const openLibraryConsole = (name: string) => {
    const category = Object.entries(consolesByCategory).find(([, cons]) => cons.includes(name))?.[0] ?? null;
    setPage("library");
    setCategoryFilter(category);
    setConsoleFilter(name);
  };

  // ─── v3 library: filters as pill tabs, the rest of the tools on the right ───
  const libraryMainFilters = ["all", "favorites", "unplayed", "rated"] as const;
  const libraryFilterKeys: Record<(typeof libraryMainFilters)[number], string> = { all: "library.filterAll", favorites: "library.filterFavorites", unplayed: "library.filterUnplayed", rated: "library.filterRated" };
  const libraryToolbar = (
    <div className="library-toolbar">
      <div className="v3-tabs" role="tablist" aria-label={t("library.filters")}>
        {libraryMainFilters.map(f => (
          <button key={f} role="tab" aria-selected={filterMode === f} className={`v3-tabs__item gamepad-nav-item${filterMode === f ? " active" : ""}`} onClick={() => setFilterMode(f)}>
            {t(libraryFilterKeys[f])}
          </button>
        ))}
      </div>
      <select
        className="library-sort-select gamepad-nav-item"
        aria-label={t("library.smartPlaylists")}
        value={isSmartPlaylist(filterMode) ? filterMode : ""}
        onChange={(e) => setFilterMode((e.target.value || "all") as typeof filterMode)}
      >
        <option value="">{t("library.smartPlaylists")}</option>
        {SMART_PLAYLISTS.map(p => (
          <option key={p} value={p}>
            {t(`library.smart.${p}`)} ({roms.filter(r => matchesSmartPlaylist(p, playtime.games[`${r.console}::${r.name}`])).length})
          </option>
        ))}
      </select>
      <select className="library-sort-select gamepad-nav-item" aria-label={t("toolbar.collections")} value={collectionFilter ?? ""} onChange={(e) => setCollectionFilter(e.target.value || null)}>
        <option value="">{t("toolbar.collections")}</option>
        {playtime.collections.map(c => (
          <option key={c.name} value={c.name}>{c.name} ({c.games.length})</option>
        ))}
      </select>
      <div className="library-toolbar__right">
        <select className="library-sort-select gamepad-nav-item" aria-label={t("library.sortBy")} value={sortBy} onChange={(e) => setSortBy(e.target.value as typeof sortBy)}>
          <option value="name">{t("library.sortName")}</option>
          <option value="playtime">{t("library.sortPlaytime")}</option>
          <option value="rating">{t("library.sortRating")}</option>
          <option value="last_played">{t("library.sortLastPlayed")}</option>
          <option value="launches">{t("library.sortLaunches")}</option>
        </select>
        <button className={`btn btn--ghost btn--sm gamepad-nav-item ${viewMode === "grid" ? "btn--active" : ""}`} onClick={() => setViewMode("grid")} title={t("toolbar.gridView")} aria-label={t("toolbar.gridView")}>
          <LayoutGrid size={14} />
        </button>
        <button className={`btn btn--ghost btn--sm gamepad-nav-item ${viewMode === "list" ? "btn--active" : ""}`} onClick={() => setViewMode("list")} title={t("toolbar.listView")} aria-label={t("toolbar.listView")}>
          <List size={14} />
        </button>
        <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={() => setShowCollectionModal(true)} title={t("toolbar.manageCollections")} aria-label={t("toolbar.manageCollections")}>
          <Package size={14} />
        </button>
        <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={async () => {
          const all = await invoke<{ game_name: string; console: string; screenshots: { path: string; data_url: string }[] }[]>("get_all_screenshots");
          setAllScreenshots(all);
          setShowAllScreenshots(true);
        }} title={t("toolbar.screenshots")} aria-label={t("toolbar.screenshots")}>
          <Camera size={14} />
        </button>
        <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={() => loadData()} title={t("toolbar.refresh")} aria-label={t("toolbar.refresh")}>
          <RefreshCw size={14} />
        </button>
        <button className="btn btn--primary btn--sm gamepad-nav-item" onClick={() => handleImportRom("Mixed")}>
          <Download size={14} /> {t("library.importRom")}
        </button>
      </div>
    </div>
  );

  // ─── v3 navigation: section bar + tabs (src/navigation.tsx) ───
  // Same side effects as the old sidebar buttons (reset filters, load data).
  const navigateTo = (p: Page) => {
    switch (p) {
      case "catalog": setConsoleFilter(null); setCategoryFilter(null); break;
      case "library": case "installed": setConsoleFilter(null); break;
      case "store": setStoreConsoleFilter(null); break;
      case "leaderboard": loadLeaderboard(); break;
      case "challenges": loadSessionLog(); break;
      case "friends": loadFriends(); break;
      case "lobby": loadLobbyInvites(); break;
      case "backup": invoke<typeof localSaves>("scan_local_saves").then(setLocalSaves).catch(() => {}); break;
      default: break;
    }
    setPage(p);
  };
  navigateToRef.current = navigateTo;
  const incomingRequests = pendingRequests.filter(f => f.addressee_id === user?.id).length;
  const userName = profile?.username || user?.email?.split("@")[0] || "";
  const topBar = (
    <header className="v3-topbar">
      <div className="v3-topbar__row">
        <Dock page={page} navigate={navigateTo} t={t} badges={{ social: incomingRequests + lobbyInvites.length }} />
        <div className="v3-topbar__user">
          <button className="v3-topbar__bp gamepad-nav-item" onClick={enterBigPicture} title={t("toolbar.bigPicture")} aria-label={t("toolbar.bigPicture")}>
            <Maximize2 size={18} />
          </button>
          {user ? (
            <button
              className="v3-user gamepad-nav-item"
              onClick={() => { setNewPseudo(profile?.username || ""); setShowAccountModal(true); }}
              aria-label={t("sidebar.accountSettings")}
              title={`${userName} — ${achievementRank.rank} ${achievementRank.count}/${achievementRank.total}`}
            >
              <span className="v3-avatar v3-ring">
                {profile?.avatar_url
                  ? <img src={`${profile.avatar_url}${avatarCacheKey ? `?v=${avatarCacheKey}` : ""}`} alt={t("sidebar.avatar")} />
                  : userName.slice(0, 2).toUpperCase() || <UserIcon size={20} />}
              </span>
              <span className="v3-user__rank" aria-hidden="true">{achievementRank.icon}</span>
            </button>
          ) : (
            <button className="v3-login gamepad-nav-item" onClick={() => setShowLoginModal(true)}>
              <LogIn size={16} />
              <span>{t("sidebar.loginSignUp")}</span>
            </button>
          )}
        </div>
      </div>
      <SectionTabs
        page={page}
        navigate={navigateTo}
        t={t}
        counts={{ library: roms.length, catalog: catalog.length, installed: installedCount, store: storeRoms.length }}
      />
    </header>
  );

  // The lobby panel: floating over the app, or the open lobby of the Lobbies page.
  const renderLobbyPanel = (variant: "floating" | "page") => currentLobby && (
    <LobbyPanel
      variant={variant}
      lobby={currentLobby}
      userId={user?.id ?? null}
      friends={shareFriends}
      myRomName={findLobbyRom(roms, currentLobby)?.name ?? null}
      busy={lobbyBusy}
      method={hostAwaitingCode ?? parseNetplayCode(currentLobby.netplay_code)?.method ?? null}
      hostCode={parseNetplayCode(currentLobby.netplay_code)?.host_code ?? null}
      awaitingHostCode={hostAwaitingCode !== null}
      onPublishCode={publishHostCode}
      inviteButtons={bigPictureMode}
      chat={user && (
        <LobbyChat
          lobbyId={currentLobby.id}
          userId={user.id}
          names={Object.fromEntries((currentLobby.members || []).map(m => [m.user_id, m.profile?.username || ""]))}
          api={lobbyChatApi}
          t={t}
          onLog={lobbyLog}
        />
      )}
      t={t}
      onInvite={handleInviteToLobby}
      onReady={handleReadyLobby}
      onLaunch={handleLaunchLobby}
      onJoin={() => { if (currentLobby) joinLobbyGame(currentLobby); }}
      onLeave={handleLeaveLobby}
      onGetGame={() => { setBigPictureMode(false); setPage("store"); }}
    />
  );
  const declineLobbyInvite = async (lobbyId: string) => {
    await supabase.from("lobby_members").delete().eq("lobby_id", lobbyId).eq("user_id", user?.id);
    lobbyLog("INFO", `invitation au lobby ${lobbyId} refusée`);
    loadLobbyInvites();
  };

  // Lobby (invitations + panel) and toasts: shown in the app and in Big Picture.
  const lobbyUi = (
    <>
        {!currentLobby && lobbyInvites.length > 0 && (
          <motion.div className="lobby-panel" initial={{ opacity: 0, x: 20 }} animate={{ opacity: 1, x: 0 }}>
            <div className="lobby-panel__header">
              <h3>🎮 {t("lobby.title")}</h3>
            </div>
            {lobbyInvites.map(inv => (
              <div key={inv.id} className="lobby-panel__game" style={{ marginBottom: 8 }}>
                {t("lobby.invitedBy", { friend: inv.host_profile?.username || t("lobby.player") })}
                <div><small>{inv.game_name} ({inv.game_console})</small></div>
                <div style={{ display: "flex", gap: 6, marginTop: 6 }}>
                  <button className="btn btn--success btn--sm" onClick={() => handleJoinLobby(inv.id)}>{t("versus.accept")}</button>
                  <button className="btn btn--ghost btn--sm" onClick={() => declineLobbyInvite(inv.id)}>{t("versus.decline")}</button>
                </div>
              </div>
            ))}
          </motion.div>
        )}

        {renderLobbyPanel("floating")}
    </>
  );
  const toastsUi = (
        <div className="toasts">
          <AnimatePresence>
            {toasts.map((t) => (
              <motion.div key={t.id} initial={{ opacity: 0, x: 20 }} animate={{ opacity: 1, x: 0 }} exit={{ opacity: 0, x: 20 }} className={`toast toast--${t.type}`}>
                {t.type === "success" && <CheckCircle size={14} />}
                {t.type === "error" && <AlertCircle size={14} />}
                {t.message}
              </motion.div>
            ))}
          </AnimatePresence>
        </div>
  );

  if (bigPictureMode) {
    return (
      <div className="big-picture">
        <div className="big-picture__header">
          <div className="big-picture__logo"><img src={appIcon} alt="" className="app-logo" /> EmuWorld</div>
          <Clock />
          <button className="big-picture__exit" onClick={exitBigPicture}>
            <X size={20} /> ESC
          </button>
        </div>

        {!bpConsoleFilter ? (
          <div className="big-picture__consoles">
            <h2 className="big-picture__section-title">{t("nav.library")}</h2>
            <div className="big-picture__console-grid">
              {bpConsoles.map((con, i) => {
                const count = roms.filter(r => r.console === con).length;
                return (
                  <motion.button
                    key={con}
                    className={`big-picture__console-card gamepad-nav-item ${bpSelectedIndex === i ? "big-picture__console-card--focused" : ""}`}
                    style={consoleHueStyle(con)}
                    onClick={() => { setBpConsoleFilter(con); setBpSelectedIndex(0); }}
                    whileHover={{ scale: 1.05 }}
                    whileTap={{ scale: 0.95 }}
                  >
                    <ConsoleLogo name={con} size={48} />
                    <span className="big-picture__console-name">{con}</span>
                    <span className="big-picture__console-count v3-pill">{t(count === 1 ? "library.gameCountOne" : "library.gameCountMany", { count })}</span>
                  </motion.button>
                );
              })}
            </div>
          </div>
        ) : (
          <div className="big-picture__games">
            <div className="big-picture__breadcrumb">
              <button className="big-picture__back gamepad-nav-item" onClick={() => { setBpConsoleFilter(null); setBpSelectedIndex(0); }}>
                ← {t("nav.library")}
              </button>
              <span className="big-picture__current-console">
                <ConsoleLogo name={bpConsoleFilter} size={44} /> {bpConsoleFilter}
              </span>
              <span className="big-picture__game-count">{t(bpRoms.length === 1 ? "library.gameCountOne" : "library.gameCountMany", { count: bpRoms.length })}</span>
            </div>
            <div className="big-picture__game-grid">
              {bpRoms.map((rom, i) => (
                <BigPictureCard
                  key={rom.path}
                  rom={rom}
                  // Item 0 of the pad's grid is the back button above the games.
                  focused={bpSelectedIndex === i + 1}
                  entry={playtime.games[`${rom.console}::${rom.name}`]}
                  onLaunch={() => handleLaunch(rom)}
                  onChooseCover={() => setCoverPickerRom(rom)}
                />
              ))}
            </div>
          </div>
        )}

        <div className="big-picture__footer">
          <div className="big-picture__hints">
            <span className="bp-hint"><span className="v3-key">A</span>{t("gamepad.confirm")}</span>
            <span className="bp-hint"><span className="v3-key">B</span>{bpLobbyFocus ? t("bigPicture.backToGames") : t("gamepad.back")}</span>
            {bpConsoleFilter && !bpLobbyFocus && (
              <>
                <span className="bp-hint"><span className="v3-key">X</span>{t("coverPicker.menu")}</span>
                <span className="bp-hint"><span className="v3-key">Y</span>{t("bigPicture.createLobby")}</span>
              </>
            )}
            {(currentLobby || lobbyInvites.length > 0) && !bpLobbyFocus && (
              <span className="bp-hint"><span className="v3-key v3-key--wide">Start</span>{t("bigPicture.lobby")}</span>
            )}
            <span className="bp-hint"><span className="v3-key v3-key--wide">F11 / ESC</span>{t("bigPicture.exit")}</span>
          </div>
        </div>

        {/* Inside .big-picture: its stacking context sits above the app's overlays. */}
        <div className={`bp-lobby ${bpLobbyFocus ? "bp-lobby--focused" : ""}`}>{lobbyUi}</div>
        {toastsUi}
        {coverPickerRom && (
          <CoverPicker rom={coverPickerRom} t={t} onClose={closeCoverPicker} onNotify={showToast} />
        )}
      </div>
    );
  }

  return (
    <>
      <div className="titlebar" data-tauri-drag-region onDoubleClick={maximize}>
        <div className="titlebar__logo" data-tauri-drag-region>
          <img src={appIcon} alt="" className="titlebar__logo-icon app-logo" />
          <span data-tauri-drag-region>EmuWorld</span>
        </div>
        <Clock />
        <span className="titlebar__version" data-tauri-drag-region>{appVersion ? `v${appVersion}` : ""}</span>
        {updateAvailable && (
          <button
            className="titlebar__update"
            onClick={handleInstallUpdate}
            disabled={updateStatus === "downloading"}
            title={t("titlebar.updateAvailable", { version: updateAvailable.version })}
          >
            {updateStatus === "downloading" ? (
              <>
                <span className="spinner" />
                {updateProgress.total
                  ? `${Math.round((updateProgress.done / updateProgress.total) * 100)}%`
                  : t("titlebar.downloading")}
              </>
            ) : updateStatus === "ready" ? (
              <>{t("titlebar.restarting")}</>
            ) : updateStatus === "error" ? (
              <>{t("titlebar.failedRetry")}</>
            ) : (
              <>✨ Mise à jour {updateAvailable.version}</>
            )}
          </button>
        )}
        <div className="titlebar__controls">
          <button className="titlebar__btn" onClick={minimize} title={t("titlebar.minimize")}><Minus size={14} /></button>
          <button className="titlebar__btn" onClick={toggleFullscreen} title={isFullscreen ? t("titlebar.exitFullscreen") : t("titlebar.fullscreen")}>
            {isFullscreen ? <Minimize2 size={14} /> : <Maximize2 size={14} />}
          </button>
          <button className="titlebar__btn titlebar__btn--close" onClick={close} title={t("titlebar.close")}><X size={14} /></button>
        </div>
      </div>

      <div className="app">
        {topBar}

        <main className="main-content" ref={mainContentRef} data-page={page}>
          <AnimatePresence mode="wait">
            <motion.div
              key={page}
              initial={{ opacity: 0, y: 10 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -10 }}
              transition={{ duration: 0.2 }}
            >
              <div className="main-content__header">
                <div>
                  <h1 className="main-content__title">
                    {page === "discover" && t("nav.discover")}
                    {page === "catalog" && t("header.emulators")}
                    {page === "library" && (consoleFilter ?? categoryFilter ?? t("header.library"))}
                    {page === "installed" && t("header.installedEmulators")}
                    {page === "store" && (storeMode === "vimm" ? "Vimm's Lair" : "RetroGameSets")}
                    {page === "settings" && t("header.settings")}
                    {page === "leaderboard" && t("header.leaderboard")}
                    {page === "friends" && t("header.friends")}
                    {page === "stats" && t("header.stats")}
                    {page === "challenges" && t("nav.challenges")}
                    {page === "wrap" && t("sidebar.monthlyWrap")}
                    {page === "backup" && t("header.backup")}
                    {page === "controller" && t("header.controller")}
                  </h1>
                  <p className="main-content__subtitle">
                    {page === "catalog" && (
                      search.trim().length >= 2
                        ? t(filteredCatalog.length === 1 ? "library.resultsForOne" : "library.resultsForMany", { count: filteredCatalog.length, query: search })
                        : consoleFilter
                          ? t(filteredCatalog.length === 1 ? "library.emusForOne" : "library.emusForMany", { count: filteredCatalog.length, console: consoleFilter })
                          : categoryFilter
                            ? t("library.pickConsoleIn", { manufacturer: categoryFilter })
                            : t(catalog.length === 1 ? "library.emusPickOne" : "library.emusPickMany", { count: catalog.length })
                    )}
                    {page === "store" && storeMode === "vimm" && (
                      vimmSearch.trim().length >= 2
                        ? (selectedVimmConsole
                          ? t(vimmGames.length === 1 ? "store.subResultsOnOne" : "store.subResultsOnMany", { count: vimmGames.length, console: selectedVimmConsole.name })
                          : t(vimmGames.length === 1 ? "store.subResultsOne" : "store.subResultsMany", { count: vimmGames.length }))
                        : selectedVimmConsole
                          ? t("store.subSearchConsole", { console: selectedVimmConsole.name })
                          : t("store.subSearchOrPick")
                    )}
                    {page === "store" && storeMode === "rgs" && (selectedRgsConsoleName ? t(rgsLiens.length === 1 ? "store.subPacksOne" : "store.subPacksMany", { count: rgsLiens.length, console: selectedRgsConsoleName }) : selectedConstructeurName ? t(rgsConsoles.length === 1 ? "library.consoleCountOne" : "library.consoleCountMany", { count: rgsConsoles.length }) : t("store.subBrowse"))}
                    {page === "library" && (
                      consoleFilter
                        ? <span className="library-pills">
                            <span className="v3-pill library-pills__count" style={consoleHue(consoleFilter) !== null ? ({ "--console-hue": consoleHue(consoleFilter) } as React.CSSProperties) : undefined}>
                              {t(filteredGames.length === 1 ? "library.gameCountOne" : "library.gameCountMany", { count: filteredGames.length })}
                            </span>
                            <span className="v3-pill">{t("library.playedTotal", { time: formatHomePlaytime(roms.filter(r => r.console === consoleFilter).reduce((sum, r) => sum + (playtime.games[`${r.console}::${r.name}`]?.seconds ?? 0), 0)) })}</span>
                          </span>
                        : categoryFilter
                          ? t("library.pickConsoleIn", { manufacturer: categoryFilter })
                          : t(roms.length === 1 ? "library.gamesPickOne" : "library.gamesPickMany", { count: roms.length })
                    )}
                    {page === "installed" && t(installedCount === 1 ? "subtitle.installedCountOne" : "subtitle.installedCountMany", { count: installedCount })}
                    {page === "settings" && t("subtitle.settings")}
                    {page === "leaderboard" && t("subtitle.leaderboard")}
                    {page === "friends" && `${friends.length} ${t("nav.friends").toLowerCase()}`}
                    {page === "stats" && t("subtitle.stats")}
                    {page === "challenges" && t(challengeItems.length === 1 ? "subtitle.challengesOne" : "subtitle.challengesMany", { count: challengeItems.length })}
                    {page === "wrap" && t("subtitle.wrap")}
                    {page === "backup" && t("subtitle.backup")}
                    {page === "controller" && (gamepadActive ? t("subtitle.controllerConnected") : t("subtitle.controllerNone"))}
                  </p>
                </div>
                <div className="main-content__actions">
                  {page === "store" && pendingImportConsole && (
                    <button className="btn btn--primary btn--glow gamepad-nav-item" onClick={() => handleImportRom(pendingImportConsole)}>
                      <CheckCircle size={14} /> {t("store.finalizeDownload", { console: pendingImportConsole })}
                    </button>
                  )}
                  {(page === "catalog" || page === "library" || page === "store") && (
                    <>
                      <div className="search-bar">
                        {page === "store" && storeSearch !== debouncedStoreSearch ? (
                          <RefreshCw size={16} className="search-bar__icon animate-spin" />
                        ) : (
                          <Search size={16} className="search-bar__icon" />
                        )}
                        <input
                          className="search-bar__input gamepad-nav-item"
                          placeholder={page === "store" ? t("toolbar.searchStore") : t("toolbar.search")}
                          value={page === "store" ? storeSearch : search}
                          onChange={(e) => {
                            if (page === "store") setStoreSearch(e.target.value);
                            else setSearch(e.target.value);
                          }}
                        />
                      </div>
                    </>
                  )}
                </div>
              </div>

              {page === "catalog" && (() => {
                const renderEmuCard = (emu: EmulatorInfo) => (
                  <motion.div key={emu.id} className="emu-card" data-emu-id={emu.id}>
                    <div className="emu-card__header">
                      <div className="emu-card__icon"><EmuLogo id={emu.id} consoleName={emu.console} size={40} /></div>
                      <div className="emu-card__info">
                        <div className="emu-card__name">{emu.name}</div>
                        <div className="emu-card__console">{emu.console}</div>
                      </div>
                      {installed.includes(emu.id) && (
                        <div className="emu-card__status emu-card__status--installed">
                          <CheckCircle size={12} /> {t("emulator.installed")}
                        </div>
                      )}
                    </div>
                    <p className="emu-card__desc">{emu.description}</p>
                    <div className="emu-card__actions">
                      {installed.includes(emu.id) ? (
                        <>
                          <button className="btn btn--success btn--sm" onClick={() => handleLaunch({ name: "", path: "", console: emu.console, extension: "", size: 0 })}><Play size={12} /> {t("emulator.launch")}</button>
                          <button className="btn btn--danger btn--sm" onClick={() => handleUninstall(emu.id)}><Trash2 size={12} /> {t("emulators.uninstall")}</button>
                        </>
                      ) : (
                        <button className="btn btn--primary btn--sm" onClick={() => handleInstall(emu.id)} disabled={installing.includes(emu.id)}>
                          {installing.includes(emu.id) ? <><span className="spinner" /> {t("emulator.installing")}</> : <><Download size={12} /> {t("emulator.install")}</>}
                        </button>
                      )}
                      <a href={emu.website} target="_blank" rel="noreferrer" className="btn btn--ghost btn--sm"><ExternalLink size={12} /> {t("emulator.website")}</a>
                    </div>
                  </motion.div>
                );

                return (
                  <div className="catalog-content">
                    {/* Breadcrumb */}
                    <div className="rgs-breadcrumb">
                      <button
                        className={`rgs-breadcrumb__item gamepad-nav-item ${!categoryFilter && !consoleFilter ? "rgs-breadcrumb__item--active" : ""}`}
                        onClick={() => { setCategoryFilter(null); setConsoleFilter(null); }}
                      >
                        <Globe size={14} /> {t("library.allManufacturers")}
                      </button>
                      {categoryFilter && (
                        <>
                          <ChevronRight size={14} className="rgs-breadcrumb__sep" />
                          <button
                            className={`rgs-breadcrumb__item gamepad-nav-item ${!consoleFilter ? "rgs-breadcrumb__item--active" : ""}`}
                            onClick={() => setConsoleFilter(null)}
                          >
                            {categoryFilter}
                          </button>
                        </>
                      )}
                      {consoleFilter && (
                        <>
                          <ChevronRight size={14} className="rgs-breadcrumb__sep" />
                          <span className="rgs-breadcrumb__item rgs-breadcrumb__item--active">
                            {consoleFilter}
                          </span>
                        </>
                      )}
                    </div>

                    {/* ---- Continue playing (only on landing, no search / no drill-down) ---- */}
                    {!categoryFilter && !consoleFilter && search.trim().length < 2 && (() => {
                      const favEntry = Object.values(playtime.games).find((g) => g.favorite);
                      const favRom = favEntry ? roms.find((r) => r.console === favEntry.console && r.name === favEntry.name) : undefined;
                      const recent = Object.values(playtime.games)
                        .filter((g) => g.last_played)
                        .sort((a, b) => (b.last_played || "").localeCompare(a.last_played || ""))
                        .slice(0, favEntry ? 4 : 3)
                        .map((g) => ({ entry: g, rom: roms.find((r) => r.console === g.console && r.name === g.name) }))
                        .filter((x) => x.rom) as { entry: GameEntry; rom: RomFile }[];
                      const recentWithoutFav = recent.filter((x) => !(favEntry && x.entry.console === favEntry.console && x.entry.name === favEntry.name)).slice(0, 3);
                      if (!favRom && recentWithoutFav.length === 0) return null;
                      return (
                        <div className="continue-playing">
                          <div className="continue-playing__header">
                            <h2 className="continue-playing__title">{t("home.jumpBackIn")}</h2>
                            <span className="continue-playing__sub">{t("home.jumpBackInSub")}</span>
                          </div>
                          <div className="continue-playing__row">
                            {favRom && (
                              <GameCard
                                key={`fav-${favRom.console}::${favRom.name}`}
                                rom={favRom}
                                onLaunch={launchFromCard}
                                onDelete={deleteFromCard}
                                entry={playtime.games[`${favRom.console}::${favRom.name}`]}
                                onToggleFavorite={handleToggleFavorite}
                                onOpenRA={handleOpenRaModal}
                                onRate={handleSetRating}
                                onNotes={handleOpenNotes}
                                onContextMenu={openRomMenu}
                                onChooseCover={chooseCoverFromCard}
                              />
                            )}
                            {recentWithoutFav.map(({ rom }) => (
                              <GameCard
                                key={`recent-${rom.console}::${rom.name}`}
                                rom={rom}
                                onLaunch={launchFromCard}
                                onDelete={deleteFromCard}
                                entry={playtime.games[`${rom.console}::${rom.name}`]}
                                onToggleFavorite={handleToggleFavorite}
                                onOpenRA={handleOpenRaModal}
                                onRate={handleSetRating}
                                onNotes={handleOpenNotes}
                                onContextMenu={openRomMenu}
                                onChooseCover={chooseCoverFromCard}
                              />
                            ))}
                          </div>
                        </div>
                      );
                    })()}

                    {search.trim().length >= 2 ? (
                      /* ---- Global search bypasses drill-down ---- */
                      <>
                        <div className="emu-grid">{filteredCatalog.map(renderEmuCard)}</div>
                        {filteredCatalog.length === 0 && (
                          <div className="empty-state">
                            <div className="empty-state__icon">🔍</div>
                            <div className="empty-state__title">No emulators match "{search}"</div>
                          </div>
                        )}
                      </>
                    ) : !categoryFilter ? (
                      /* ---- Manufacturer grid ---- */
                      <div className="rgs-console-grid">
                        {Object.entries(consolesByCategory).map(([category, cons]) => {
                          const emuCount = catalog.filter((e) => e.category === category).length;
                          return (
                            <motion.div
                              key={category}
                              className="rgs-console-card"
                              whileHover={{ scale: 1.03, y: -4 }}
                              whileTap={{ scale: 0.97 }}
                              onClick={() => setCategoryFilter(category)}
                            >
                              <div className="rgs-console-card__img">
                                <div className="vimm-console-card__fallback">
                                  <BrandLogo brand={category} size={56} />
                                </div>
                              </div>
                              <div className="rgs-console-card__info">
                                <div className="rgs-console-card__name">{category}</div>
                                <div className="rgs-console-card__meta">
                                  {t("emulators.consoleEmuCount", { consoles: cons.length, emus: emuCount })}
                                </div>
                              </div>
                            </motion.div>
                          );
                        })}
                      </div>
                    ) : !consoleFilter ? (
                      /* ---- Console grid for the selected manufacturer ---- */
                      <div className="rgs-console-grid">
                        {(consolesByCategory[categoryFilter] || []).sort().map((con) => {
                          const count = catalog.filter((e) => e.console === con).length;
                          return (
                            <motion.div
                              key={con}
                              className="rgs-console-card"
                              style={consoleHueStyle(con)}
                              whileHover={{ scale: 1.03, y: -4 }}
                              whileTap={{ scale: 0.97 }}
                              onClick={() => setConsoleFilter(con)}
                            >
                              <div className="rgs-console-card__img">
                                <div className="vimm-console-card__fallback">
                                  <ConsoleLogo name={con} />
                                </div>
                              </div>
                              <div className="rgs-console-card__info">
                                <div className="rgs-console-card__name">{con}</div>
                                <div className="rgs-console-card__meta">
                                  {count} emulator{count > 1 ? "s" : ""}
                                </div>
                              </div>
                            </motion.div>
                          );
                        })}
                      </div>
                    ) : (
                      /* ---- Emulator grid for the selected console ---- */
                      <>
                        <div className="emu-grid">{filteredCatalog.map(renderEmuCard)}</div>
                        {filteredCatalog.length === 0 && (
                          <div className="empty-state">
                            <div className="empty-state__icon">🔍</div>
                            <div className="empty-state__title">{t("library.noEmulatorsFor", { console: consoleFilter })}</div>
                          </div>
                        )}
                      </>
                    )}
                  </div>
                );
              })()}

              {page === "store" && (<>
                <div className="store-source-toggle">
                  <button
                    className={`store-source-toggle__btn gamepad-nav-item ${storeMode === "vimm" ? "store-source-toggle__btn--active" : ""}`}
                    onClick={() => setStoreMode("vimm")}
                  >
                    🎮 {t("store.singleGames")} (Vimm's Lair)
                  </button>
                  <button
                    className={`store-source-toggle__btn gamepad-nav-item ${storeMode === "rgs" ? "store-source-toggle__btn--active" : ""}`}
                    onClick={() => setStoreMode("rgs")}
                  >
                    📦 {t("store.fullPacks")} (RetroGameSets)
                  </button>
                </div>
                {storeMode === "vimm" && (
                  <div className="store-hint">💡 {t("store.rgsHint")}</div>
                )}
              </>)}

              {page === "store" && storeMode === "vimm" && (
                <div className="rgs-page">
                  {/* Breadcrumb */}
                  <div className="rgs-breadcrumb">
                    <button
                      className={`rgs-breadcrumb__item gamepad-nav-item ${!selectedVimmConsole ? 'rgs-breadcrumb__item--active' : ''}`}
                      onClick={() => {
                        setSelectedVimmConsole(null);
                        setVimmGames([]);
                        setVimmSearch("");
                      }}
                    >
                      <Globe size={14} /> {t("storeUi.allConsoles")}
                    </button>
                    {selectedVimmConsole && (
                      <>
                        <ChevronRight size={14} className="rgs-breadcrumb__sep" />
                        <span className="rgs-breadcrumb__item rgs-breadcrumb__item--active">
                          {selectedVimmConsole.name}
                        </span>
                      </>
                    )}
                  </div>

                  {/* Search bar — always visible, scoped to the current console if one is picked */}
                  <div className="rgs-search-header">
                    <div className="search-bar search-bar--glow">
                      <Search size={18} className="search-bar__icon" />
                      <input
                        type="text"
                        className="search-bar__input gamepad-nav-item"
                        placeholder={selectedVimmConsole
                          ? t("storeUi.searchVimmOn", { console: selectedVimmConsole.name })
                          : t("storeUi.searchVimm")}
                        value={vimmSearch}
                        onChange={(e) => setVimmSearch(e.target.value)}
                        autoFocus
                      />
                      {vimmLoading && <RefreshCw size={14} className="animate-spin text-cyan" />}
                    </div>
                  </div>

                  {vimmSearch.trim().length >= 2 ? (
                    /* ---- Search results: text list (no covers) ---- */
                    vimmLoading ? (
                      <div className="empty-state">
                        <RefreshCw size={48} className="animate-spin" />
                        <h3 className="empty-state__title">{t("storeUi.searchingVimm")}</h3>
                      </div>
                    ) : vimmGames.length > 0 ? (
                      <div className="rgs-folder-view">
                        <div className="rgs-folder-header">
                          <div className="rgs-folder-count">{t("storeUi.resultsCount", { count: vimmGames.length })}</div>
                        </div>
                        <div className="rgs-files-grid">
                          {vimmGames.map((game, idx) => (
                            <motion.div
                              key={game.id}
                              className="rgs-file-row vimm-game-row"
                              initial={{ opacity: 0, x: -10 }}
                              animate={{ opacity: 1, x: 0 }}
                              transition={{ delay: Math.min(idx * 0.01, 0.5) }}
                            >
                              <div className="rgs-file-name" title={game.name}>{game.name}</div>
                              <div className="rgs-file-meta">
                                {game.console_name && <span className="vimm-tag vimm-tag--console">{game.console_name}</span>}
                                {game.region && <span className="vimm-tag vimm-tag--region">{game.region}</span>}
                                {game.version && <span className="vimm-tag vimm-tag--version">v{game.version}</span>}
                                {game.size && <span className="vimm-tag vimm-tag--size">{game.size}</span>}
                              </div>
                              <button
                                className={`btn btn--sm gamepad-nav-item ${downloading.includes(game.id) ? 'btn--loading' : 'btn--primary'}`}
                                onClick={() => handleOpenVimmGame(game)}
                                disabled={downloading.includes(game.id)}
                              >
                                {downloading.includes(game.id) ? (
                                  downloadProgress[game.id]?.status === "extracting" ? (
                                    <><RefreshCw size={12} className="animate-spin" /> {t("store.extracting")}</>
                                  ) : downloadProgress[game.id]?.status === "human_check" ? (
                                    <><ShieldCheck size={12} /> {t("store.vimmWindowWaiting")}</>
                                  ) : downloadProgress[game.id]?.status === "no_file" ? (
                                    <><CircleAlert size={12} /> {t("store.vimmNoFileShort")}</>
                                  ) : downloadProgress[game.id]?.status === "done" ? (
                                    <><Check size={12} /> {t("store.done")}</>
                                  ) : (
                                    <><RefreshCw size={12} className="animate-spin" /> {downloadProgress[game.id]?.progress || 0}%</>
                                  )
                                ) : (
                                  <><Download size={12} /> {t("store.download")}</>
                                )}
                              </button>
                              {downloading.includes(game.id) && downloadProgress[game.id]?.status !== "done" && (
                                <button
                                  className="btn btn--ghost btn--sm gamepad-nav-item"
                                  style={{ color: "var(--danger)", padding: "4px 8px" }}
                                  onClick={() => invoke("cancel_download", { downloadId: game.id })}
                                  title={t("common.cancel")}
                                >
                                  <X size={12} />
                                </button>
                              )}
                            </motion.div>
                          ))}
                        </div>
                      </div>
                    ) : (
                      <div className="empty-state">
                        <div className="empty-state__icon">🔍</div>
                        <div className="empty-state__title">{t("storeUi.noGamesFound")}</div>
                        <p className="empty-state__text">
                          {selectedVimmConsole ? t("storeUi.noMatchForOn", { query: vimmSearch, console: selectedVimmConsole.name }) : t("storeUi.noMatchFor", { query: vimmSearch })}
                        </p>
                      </div>
                    )
                  ) : !selectedVimmConsole ? (
                    /* ---- Console grid (empty query, no console selected) ---- */
                    <>
                    {/* Manufacturer filter (was in the sidebar before v3) */}
                    <div className="v3-tabs store-manufacturers" role="group" aria-label={t("nav.manufacturers")}>
                      {[null, ...Array.from(new Set(vimmConsoles.map((c) => c.manufacturer)))].map((m) => (
                        <button
                          key={m ?? "all"}
                          className={`v3-tabs__item gamepad-nav-item${selectedVimmManufacturer === m ? " active" : ""}`}
                          onClick={() => setSelectedVimmManufacturer(m)}
                        >
                          {m ? <><BrandLogo brand={m} size={16} /> {m}</> : t("nav.allConsoles")}
                        </button>
                      ))}
                    </div>
                    <div className="rgs-console-grid">
                      {vimmConsoles
                        .filter((c) => !selectedVimmManufacturer || c.manufacturer === selectedVimmManufacturer)
                        .map((c) => (
                        <motion.div
                          key={c.id}
                          className="rgs-console-card"
                          style={consoleHueStyle(c.target_console)}
                          whileHover={{ scale: 1.03, y: -4 }}
                          whileTap={{ scale: 0.97 }}
                          onClick={() => handleSelectVimmConsole(c)}
                        >
                          <div className="rgs-console-card__img">
                            <div className="vimm-console-card__fallback">
                              <ConsoleLogo name={c.target_console} />
                            </div>
                          </div>
                          <div className="rgs-console-card__info">
                            <div className="rgs-console-card__name">{c.name}</div>
                            <div className="rgs-console-card__meta">{c.manufacturer}</div>
                          </div>
                        </motion.div>
                      ))}
                    </div>
                    </>
                  ) : (
                    /* ---- Console selected but no query yet: hint the user ---- */
                    <div className="empty-state">
                      <div className="empty-state__icon">⌨️</div>
                      <div className="empty-state__title">{t("storeUi.typeToSearch", { console: selectedVimmConsole.name })}</div>
                      <p className="empty-state__text">
                        {t("storeUi.typeToSearchDesc")}
                      </p>
                    </div>
                  )}
                </div>
              )}

              {page === "store" && storeMode === "rgs" && (
                <div className="rgs-page">
                  {/* Breadcrumb */}
                  <div className="rgs-breadcrumb">
                    <button 
                      className={`rgs-breadcrumb__item gamepad-nav-item ${!selectedConstructeur ? 'rgs-breadcrumb__item--active' : ''}`}
                      onClick={() => { setSelectedConstructeur(null); setSelectedConstructeurName(null); setRgsConsoles([]); setRgsLiens([]); setSelectedRgsConsole(null); }}
                    >
                      <Globe size={14} /> {t("library.allManufacturers")}
                    </button>
                    {selectedConstructeurName && (
                      <>
                        <ChevronRight size={14} className="rgs-breadcrumb__sep" />
                        <button 
                          className={`rgs-breadcrumb__item gamepad-nav-item ${!selectedRgsConsole ? 'rgs-breadcrumb__item--active' : ''}`}
                          onClick={() => { setSelectedRgsConsole(null); setSelectedRgsConsoleName(null); setRgsLiens([]); }}
                        >
                          {selectedConstructeurName}
                        </button>
                      </>
                    )}
                    {selectedRgsConsoleName && (
                      <>
                        <ChevronRight size={14} className="rgs-breadcrumb__sep" />
                        <button 
                          className={`rgs-breadcrumb__item gamepad-nav-item ${!selectedRgsLien ? 'rgs-breadcrumb__item--active' : ''}`}
                          onClick={() => { setRgsFolderFiles([]); setSelectedRgsLien(null); }}
                        >
                          {selectedRgsConsoleName}
                        </button>
                      </>
                    )}
                    {selectedRgsLien && (
                      <>
                        <ChevronRight size={14} className="rgs-breadcrumb__sep" />
                        <span className="rgs-breadcrumb__item rgs-breadcrumb__item--active">
                          {t("storeUi.packFrom", { host: new URL(selectedRgsLien.url).hostname.replace('www.', '') })}
                        </span>
                      </>
                    )}
                  </div>

                  {/* RGS Search Header */}
                  {!selectedRgsLien && rgsFolderFiles.length === 0 && (
                    <div className="rgs-search-header">
                      <div className="search-bar search-bar--glow">
                        <Search size={18} className="search-bar__icon" />
                        <input
                          type="text"
                          className="search-bar__input gamepad-nav-item"
                          placeholder={t("storeUi.searchRgs")}
                          value={rgsSearchQuery}
                          onChange={(e) => setRgsSearchQuery(e.target.value)}
                        />
                        {isSearchingRgs && <RefreshCw size={14} className="animate-spin text-cyan" />}
                      </div>
                      <button
                        className="btn btn--primary gamepad-nav-item"
                        onClick={() => { setBatchConsole(selectedRgsConsoleName || ""); setShowBatchModal(true); }}
                      >
                        <Download size={14} /> {t("store.batchDownload")}
                      </button>
                      <button
                        className="btn btn--ghost gamepad-nav-item"
                        onClick={() => setShowLinkCollectionModal(true)}
                      >
                        <BookOpen size={14} /> {t("store.createCollection")}
                      </button>
                    </div>
                  )}

                  {/* Collections Section */}
                  {linkCollections.length > 0 && !selectedConstructeur && !rgsSearchResults.length && activeCollection === null && (
                    <div style={{ marginBottom: 16 }}>
                      <h4 style={{ marginBottom: 8, color: "var(--text-secondary)", fontSize: 13, textTransform: "uppercase", letterSpacing: 1 }}>{t("store.myCollections")}</h4>
                      <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                        {linkCollections.map((col, idx) => (
                          <motion.div
                            key={idx}
                            className="rgs-console-card gamepad-nav-item"
                            whileHover={{ scale: 1.03 }}
                            whileTap={{ scale: 0.97 }}
                            onClick={() => { setActiveCollection(idx); setCollectionSearch(""); }}
                            style={{ cursor: "pointer", padding: "12px 16px", minWidth: 140 }}
                          >
                            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                              <BookOpen size={16} />
                              <span style={{ fontWeight: 600 }}>{col.name}</span>
                            </div>
                            <div style={{ fontSize: 12, color: "var(--text-secondary)", marginTop: 4 }}>
                              {col.links.length} {t("store.links")} • {col.console}
                            </div>
                          </motion.div>
                        ))}
                      </div>
                    </div>
                  )}

                  {/* Active Collection View */}
                  {activeCollection !== null && linkCollections[activeCollection] && (
                    <div style={{ flex: 1 }}>
                      <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 12 }}>
                        <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={() => setActiveCollection(null)}>
                          ← {t("common.back")}
                        </button>
                        <h4 style={{ margin: 0, flex: 1 }}>{linkCollections[activeCollection].name}</h4>
                        <span style={{ fontSize: 12, color: "var(--text-secondary)" }}>{linkCollections[activeCollection].links.length} {t("store.links")}</span>
                        <button
                          className="btn btn--ghost btn--sm gamepad-nav-item"
                          disabled={linkCollections[activeCollection]?.resolving}
                          onClick={() => resolveCollectionNames(linkCollections[activeCollection!].name, linkCollections[activeCollection!].links.filter(l => !l.name.includes('.')).map(l => l.url))}
                          title={t("store.resolveNames")}
                        >
                          <RefreshCw size={12} className={linkCollections[activeCollection]?.resolving ? "spin" : ""} /> {linkCollections[activeCollection]?.resolving ? t("store.resolving") : t("store.resolveNames")}
                        </button>
                        {user && (
                          <button
                            className="btn btn--ghost btn--sm gamepad-nav-item"
                            onClick={() => shareCollection(activeCollection!)}
                          >
                            <Upload size={12} /> {t("store.share")}
                          </button>
                        )}
                        <button
                          className="btn btn--primary btn--sm gamepad-nav-item"
                          onClick={() => {
                            const col = linkCollections[activeCollection!];
                            const filtered = collectionSearch
                              ? col.links.filter(l => l.name.toLowerCase().includes(collectionSearch.toLowerCase()))
                              : col.links;
                            handleBatchDownload(filtered.map(l => l.url), col.console, col.password);
                          }}
                        >
                          <Download size={12} /> {t("store.downloadAll")}
                        </button>
                        {!linkCollections[activeCollection]?.builtin && (
                          <button
                            className="btn btn--ghost btn--sm gamepad-nav-item"
                            onClick={() => deleteCollection(activeCollection!)}
                            style={{ color: "var(--danger)" }}
                          >
                            <Trash2 size={12} />
                          </button>
                        )}
                      </div>
                      <div className="search-bar" style={{ marginBottom: 12 }}>
                        <Search size={14} className="search-bar__icon" />
                        <input
                          className="search-bar__input gamepad-nav-item"
                          placeholder={t("store.searchCollection")}
                          value={collectionSearch}
                          onChange={(e) => setCollectionSearch(e.target.value)}
                        />
                      </div>
                      <div style={{ display: "flex", flexDirection: "column", gap: 4, maxHeight: 400, overflowY: "auto" }}>
                        {linkCollections[activeCollection].links
                          .filter(l => {
                            if (!collectionSearch) return true;
                            const q = collectionSearch.toLowerCase();
                            const name = l.name.toLowerCase().replace(/[._-]/g, ' ');
                            return name.includes(q) || l.name.toLowerCase().includes(q);
                          })
                          .map((link, idx) => (
                            <div key={idx} style={{ display: "flex", alignItems: "center", gap: 8, padding: "8px 12px", background: "var(--bg-tertiary)", borderRadius: 8 }}>
                              <span style={{ flex: 1, fontSize: 13, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{link.name}</span>
                              <button
                                className="btn btn--primary btn--sm gamepad-nav-item"
                                onClick={() => handleBatchDownload([link.url], linkCollections[activeCollection!].console, linkCollections[activeCollection!].password)}
                              >
                                <Download size={12} />
                              </button>
                            </div>
                          ))}
                      </div>
                    </div>
                  )}

                  {activeCollection === null && (rgsLoading ? (
                    <div className="empty-state">
                      <RefreshCw size={48} className="animate-spin" />
                      <h3 className="empty-state__title">{t("storeUi.loadingRgs")}</h3>
                    </div>
                  ) : rgsSearchResults.length > 0 ? (
                    /* ---- Search Results Grid ---- */
                    <div className="rgs-search-results">
                      <div className="rgs-results-header">Search Results for "{rgsSearchQuery}"</div>
                      <div className="rgs-console-grid">
                        {rgsSearchResults.map((result) => (
                          <motion.div
                            key={result.id}
                            className="rgs-console-card rgs-console-card--search"
                            whileHover={{ scale: 1.03, y: -4 }}
                            whileTap={{ scale: 0.97 }}
                            onClick={() => handleSelectRgsSearchResult(result)}
                          >
                            <div className="rgs-console-card__img">
                              <img 
                                src={result.image === '404.png' ? 'https://www.retrogamesets.fr/assets/images/consoles/default.png' : `https://www.retrogamesets.fr/assets/images/consoles/${result.image}`} 
                                alt={result.nom}
                                onError={(e) => { (e.target as HTMLImageElement).src = 'https://www.retrogamesets.fr/assets/images/consoles/default.png'; }}
                              />
                            </div>
                            <div className="rgs-console-card__info">
                              <div className="rgs-console-card__type">{result.type_result}</div>
                              <div className="rgs-console-card__name">{result.nom}</div>
                              {result.constructeur_nom && (
                                <div className="rgs-console-card__count">
                                  <Globe size={12} /> {result.constructeur_nom}
                                </div>
                              )}
                            </div>
                          </motion.div>
                        ))}
                      </div>
                    </div>
                  ) : !selectedConstructeur ? (
                    /* ---- Constructeur Grid ---- */
                    <div className="rgs-constructeur-grid">
                      {rgsConstructeurs.map((c) => (
                        <motion.div
                          key={c.id}
                          className="rgs-constructeur-card"
                          whileHover={{ scale: 1.03, y: -4 }}
                          whileTap={{ scale: 0.97 }}
                          onClick={() => handleSelectConstructeur(c.id, c.nom)}
                        >
                          <div className="rgs-constructeur-card__icon"><BrandLogo brand={c.nom} size={48} /></div>
                          <div className="rgs-constructeur-card__name">{c.nom}</div>
                        </motion.div>
                      ))}
                    </div>
                  ) : !selectedRgsConsole ? (
                    /* ---- Console Grid ---- */
                    <div className="rgs-console-grid">
                      {rgsConsoles.map((c) => (
                        <motion.div
                          key={c.id}
                          className="rgs-console-card"
                          whileHover={{ scale: 1.03, y: -4 }}
                          whileTap={{ scale: 0.97 }}
                          onClick={() => handleSelectRgsConsole(c.id, c.nom)}
                        >
                          <div className="rgs-console-card__img">
                            <div className="vimm-console-card__fallback">
                              <ConsoleLogo name={c.nom} />
                            </div>
                          </div>
                          <div className="rgs-console-card__info">
                            <div className="rgs-console-card__name">{c.nom}</div>
                            <div className="rgs-console-card__count">
                              <Package size={12} /> {t("storeUi.packsCount", { count: c.nb_liens })}
                            </div>
                          </div>
                        </motion.div>
                      ))}
                      {rgsConsoles.length === 0 && (
                        <div className="empty-state">
                          <div className="empty-state__icon">📦</div>
                          <h3 className="empty-state__title">{t("storeUi.noConsolesWithDownloads")}</h3>
                        </div>
                      )}
                    </div>
                  ) : rgsFolderFiles.length > 0 ? (
                    /* ---- Folder Files View ---- */
                    <div className="rgs-folder-view">
                      <div className="rgs-folder-header">
                        <div className="search-bar">
                          <Search size={16} className="search-bar__icon" />
                          <input 
                            type="text" 
                            className="search-bar__input gamepad-nav-item" 
                            placeholder={t("storeUi.searchInFolder")} 
                            value={rgsFolderSearch}
                            onChange={(e) => setRgsFolderSearch(e.target.value)}
                          />
                        </div>
                        <div className="rgs-folder-count">{t("storeUi.filesCount", { count: rgsFolderFiles.length })}</div>
                      </div>

                      <div className="rgs-files-grid">
                        {rgsFolderFiles
                          .filter(f => f.nom.toLowerCase().includes(rgsFolderSearch.toLowerCase()))
                          .map((file, idx) => (
                            <motion.div 
                              key={idx}
                              className="rgs-file-row"
                              initial={{ opacity: 0, x: -10 }}
                              animate={{ opacity: 1, x: 0 }}
                              transition={{ delay: Math.min(idx * 0.01, 0.5) }}
                            >
                              <div className="rgs-file-name">{file.nom}</div>
                              <div className="rgs-file-size">{file.taille}</div>
                              <button
                                className="btn btn--primary btn--sm gamepad-nav-item"
                                onClick={() => handleOpenRgsLink(file.url)}
                              >
                                {t("store.download")}
                              </button>
                            </motion.div>
                          ))}
                      </div>
                    </div>
                  ) : (
                    /* ---- Links List ---- */
                    <div className="rgs-liens-list">
                      {rgsLiens.map((lien) => {
                        const hostname = (() => { try { return new URL(lien.url).hostname.replace('www.', ''); } catch { return 'link'; } })();
                        const is1fichier = lien.url.includes('1fichier.com');
                        const isTorrent = lien.url.endsWith('.torrent');
                        
                        return (
                          <motion.div
                            key={lien.id}
                            className="rgs-lien-card"
                            initial={{ opacity: 0, y: 10 }}
                            animate={{ opacity: 1, y: 0 }}
                            onClick={() => handleOpenRgsLink(lien)}
                          >
                            <div className="rgs-lien-card__header">
                              <div className="rgs-lien-card__source">
                                {is1fichier ? '☁️' : isTorrent ? '🧲' : '🌐'} {hostname}
                              </div>
                              <div className="rgs-lien-card__creator">by {lien.createur}</div>
                            </div>
                            
                            <div className="rgs-lien-card__stats">
                              <div className="rgs-lien-card__stat">
                                <Gamepad2 size={14} />
                                <span>{lien.nb_fichiers !== "0" ? t("storeUi.gamesCount", { count: lien.nb_fichiers }) : t("storeUi.pack")}</span>
                              </div>
                              <div className="rgs-lien-card__stat">
                                <HardDrive size={14} />
                                <span>{lien.taille}</span>
                              </div>
                              {lien.informations && (
                                <div className="rgs-lien-card__stat rgs-lien-card__stat--info">
                                  <FileText size={14} />
                                  <span>{lien.informations}</span>
                                </div>
                              )}
                              {lien.dossier && (
                                <div className="rgs-lien-card__stat">
                                  <FolderOpen size={14} />
                                  <span>/roms/{lien.dossier}</span>
                                </div>
                              )}
                            </div>
                            
                            {lien.mot_de_passe && (
                              <div className="rgs-lien-card__password">
                                <Lock size={14} />
                                <span>{t("storeUi.passwordRequired")}</span>
                                <button 
                                  className="rgs-lien-card__copy-pwd gamepad-nav-item"
                                  onClick={async (e) => {
                                    e.stopPropagation();
                                    try {
                                      await navigator.clipboard.writeText(lien.mot_de_passe!);
                                      showToast(tl('toast.passwordCopied'), 'success');
                                    } catch {
                                      showToast(tl('toast.passwordShown', { password: lien.mot_de_passe! }), 'info');
                                    }
                                  }}
                                >
                                  <Copy size={12} /> {t("storeUi.copy")}
                                </button>
                              </div>
                            )}
                            
                            <button
                              className="btn btn--ghost btn--full rgs-lien-card__dl-btn gamepad-nav-item"
                              onClick={(e) => { e.stopPropagation(); handleOpenRgsLink(lien); }}
                            >
                              {lien.url.includes('/dir/') ? t("emulator.openFolder") : t("store.download")}
                            </button>
                          </motion.div>
                        );
                      })}
                      {rgsLiens.length === 0 && (
                        <div className="empty-state">
                          <div className="empty-state__icon">📦</div>
                          <h3 className="empty-state__title">{t("storeUi.noDownloads")}</h3>
                          <p className="empty-state__text">{t("storeUi.noDownloadsDesc")}</p>
                        </div>
                      )}
                    </div>
                  ))}
                </div>
              )}

              {page === "library" && (() => {
                // Helper: only offer a manufacturer/console if the user actually owns ROMs for it.
                const ownedConsoles = new Set(roms.map((r) => r.console));
                const manufacturersWithRoms = Object.entries(consolesByCategory)
                  .map(([cat, cons]) => {
                    const ownedInCat = cons.filter((c) => ownedConsoles.has(c));
                    const romCount = roms.filter((r) => ownedInCat.includes(r.console)).length;
                    return { category: cat, consoles: ownedInCat, romCount };
                  })
                  .filter((m) => m.consoles.length > 0);

                return (
                  <div className="library-content">
                    {/* Breadcrumb */}
                    <div className="rgs-breadcrumb">
                      <button
                        className={`rgs-breadcrumb__item gamepad-nav-item ${!categoryFilter && !consoleFilter ? "rgs-breadcrumb__item--active" : ""}`}
                        onClick={() => { setCategoryFilter(null); setConsoleFilter(null); }}
                      >
                        <Globe size={14} /> {t("library.allManufacturers")}
                      </button>
                      {categoryFilter && (
                        <>
                          <ChevronRight size={14} className="rgs-breadcrumb__sep" />
                          <button
                            className={`rgs-breadcrumb__item gamepad-nav-item ${!consoleFilter ? "rgs-breadcrumb__item--active" : ""}`}
                            onClick={() => setConsoleFilter(null)}
                          >
                            {categoryFilter}
                          </button>
                        </>
                      )}
                      {consoleFilter && (
                        <>
                          <ChevronRight size={14} className="rgs-breadcrumb__sep" />
                          <span className="rgs-breadcrumb__item rgs-breadcrumb__item--active">
                            {consoleFilter}
                          </span>
                        </>
                      )}
                    </div>

                    {roms.length > 0 && libraryToolbar}

                    {roms.length === 0 ? (
                      <div className="empty-state">
                        <div className="empty-state__icon">📂</div>
                        <div className="empty-state__title">{t("library.noRoms")}</div>
                        <button className="btn btn--primary" onClick={() => setPage("settings")}><FolderOpen size={14} /> {t("library.goToSettings")}</button>
                      </div>
                    ) : search.trim().length >= 2 || sortBy !== "name" || filterMode !== "all" || collectionFilter ? (
                      /* ---- Search/sort/filter bypasses the drill-down ---- */
                      <>
                        {viewMode === "grid" ? (
                          <div className="v3-frame library-frame">
                          <div className="game-grid">
                            {filteredGames.map(rom => (
                              <GameCard
                                key={rom.path}
                                rom={rom}
                                onLaunch={launchFromCard}
                                onDelete={deleteFromCard}
                                entry={playtime.games[`${rom.console}::${rom.name}`]}
                                onToggleFavorite={handleToggleFavorite}
                                onOpenRA={handleOpenRaModal}
                                onRate={handleSetRating}
                                onNotes={handleOpenNotes}
                                onContextMenu={openRomMenu}
                                onChooseCover={chooseCoverFromCard}
                              />
                            ))}
                          </div>
                          </div>
                        ) : (
                          <div className="game-list">
                            <div className="game-list__header">
                              <span className="game-list__col game-list__col--name">{t("library.colName")}</span>
                              <span className="game-list__col game-list__col--console">{t("library.colConsole")}</span>
                              <span className="game-list__col game-list__col--time">{t("library.colTime")}</span>
                              <span className="game-list__col game-list__col--rating">{t("library.colRating")}</span>
                              <span className="game-list__col game-list__col--actions"></span>
                            </div>
                            {filteredGames.map(rom => {
                              const entry = playtime.games[`${rom.console}::${rom.name}`];
                              return (
                                <div key={rom.path} className="game-list__row gamepad-nav-item" onClick={() => handleLaunch(rom)}>
                                  <span className="game-list__col game-list__col--name">{rom.name}</span>
                                  <span className="game-list__col game-list__col--console">{rom.console}</span>
                                  <span className="game-list__col game-list__col--time">{entry ? formatPlaytime(entry.seconds) : "—"}</span>
                                  <span className="game-list__col game-list__col--rating">{"★".repeat(entry?.rating ?? 0)}{"☆".repeat(5 - (entry?.rating ?? 0))}</span>
                                  <span className="game-list__col game-list__col--actions">
                                    <button className="btn btn--ghost btn--sm" onClick={(e) => { e.stopPropagation(); handleDeleteRom(rom); }}><Trash2 size={12} /></button>
                                  </span>
                                </div>
                              );
                            })}
                          </div>
                        )}
                        {filteredGames.length === 0 && (
                          <div className="empty-state">
                            <div className="empty-state__icon">🔍</div>
                            <div className="empty-state__title">{search.trim() ? t("library.noMatchSearch", { search }) : t("library.noMatchFilter")}</div>
                          </div>
                        )}
                      </>
                    ) : !categoryFilter ? (
                      /* ---- Manufacturer grid ---- */
                      <div className="rgs-console-grid">
                        {manufacturersWithRoms.map(({ category, consoles, romCount }) => (
                          <button key={category} className="v3-tile v3-ring library-tile gamepad-nav-item" onClick={() => setCategoryFilter(category)}>
                            <span className="library-tile__logo"><BrandLogo brand={category} size={40} /></span>
                            <span className="v3-tile__name library-tile__name">{category}</span>
                            <span className="v3-pill library-tile__count">
                              {t(consoles.length === 1 ? "library.consoleCountOne" : "library.consoleCountMany", { count: consoles.length })} · {t(romCount === 1 ? "library.gameCountOne" : "library.gameCountMany", { count: romCount })}
                            </span>
                          </button>
                        ))}
                      </div>
                    ) : !consoleFilter ? (
                      /* ---- Console grid for the selected manufacturer ---- */
                      <div className="rgs-console-grid">
                        {(consolesByCategory[categoryFilter] || [])
                          .filter((con) => ownedConsoles.has(con))
                          .sort()
                          .map((con) => {
                            const count = roms.filter((r) => r.console === con).length;
                            const hue = consoleHue(con);
                            return (
                              <button
                                key={con}
                                className="v3-tile v3-ring library-tile gamepad-nav-item"
                                style={hue !== null ? ({ "--console-hue": hue } as React.CSSProperties) : undefined}
                                onClick={() => setConsoleFilter(con)}
                              >
                                <span className="library-tile__logo"><ConsoleLogo name={con} size={40} /></span>
                                <span className="v3-tile__name library-tile__name">{con}</span>
                                <span className="v3-pill library-tile__count">{t(count === 1 ? "library.gameCountOne" : "library.gameCountMany", { count })}</span>
                              </button>
                            );
                          })}
                      </div>
                    ) : (
                      /* ---- Game grid/list for the selected console ---- */
                      <>
                        {viewMode === "grid" ? (
                          <div className="v3-frame library-frame">
                          <div className="game-grid" data-tour="play">
                            {filteredGames.map(rom => (
                              <GameCard
                                key={rom.path}
                                rom={rom}
                                onLaunch={launchFromCard}
                                onDelete={deleteFromCard}
                                entry={playtime.games[`${rom.console}::${rom.name}`]}
                                onToggleFavorite={handleToggleFavorite}
                                onOpenRA={handleOpenRaModal}
                                onRate={handleSetRating}
                                onNotes={handleOpenNotes}
                                onContextMenu={openRomMenu}
                                onChooseCover={chooseCoverFromCard}
                              />
                            ))}
                          </div>
                          </div>
                        ) : (
                          <div className="game-list">
                            <div className="game-list__header">
                              <span className="game-list__col game-list__col--name">{t("library.colName")}</span>
                              <span className="game-list__col game-list__col--console">{t("library.colConsole")}</span>
                              <span className="game-list__col game-list__col--time">{t("library.colTime")}</span>
                              <span className="game-list__col game-list__col--rating">{t("library.colRating")}</span>
                              <span className="game-list__col game-list__col--actions"></span>
                            </div>
                            {filteredGames.map(rom => {
                              const entry = playtime.games[`${rom.console}::${rom.name}`];
                              return (
                                <div key={rom.path} className="game-list__row gamepad-nav-item" onClick={() => handleLaunch(rom)}>
                                  <span className="game-list__col game-list__col--name">{rom.name}</span>
                                  <span className="game-list__col game-list__col--console">{rom.console}</span>
                                  <span className="game-list__col game-list__col--time">{entry ? formatPlaytime(entry.seconds) : "—"}</span>
                                  <span className="game-list__col game-list__col--rating">{"★".repeat(entry?.rating ?? 0)}{"☆".repeat(5 - (entry?.rating ?? 0))}</span>
                                  <span className="game-list__col game-list__col--actions">
                                    <button className="btn btn--ghost btn--sm" onClick={(e) => { e.stopPropagation(); handleDeleteRom(rom); }}><Trash2 size={12} /></button>
                                  </span>
                                </div>
                              );
                            })}
                          </div>
                        )}
                        {filteredGames.length === 0 && (
                          <div className="empty-state">
                            <div className="empty-state__icon">🔍</div>
                            <div className="empty-state__title">{t("storeUi.noMatches")}</div>
                            <p className="empty-state__text">{t("library.noMatchOn", { console: consoleFilter })}</p>
                          </div>
                        )}
                      </>
                    )}
                    {/* Gamepad buttons under any game grid (a console, or a search / filter / sort) */}
                    {gamepadActive && viewMode === "grid" && filteredGames.length > 0 && (consoleFilter || search.trim().length >= 2 || sortBy !== "name" || filterMode !== "all" || collectionFilter) && (
                      <div className="library-hints" aria-hidden="true">
                        <span><span className="v3-key">A</span>{t("library.hintOptions")}</span>
                        <span><span className="v3-key">Y</span>{t("library.hintFavorite")}</span>
                        <span><span className="v3-key">B</span>{t("library.hintBack")}</span>
                        <span><span className="v3-key v3-key--wide">LB RB</span>{t("library.hintPages")}</span>
                      </div>
                    )}
                  </div>
                );
              })()}

              {page === "installed" && (
                <div>
                  <div style={{ display: "flex", justifyContent: "flex-end", gap: 10, flexWrap: "wrap", marginBottom: "1rem" }}>
                    {emuUpdates.length > 0 && (
                      <button className="btn btn--primary btn--sm gamepad-nav-item" disabled={updatingAll} onClick={handleUpdateAllEmulators}>
                        <Download size={12} /> {t("updates.installAll", { count: emuUpdates.length })}
                      </button>
                    )}
                    <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={async () => {
                      showToast(t("updates.checking"), "success");
                      const updates: any[] = await invoke("check_emulator_updates");
                      if (updates.length === 0) {
                        showToast(t("updates.allUpToDate"), "success");
                      } else {
                        setEmuUpdates(updates);
                        showToast(t("updates.available").replace("{count}", String(updates.length)), "success");
                      }
                    }}>
                      <RefreshCw size={12} /> {t("updates.checkButton")}
                    </button>
                  </div>
                  <div className="emu-grid">
                  {catalog.filter(e => installed.includes(e.id)).map(emu => {
                    const update = emuUpdates.find((u: any) => u.id === emu.id);
                    return (
                    <motion.div key={emu.id} className="emu-card" data-emu-id={emu.id}>
                      <div className="emu-card__header">
                        <div className="emu-card__icon"><EmuLogo id={emu.id} consoleName={emu.console} size={40} /></div>
                        <div className="emu-card__info">
                          <div className="emu-card__name">{emu.name}</div>
                          <div className="emu-card__console">{emu.console}</div>
                        </div>
                        {update && <span className="emu-card__update-badge">↑ {update.latest_version}</span>}
                      </div>
                      {update && (
                        <div className="emu-card__update-info">
                          <span>{update.current_version} → {update.latest_version}</span>
                          <button className="btn btn--primary btn--sm gamepad-nav-item" disabled={updatingAll} onClick={() => { updateEmulator(update).catch(() => {}); }}>
                            <Download size={12} /> {t("updates.update")}
                          </button>
                        </div>
                      )}
                      <div className="emu-card__actions">
                        <button className="btn btn--success btn--sm" onClick={() => handleLaunch({ name: "", path: "", console: emu.console, extension: "", size: 0 })}><Play size={12} /> {t("emulator.launch")}</button>
                        <button className="btn btn--danger btn--sm" onClick={() => handleUninstall(emu.id)}><Trash2 size={12} /> {t("emulators.uninstall")}</button>
                      </div>
                    </motion.div>
                  );
                  })}
                </div>
                </div>
              )}

              {page === "settings" && (
                <div className="settings">
                  <div className="settings__group">
                    <div className="settings__group-title"><Globe size={16} /> {t("settings.language")}</div>
                    <p className="settings__field-desc" style={{ marginBottom: 12 }}>
                      {t("settings.languageDesc")}
                    </p>
                    <div className="settings__field" style={{ gap: 8 }}>
                      <button
                        className={`btn btn--sm ${locale === "fr" ? "btn--primary" : "btn--ghost"}`}
                        onClick={() => setLocale("fr")}
                      >
                        🇫🇷 Français
                      </button>
                      <button
                        className={`btn btn--sm ${locale === "en" ? "btn--primary" : "btn--ghost"}`}
                        onClick={() => setLocale("en")}
                      >
                        🇬🇧 English
                      </button>
                    </div>
                  </div>

                  <div className="settings__group">
                    <div className="settings__group-title"><Palette size={16} /> {t("settings.theme")}</div>
                    <div className="theme-picker">
                      {BASE_THEMES.map(id => {
                        // A dark variant from the marketplace counts as "Dark" here.
                        const active = id === "default" ? theme === "default" : theme !== "default";
                        return (
                          <button
                            key={id}
                            className={`theme-picker__item gamepad-nav-item ${active ? "theme-picker__item--active" : ""}`}
                            onClick={() => { setTheme(id); setAccentHue(null); }}
                          >
                            <span className={`theme-picker__swatch theme-picker__swatch--${id}`} />
                            <span className="theme-picker__name">{t(themeNameKey(id))}</span>
                          </button>
                        );
                      })}
                    </div>
                    {theme !== "default" && theme !== "dark" && (
                      <p className="settings__field-desc">{t("settings.themeVariant", { name: t(themeNameKey(theme)) })}</p>
                    )}
                    <div className="settings__field" style={{ marginTop: 12 }}>
                      <label className="settings__field-label">{t("settings.customAccent")}</label>
                      <input
                        type="range"
                        min="0"
                        max="360"
                        value={accentHue ?? 240}
                        onChange={(e) => setAccentHue(parseInt(e.target.value))}
                        className="theme-hue-slider gamepad-nav-item"
                        style={{ background: `linear-gradient(to right, hsl(0,80%,65%), hsl(60,80%,65%), hsl(120,80%,65%), hsl(180,80%,65%), hsl(240,80%,65%), hsl(300,80%,65%), hsl(360,80%,65%))` }}
                      />
                      {accentHue !== null && (
                        <button className="btn btn--ghost btn--sm" onClick={() => setAccentHue(null)}>{t("settings.reset")}</button>
                      )}
                    </div>
                    <div className="settings__field">
                      <div className="settings__field-info">
                        <label className="settings__field-label">{t("settings.achievementAnimation")}</label>
                        <p className="settings__field-desc">{t("settings.achievementAnimationDesc")}</p>
                      </div>
                      <div style={{ display: "flex", gap: 6 }}>
                        {[true, false].map(on => (
                          <button
                            key={String(on)}
                            className={`btn btn--sm gamepad-nav-item ${achievementAnimation === on ? "btn--primary" : "btn--ghost"}`}
                            onClick={() => setAchievementAnimation(on)}
                          >
                            {t(on ? "settings.on" : "settings.off")}
                          </button>
                        ))}
                      </div>
                    </div>
                    <div className="settings__field">
                      <div className="settings__field-info">
                        <label className="settings__field-label">{t("settings.consoleColors")}</label>
                        <p className="settings__field-desc">{t("settings.consoleColorsDesc")}</p>
                      </div>
                      <div style={{ display: "flex", gap: 6 }}>
                        {[true, false].map(on => (
                          <button
                            key={String(on)}
                            className={`btn btn--sm gamepad-nav-item ${consoleColors === on ? "btn--primary" : "btn--ghost"}`}
                            onClick={() => setConsoleColors(on)}
                          >
                            {t(on ? "settings.on" : "settings.off")}
                          </button>
                        ))}
                      </div>
                    </div>
                  </div>

                  <div className="settings__group">
                    <div className="settings__group-title"><FolderOpen size={16} /> {t("settings.directories")}</div>
                    <div className="settings__field">
                      <label className="settings__field-label">{t("settings.romsFolder")}</label>
                      <input className="settings__field-input" value={config.roms_directory} readOnly />
                      <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={() => handleBrowseFolder("roms_directory")}>{t("settings.browse")}</button>
                    </div>
                    <div className="settings__field">
                      <label className="settings__field-label">{t("settings.emulatorsFolder")}</label>
                      <input className="settings__field-input" value={config.emulators_directory} readOnly />
                      <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={() => handleBrowseFolder("emulators_directory")}>{t("settings.browse")}</button>
                    </div>
                  </div>

                  <div className="settings__group">
                    <div className="settings__group-title"><Download size={16} /> {t("settingsUi.bandwidthTitle")}</div>
                    <div className="settings__field">
                      <div className="settings__field-info">
                        <label className="settings__field-label">{t("settingsUi.bandwidthLabel")}</label>
                        <p className="settings__field-desc">{t("settingsUi.bandwidthDesc")}</p>
                      </div>
                      <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
                        {[0, 256, 512, 1024, 2048, 5120, 10240].map(val => (
                          <button
                            key={val}
                            className={`btn btn--sm gamepad-nav-item ${config.bandwidth_limit_kbps === val ? "btn--primary" : "btn--ghost"}`}
                            onClick={async () => {
                              const newCfg = { ...config, bandwidth_limit_kbps: val };
                              setConfig(newCfg);
                              await invoke("save_config", { config: newCfg });
                            }}
                          >
                            {val === 0 ? t("settingsUi.unlimited") : val < 1024 ? `${val} KB/s` : `${val / 1024} MB/s`}
                          </button>
                        ))}
                      </div>
                    </div>
                  </div>

                  <IidbSettings t={t} />
                  <SgdbSettings t={t} />

                  <div className="settings__group">
                    <div className="settings__group-title"><Gamepad2 size={16} /> {t("settings.inGame")}</div>
                    <div className="settings__field">
                      <div className="settings__field-info">
                        <label className="settings__field-label">{t("settings.fpsCounter")}</label>
                        <p className="settings__field-desc">{t("settings.fpsCounterDesc")}</p>
                      </div>
                      <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
                        {([null, true, false] as const).map(val => (
                          <button
                            key={String(val)}
                            className={`btn btn--sm gamepad-nav-item ${(config.fps_counter ?? null) === val ? "btn--primary" : "btn--ghost"}`}
                            onClick={async () => {
                              const newCfg = { ...config, fps_counter: val };
                              setConfig(newCfg);
                              await invoke("save_config", { config: newCfg });
                            }}
                          >
                            {t(val === null ? "settings.fpsUnchanged" : val ? "settings.on" : "settings.off")}
                          </button>
                        ))}
                      </div>
                    </div>
                  </div>

                  <div className="settings__group">
                    <div className="settings__group-title"><Gamepad2 size={16} /> {t("settings.retroarch")}</div>
                    <div className="settings__field">
                      <div className="settings__field-info">
                        <label className="settings__field-label">{t("settings.rewind")}</label>
                        <p className="settings__field-desc">{t("settings.rewindDesc")}</p>
                      </div>
                      <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap" }}>
                        {([null, true, false] as const).map(val => (
                          <button
                            key={String(val)}
                            className={`btn btn--sm gamepad-nav-item ${(config.retroarch_rewind ?? null) === val ? "btn--primary" : "btn--ghost"}`}
                            onClick={async () => {
                              const newCfg = { ...config, retroarch_rewind: val };
                              setConfig(newCfg);
                              await invoke("save_config", { config: newCfg });
                            }}
                          >
                            {t(val === null ? "settings.rewindUnchanged" : val ? "settings.on" : "settings.off")}
                          </button>
                        ))}
                      </div>
                    </div>
                  </div>

                  <div className="settings__group">
                    <div className="settings__group-title"><RefreshCw size={16} /> {t("settings.maintenance")}</div>
                    <div className="settings__field">
                      <div className="settings__field-info">
                        <label className="settings__field-label">{t("settings.coverCache")}</label>
                        <p className="settings__field-desc">{t("settings.coverCacheDesc")}</p>
                      </div>
                      <button className="btn btn--danger btn--sm gamepad-nav-item" onClick={handleClearCache}>
                        <X size={14} /> {t("settings.clearCache")}
                      </button>
                    </div>
                    <div className="settings__field">
                      <div className="settings__field-info">
                        <label className="settings__field-label">{t("settingsUi.compressCovers")}</label>
                        <p className="settings__field-desc">{t("settingsUi.compressCoversDesc")}</p>
                      </div>
                      <button className="btn btn--primary btn--sm gamepad-nav-item" onClick={async () => {
                        try {
                          const result = await invoke<string>("migrate_covers_to_webp");
                          alert(result);
                        } catch (e: any) { alert(t("settingsUi.compressError", { error: String(e) })); }
                      }}>
                        <RefreshCw size={14} /> {t("settingsUi.compress")}
                      </button>
                    </div>
                  </div>

                  <div className="settings__group">
                    <div className="settings__group-title"><Package size={16} /> {t("settings.importExport")}</div>
                    <p className="settings__field-desc" style={{ marginBottom: 12 }}>
                      {t("settings.importExportDesc")}
                    </p>
                    <div className="settings__field" style={{ gap: 8 }}>
                      <button className="btn btn--primary btn--sm gamepad-nav-item" onClick={handleExportConfig}>
                        <Upload size={14} /> {t("settings.export")}
                      </button>
                      <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={handleImportConfig}>
                        <Download size={14} /> {t("settings.import")}
                      </button>
                    </div>
                  </div>

                  <div className="settings__group">
                    <div className="settings__group-title"><Compass size={16} /> {t("tutorial.title")}</div>
                    <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={() => {
                      localStorage.removeItem("emuworld_onboarding_done");
                      setOnboardingStep(0);
                      setShowOnboarding(true);
                    }}>
                      <RefreshCw size={12} /> {t("tutorial.restart")}
                    </button>
                  </div>

                  <div className="settings__group">
                    <div className="settings__group-title"><ShieldCheck size={16} /> {t("health.title")}</div>
                    <p className="settings__field-desc">{t("health.description")}</p>
                    <button className="btn btn--primary btn--sm gamepad-nav-item" disabled={romHealthChecking} onClick={async () => {
                      setRomHealthChecking(true);
                      showToast(t("health.scanning"), "info");
                      try {
                        const issues = await invoke<RomHealthIssue[]>("check_roms_health");
                        if (issues.length === 0) {
                          showToast(t("health.allOk"), "success");
                          return;
                        }
                        const visibleIssues = issues.slice(0, 5);
                        const details = visibleIssues.map((issue) => (
                          `${issue.name} (${issue.console}): ${t(`health.${issue.issue}`, {
                            size: issue.size,
                            name: issue.related_name ?? "",
                            checksum: issue.sha256 ?? "",
                          })}`
                        )).join("\n");
                        const remaining = issues.length > 5 ? `\n${t("health.moreIssues", { count: issues.length - 5 })}` : "";
                        const deletable = visibleIssues.filter((issue) => issue.can_delete);
                        const summary = `${t("health.issuesFound", { count: issues.length })}:\n\n${details}${remaining}`;
                        if (deletable.length === 0) {
                          alert(`${summary}\n\n${t("health.noSafeDelete")}`);
                          return;
                        }
                        if (confirm(`${summary}\n\n${t("health.confirmDelete", { count: deletable.length })}`)) {
                          const deleted = await invoke<number>("delete_unhealthy_roms", {
                            paths: deletable.map((issue) => issue.path),
                          });
                          showToast(t("health.deleted", { count: deleted }), "success");
                        }
                      } catch (error) {
                        showToast(t("health.failed", { error: String(error) }), "error");
                      } finally {
                        setRomHealthChecking(false);
                      }
                    }}>
                      <ShieldCheck size={12} /> {romHealthChecking ? t("health.scanning") : t("health.check")}
                    </button>
                  </div>

                  <div className="settings__group">
                    <div className="settings__group-title"><FileText size={16} /> {t("logs.title")}</div>
                    <p className="settings__field-desc">{t("logs.description")}</p>
                    <div style={{ display: "flex", gap: 8 }}>
                      <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={async () => {
                        const dir: string = await invoke("get_logs_directory");
                        invoke("open_path", { path: dir });
                      }}>
                        <FolderOpen size={12} /> {t("logs.openFolder")}
                      </button>
                      <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={async () => {
                        const path: string = await invoke("get_log_file_path");
                        invoke("open_path", { path });
                      }}>
                        <FileText size={12} /> {t("logs.openCurrent")}
                      </button>
                      <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={async () => {
                        try {
                          const report = await invoke<string>("diagnostic_report");
                          await navigator.clipboard.writeText(report);
                          showToast(t("logs.reportCopied"), "success");
                        } catch (err) {
                          showToast(t("logs.reportFailed", { error: String(err) }), "error");
                        }
                      }}>
                        <ClipboardCopy size={12} /> {t("logs.copyReport")}
                      </button>
                    </div>
                  </div>

                  <div className="settings__group">
                    <div className="settings__group-title"><Activity size={16} /> {t("settings.boxartLogs")}</div>
                    <div className="settings__logs">
                      <BoxartLogList />
                    </div>
                  </div>

                  <div className="settings__group">
                    <div className="settings__group-title"><Trophy size={16} /> {t("settings.retroachievements")}</div>
                    <p className="settings__field-desc" style={{ marginBottom: 12 }}>
                      {t("settings.raDesc")}
                    </p>
                    <div className="settings__field">
                      <label className="settings__field-label">{t("settings.raUsername")}</label>
                      <input
                        className="settings__field-input"
                        value={raUsername}
                        onChange={(e) => setRaUsername(e.target.value)}
                        placeholder={t("settings.raUsernamePlaceholder")}
                      />
                    </div>
                    <div className="settings__field">
                      <label className="settings__field-label">{t("settings.raApiKey")}</label>
                      <input
                        className="settings__field-input"
                        type="password"
                        value={raApiKey}
                        onChange={(e) => setRaApiKey(e.target.value)}
                        placeholder={t("settings.raApiKeyPlaceholder")}
                      />
                    </div>
                    <div className="settings__field">
                      <label className="settings__field-label">{t("settings.raPassword")}</label>
                      <input
                        className="settings__field-input"
                        type="password"
                        value={raPassword}
                        onChange={(e) => setRaPassword(e.target.value)}
                        placeholder={t("settings.raPasswordPlaceholder")}
                      />
                    </div>
                    <div className="settings__field" style={{ justifyContent: "flex-end", gap: 8, flexWrap: "wrap" }}>
                      <button
                        className="btn btn--primary btn--sm"
                        onClick={handleSaveRaCredentials}
                        disabled={!raUsername || !raApiKey}
                      >
                        <Check size={14} /> {t("settings.raSaveApi")}
                      </button>
                      <button
                        className="btn btn--trophy btn--sm"
                        onClick={handleRaLogin}
                        disabled={!raUsername || !raPassword || raLoginLoading}
                      >
                        {raLoginLoading ? <RefreshCw size={14} className="animate-spin" /> : <Lock size={14} />}
                        {raLoginLoading ? ` ${t("settings.raConnecting")}` : ` ${t("settings.raLogin")}`}
                      </button>
                      {raUsername && (
                        <button
                          className="btn btn--ghost btn--sm"
                          onClick={() => openUrl(`https://retroachievements.org/user/${raUsername}`)}
                        >
                          <ExternalLink size={14} /> {t("settings.profile")}
                        </button>
                      )}
                    </div>
                    {raToken && (
                      <div className="settings__field" style={{ marginTop: 8, flexDirection: "column", alignItems: "flex-start", gap: 8 }}>
                        <div style={{ display: "flex", alignItems: "center", gap: 8, fontSize: "0.8rem", color: "var(--neon-green)" }}>
                          <CheckCircle size={14} /> {t("settings.raTokenActive")}
                        </div>
                        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                          <button
                            className="btn btn--success btn--sm"
                            onClick={handleConfigureRaEmulators}
                          >
                            <Gamepad2 size={14} /> {t("settings.raConfigureEmulators")}
                          </button>
                          <button
                            className="btn btn--primary btn--sm"
                            onClick={handleDownloadRaCores}
                            disabled={raDownloadingCores}
                          >
                            {raDownloadingCores ? <RefreshCw size={14} className="animate-spin" /> : <Download size={14} />}
                            {raDownloadingCores ? ` ${t("settings.raDownloading")}` : ` ${t("settings.raInstallCores")}`}
                          </button>
                        </div>
                        <p className="settings__field-desc" style={{ margin: 0 }}>
                          {t("settings.raEmuDesc")}
                        </p>
                      </div>
                    )}
                  </div>

                  {raUsername && raApiKey && (
                    <div className="settings__group">
                      <div className="settings__group-title" style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
                        <span><Trophy size={16} /> {t("settings.raCompletedGames")}</span>
                        <button className="btn btn--ghost btn--sm" onClick={handleLoadRaProfile} disabled={raProfileLoading}>
                          <RefreshCw size={12} className={raProfileLoading ? "animate-spin" : ""} /> {raProfileLoading ? t("settings.raLoading") : t("settings.raLoad")}
                        </button>
                      </div>
                      {raCompletedGames.length > 0 ? (
                        <div className="ra-completed-grid">
                          {raCompletedGames
                            .filter(g => g.num_awarded >= g.max_possible && g.max_possible > 0)
                            .map(game => (
                            <div
                              key={`${game.game_id}-${game.hardcore_mode}`}
                              className="ra-completed-card"
                              onClick={() => handleOpenRaFromCompleted(game)}
                            >
                              <img
                                src={`https://retroachievements.org${game.image_icon}`}
                                alt={game.title}
                                className="ra-completed-card__icon"
                              />
                              <div className="ra-completed-card__info">
                                <div className="ra-completed-card__title">{game.title}</div>
                                <div className="ra-completed-card__meta">
                                  {game.console_name} {game.hardcore_mode && <span className="ra-completed-card__hc">HC</span>}
                                </div>
                              </div>
                            </div>
                          ))}
                        </div>
                      ) : !raProfileLoading ? (
                        <p className="settings__field-desc">{t("settings.raLoadPrompt")}</p>
                      ) : null}
                    </div>
                  )}

                  <div className="settings__group">
                    <div className="settings__group-title" style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
                      <span><FileText size={16} /> {t("settingsUi.logsTitle")}</span>
                      <div style={{ display: "flex", gap: 6 }}>
                        <button className="btn btn--ghost btn--sm" onClick={async () => {
                          const logs = await invoke<string[]>("get_logs");
                          setAppLogs(logs);
                        }}>
                          <RefreshCw size={12} /> {t("settingsUi.refresh")}
                        </button>
                        <button className="btn btn--ghost btn--sm" onClick={async () => {
                          await invoke("clear_logs");
                          setAppLogs([]);
                          showToast(tl("toast.logsCleared"), "success");
                        }}>
                          <Trash2 size={12} /> {t("settingsUi.clear")}
                        </button>
                      </div>
                    </div>
                    <div className="logs-container">
                      {appLogs.length === 0 ? (
                        <p className="settings__field-desc">{t("settingsUi.noLogs")}</p>
                      ) : (
                        <div className="logs-list">
                          {appLogs.map((log, i) => (
                            <div key={i} className={`logs-entry ${log.startsWith("[ERROR]") ? "logs-entry--error" : log.startsWith("[WARN]") ? "logs-entry--warn" : ""}`}>
                              {log}
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  </div>
                </div>
              )}

              {page === "leaderboard" && (
                <div className="settings-content">
                  <div className="settings__group">
                    <div className="settings__group-title" style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                      <span><Trophy size={16} /> {t("leaderboard.weeklyRanking")}</span>
                      <button className="btn btn--ghost btn--sm" onClick={loadLeaderboard} disabled={leaderboardLoading}>
                        <RefreshCw size={14} className={leaderboardLoading ? "animate-spin" : ""} /> {t("leaderboard.refresh")}
                      </button>
                    </div>
                    {leaderboardLoading && <p style={{ fontSize: "0.8rem", color: "var(--text-muted)" }}>{t("leaderboard.loading")}</p>}
                    {!leaderboardLoading && leaderboard.length === 0 && (
                      <p style={{ fontSize: "0.8rem", color: "var(--text-muted)" }}>{t("leaderboardUi.empty")}</p>
                    )}
                    {leaderboard.length > 0 && (
                      <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                        {leaderboard.map((entry, i) => {
                          const medal = i === 0 ? "🥇" : i === 1 ? "🥈" : i === 2 ? "🥉" : `${i + 1}.`;
                          const fmtTime = (s: number) => {
                            if (s >= 3600) return `${Math.floor(s / 3600)}h${String(Math.floor((s % 3600) / 60)).padStart(2, '0')}`;
                            if (s >= 60) return `${Math.floor(s / 60)} min`;
                            return `${s}s`;
                          };
                          const isMe = entry.user_id === user?.id;
                          return (
                            <div key={entry.user_id} className={`leaderboard-entry${isMe ? " leaderboard-entry--me" : ""}`}>
                              <span className="leaderboard-entry__medal">{medal}</span>
                              <span className="v3-avatar v3-ring leaderboard-entry__avatar">
                                {entry.avatar_url ? <img src={entry.avatar_url} alt="" /> : entry.username.slice(0, 2).toUpperCase()}
                              </span>
                              <div className="leaderboard-entry__text">
                                <div className="leaderboard-entry__name">{entry.username} {isMe && <span className="leaderboard-entry__muted">{t("leaderboardUi.you")}</span>}</div>
                                <div className="leaderboard-entry__muted">
                                  {t("leaderboardUi.weekGames", { count: entry.week_games })} · {t("leaderboardUi.totalLaunches", { count: entry.total_launches })}
                                </div>
                              </div>
                              <div className="leaderboard-entry__time">
                                <div className="leaderboard-entry__week">{fmtTime(entry.week_seconds)}</div>
                                <div className="leaderboard-entry__muted">{t("leaderboardUi.total", { time: fmtTime(entry.total_seconds) })}</div>
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    )}
                  </div>
                </div>
              )}

              {page === "friends" && (
                <div className="settings-content">
                  {!user ? (
                    <div className="settings__group">
                      <p className="settings__field-desc">{t("friendsUi.signInPrompt")}</p>
                    </div>
                  ) : (
                    <>
                      {/* Search for users */}
                      <div className="settings__group">
                        <div className="settings__group-title"><UserPlus size={16} /> {t("friendsUi.addFriendTitle")}</div>
                        <div className="settings__field">
                          <input
                            className="settings__field-input"
                            placeholder={t("friends.searchPlaceholder")}
                            value={friendSearch}
                            onChange={(e) => { setFriendSearch(e.target.value); searchFriends(e.target.value); }}
                          />
                        </div>
                        {friendSearchResults.length > 0 && (
                          <div className="friends-search-results">
                            {friendSearchResults.map(u => {
                              const alreadyFriend = friends.some(f =>
                                f.requester_id === u.id || f.addressee_id === u.id
                              );
                              const alreadyPending = pendingRequests.some(f =>
                                f.requester_id === u.id || f.addressee_id === u.id
                              );
                              return (
                                <div key={u.id} className="friend-card">
                                  <div className="friend-card__avatar">
                                    {u.avatar_url ? (
                                      <img src={u.avatar_url} alt="" />
                                    ) : (
                                      <div className="friend-card__avatar-placeholder">
                                        {(u.username || "?").slice(0, 2).toUpperCase()}
                                      </div>
                                    )}
                                  </div>
                                  <span className="friend-card__name">{u.username}</span>
                                  {alreadyFriend ? (
                                    <span className="friend-card__badge friend-card__badge--accepted"><UserCheck size={12} /> {t("friendsUi.friendBadge")}</span>
                                  ) : alreadyPending ? (
                                    <span className="friend-card__badge friend-card__badge--pending">{t("friendsUi.pendingBadge")}</span>
                                  ) : (
                                    <button className="btn btn--primary btn--sm" onClick={() => sendFriendRequest(u.id)}>
                                      <UserPlus size={12} /> {t("friendsUi.add")}
                                    </button>
                                  )}
                                </div>
                              );
                            })}
                          </div>
                        )}
                      </div>

                      {/* Pending requests */}
                      {pendingRequests.filter(f => f.addressee_id === user.id).length > 0 && (
                        <div className="settings__group">
                          <div className="settings__group-title"><UserPlus size={16} /> {t("friendsUi.received")}</div>
                          {pendingRequests.filter(f => f.addressee_id === user.id).map(req => (
                            <div key={req.id} className="friend-card">
                              <div className="friend-card__avatar">
                                {req.profile?.avatar_url ? (
                                  <img src={req.profile.avatar_url} alt="" />
                                ) : (
                                  <div className="friend-card__avatar-placeholder">
                                    {(req.profile?.username || "?").slice(0, 2).toUpperCase()}
                                  </div>
                                )}
                              </div>
                              <span className="friend-card__name">{req.profile?.username || t("friendsUi.anonymous")}</span>
                              <div style={{ display: "flex", gap: 6, marginLeft: "auto" }}>
                                <button className="btn btn--primary btn--sm" onClick={() => acceptFriendRequest(req.id)}>
                                  <UserCheck size={12} /> {t("friendsUi.accept")}
                                </button>
                                <button className="btn btn--danger btn--sm" onClick={() => declineFriendRequest(req.id)}>
                                  <UserX size={12} />
                                </button>
                              </div>
                            </div>
                          ))}
                        </div>
                      )}

                      {/* Sent pending */}
                      {pendingRequests.filter(f => f.requester_id === user.id).length > 0 && (
                        <div className="settings__group">
                          <div className="settings__group-title"><UserPlus size={16} /> {t("friendsUi.sent")}</div>
                          {pendingRequests.filter(f => f.requester_id === user.id).map(req => (
                            <div key={req.id} className="friend-card">
                              <div className="friend-card__avatar">
                                {req.profile?.avatar_url ? (
                                  <img src={req.profile.avatar_url} alt="" />
                                ) : (
                                  <div className="friend-card__avatar-placeholder">
                                    {(req.profile?.username || "?").slice(0, 2).toUpperCase()}
                                  </div>
                                )}
                              </div>
                              <span className="friend-card__name">{req.profile?.username || t("friendsUi.anonymous")}</span>
                              <span className="friend-card__badge friend-card__badge--pending">{t("friendsUi.pendingDots")}</span>
                              <button className="btn btn--ghost btn--sm" onClick={() => declineFriendRequest(req.id)} style={{ marginLeft: "auto" }}>
                                <X size={12} /> {t("friendsUi.cancel")}
                              </button>
                            </div>
                          ))}
                        </div>
                      )}

                      {/* Friends list */}
                      <div className="settings__group">
                        <div className="settings__group-title" style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                          <span><Users size={16} /> Mes amis ({friends.length})</span>
                          <button className="btn btn--ghost btn--sm" onClick={loadFriends} disabled={friendsLoading}>
                            <RefreshCw size={12} className={friendsLoading ? "animate-spin" : ""} /> {t("friendsUi.refresh")}
                          </button>
                        </div>
                        {friends.length === 0 && !friendsLoading && (
                          <p className="settings__field-desc">{t("friendsUi.none")}</p>
                        )}
                        {friends.map(f => {
                          const otherId = f.requester_id === user.id ? f.addressee_id : f.requester_id;
                          const presence = friendPresences.find(p => p.user_id === otherId);
                          const isOnline = presence && presence.status !== "offline" &&
                            (Date.now() - new Date(presence.updated_at).getTime()) < 120000;
                          const isPlaying = presence?.status === "playing";
                          return (
                            <div key={f.id} className="friend-card friend-card--clickable" onClick={() => viewFriendProfile(otherId, f.profile?.username || t("friendsUi.anonymous"), f.profile?.avatar_url || null)}>
                              <div className="friend-card__avatar">
                                {f.profile?.avatar_url ? (
                                  <img src={f.profile.avatar_url} alt="" />
                                ) : (
                                  <div className="friend-card__avatar-placeholder">
                                    {(f.profile?.username || "?").slice(0, 2).toUpperCase()}
                                  </div>
                                )}
                                <span className={`friend-card__status ${isOnline ? (isPlaying ? "friend-card__status--playing" : "friend-card__status--online") : "friend-card__status--offline"}`} />
                              </div>
                              <div className="friend-card__info">
                                <span className="friend-card__name">{f.profile?.username || t("friendsUi.anonymous")}</span>
                                <span className="friend-card__activity">
                                  {isPlaying ? t("overlay.playing", { game: presence.current_game ?? "" }) : isOnline ? t("overlay.online") : t("overlay.offline")}
                                </span>
                              </div>
                              <div style={{ display: "flex", gap: 4, marginLeft: "auto", alignItems: "center" }}>
                                {unreadCounts[otherId] > 0 && (
                                  <span className="friend-card__unread">{unreadCounts[otherId]}</span>
                                )}
                                <button className="btn btn--ghost btn--sm" title={t("friendsUi.challenge")} onClick={(e) => { e.stopPropagation(); setVersusModal({ friendId: otherId, friendName: f.profile?.username || t("friendsUi.anonymous") }); }}>
                                  <Swords size={12} />
                                </button>
                                <button className="btn btn--ghost btn--sm" title={t("friendsUi.compare")} onClick={(e) => { e.stopPropagation(); compareWithFriend(otherId, f.profile?.username || t("friendsUi.anonymous"), f.profile?.avatar_url || null); }}>
                                  <BarChart2 size={12} />
                                </button>
                                <button className="btn btn--ghost btn--sm" onClick={(e) => { e.stopPropagation(); openChat(otherId, f.profile?.username || t("friendsUi.anonymous"), f.profile?.avatar_url || null); }}>
                                  <MessageCircle size={12} />
                                </button>
                                <button className="btn btn--ghost btn--sm" onClick={(e) => { e.stopPropagation(); removeFriend(f.id); }}>
                                  <UserX size={12} />
                                </button>
                              </div>
                            </div>
                          );
                        })}
                      </div>

                      {/* Versus Challenges */}
                      {versusChallenges.length > 0 && (
                        <div className="settings__group">
                          <div className="settings__group-title"><Swords size={16} /> {t("versus.title")}</div>
                          <div className="versus-list">
                            {versusChallenges.map(v => (
                              <VersusCard key={v.id} v={v} me={user?.id} t={t} now={new Date()} onAccept={handleAcceptVersus} onDecline={handleDeclineVersus} onRematch={handleRematch} />
                            ))}
                          </div>
                        </div>
                      )}

                      {/* Activity Feed */}
                      {activityFeed.length > 0 && (
                        <div className="settings__group">
                          <div className="settings__group-title"><Activity size={16} /> {t("friendsUi.recentActivity")}</div>
                          <ActivityFeed items={activityFeed} t={t} />
                        </div>
                      )}
                    </>
                  )}

                  {/* Chat Panel */}
                  {chatOpen && (
                    <div className="chat-overlay" onClick={() => setChatOpen(null)}>
                      <div className="chat-panel" onClick={(e) => e.stopPropagation()}>
                        <div className="chat-panel__header">
                          <div className="friend-card__avatar">
                            {chatOpen.avatar_url ? (
                              <img src={chatOpen.avatar_url} alt="" />
                            ) : (
                              <div className="friend-card__avatar-placeholder">
                                {chatOpen.username.slice(0, 2).toUpperCase()}
                              </div>
                            )}
                          </div>
                          <span className="chat-panel__name">{chatOpen.username}</span>
                          <button className="friend-profile-modal__close" onClick={() => setChatOpen(null)}>
                            <X size={14} />
                          </button>
                        </div>
                        <div className="chat-panel__messages">
                          {chatLoading && <p style={{ textAlign: "center", color: "var(--text-muted)", fontSize: "0.75rem" }}>{t("friendsUi.loading")}</p>}
                          {!chatLoading && chatMessages.length === 0 && (
                            <p style={{ textAlign: "center", color: "var(--text-muted)", fontSize: "0.75rem", marginTop: 40 }}>{t("friendsUi.noMessages")}</p>
                          )}
                          {chatMessages.map(msg => (
                            <div key={msg.id} className={`chat-bubble ${msg.sender_id === user!.id ? "chat-bubble--mine" : "chat-bubble--theirs"}`}>
                              {msg.content.startsWith("[img]") && msg.content.slice(5).startsWith("https://yizxrntlerzfniqkdvfg.supabase.co/storage/") ? (
                                <img className="chat-bubble__image" src={msg.content.slice(5)} alt="" onClick={() => window.open(msg.content.slice(5), "_blank")} />
                              ) : msg.content.startsWith("[img]") ? (
                                <p className="chat-bubble__text" style={{ color: "var(--mut)", fontStyle: "italic" }}>{t("friendsUi.image")}</p>
                              ) : (
                                <p className="chat-bubble__text">{msg.content}</p>
                              )}
                              <span className="chat-bubble__time">
                                {new Date(msg.created_at).toLocaleTimeString(dateLocale, { hour: "2-digit", minute: "2-digit" })}
                              </span>
                            </div>
                          ))}
                          <div ref={chatEndRef} />
                        </div>
                        <div className="chat-panel__input">
                          <input
                            className="chat-panel__input-field"
                            placeholder={t("friendsUi.writeMessage")}
                            value={chatInput}
                            onChange={(e) => setChatInput(e.target.value)}
                            onKeyDown={(e) => { if (e.key === "Enter") sendMessage(); }}
                            autoFocus
                          />
                          <label className="chat-panel__image-btn" title={t("friendsUi.sendImage")}>
                            <Camera size={16} />
                            <input type="file" accept="image/*" hidden onChange={(e) => {
                              const file = e.target.files?.[0];
                              if (file) sendChatImage(file);
                              e.target.value = "";
                            }} />
                          </label>
                          <button className="chat-panel__send" onClick={sendMessage} disabled={!chatInput.trim()}>
                            <Send size={16} />
                          </button>
                        </div>
                      </div>
                    </div>
                  )}

                  {/* Friend Profile Modal */}
                  {friendProfile && (
                    <div className="friend-profile-overlay" onClick={() => setFriendProfile(null)}>
                      <div className="friend-profile-modal" onClick={(e) => e.stopPropagation()}>
                        <button className="friend-profile-modal__close" onClick={() => setFriendProfile(null)}>
                          <X size={16} />
                        </button>
                        <ShowcaseView part="banner" showcase={friendProfile.showcase} achievements={achievements} />
                        <div className="friend-profile-modal__header">
                          <div className="friend-card__avatar" style={{ transform: "scale(1.5)", marginRight: 8 }}>
                            {friendProfile.avatar_url ? (
                              <img src={friendProfile.avatar_url} alt="" />
                            ) : (
                              <div className="friend-card__avatar-placeholder">
                                {friendProfile.username.slice(0, 2).toUpperCase()}
                              </div>
                            )}
                          </div>
                          <div>
                            <h2 className="friend-profile-modal__name">{friendProfile.username}</h2>
                            <p className="friend-profile-modal__sub">{friendProfile.achievements} achievements</p>
                          </div>
                        </div>
                        <ShowcaseView part="body" showcase={friendProfile.showcase} achievements={achievements} />

                        <div className="friend-profile-modal__stats">
                          <div className="friend-profile-modal__stat">
                            <span className="friend-profile-modal__stat-value">
                              {friendProfile.totalSeconds >= 3600
                                ? `${Math.floor(friendProfile.totalSeconds / 3600)}h${String(Math.floor((friendProfile.totalSeconds % 3600) / 60)).padStart(2, '0')}`
                                : friendProfile.totalSeconds >= 60
                                  ? `${Math.floor(friendProfile.totalSeconds / 60)} min`
                                  : `${friendProfile.totalSeconds}s`}
                            </span>
                            <span className="friend-profile-modal__stat-label">{t("friendsUi.totalTime")}</span>
                          </div>
                          <div className="friend-profile-modal__stat">
                            <span className="friend-profile-modal__stat-value">{friendProfile.totalLaunches}</span>
                            <span className="friend-profile-modal__stat-label">{t("friendsUi.launches")}</span>
                          </div>
                          <div className="friend-profile-modal__stat">
                            <span className="friend-profile-modal__stat-value">{friendProfile.gamesPlayed}</span>
                            <span className="friend-profile-modal__stat-label">{t("friendsUi.gamesPlayed")}</span>
                          </div>
                        </div>

                        {friendProfile.topGames.length > 0 && (
                          <div className="friend-profile-modal__section">
                            <h3 className="friend-profile-modal__section-title">{t("friendsUi.topGames")}</h3>
                            {friendProfile.topGames.map((g, i) => (
                              <div key={`${g.console}::${g.name}`} className="friend-profile-modal__game">
                                <span className="friend-profile-modal__game-rank">{i + 1}.</span>
                                <span className="friend-profile-modal__game-name">{g.name}</span>
                                <span className="friend-profile-modal__game-time">
                                  {g.seconds >= 3600 ? `${Math.floor(g.seconds / 3600)}h${String(Math.floor((g.seconds % 3600) / 60)).padStart(2, '0')}` : g.seconds >= 60 ? `${Math.floor(g.seconds / 60)} min` : `${g.seconds}s`}
                                </span>
                              </div>
                            ))}
                          </div>
                        )}

                        {friendProfile.topConsoles.length > 0 && (
                          <div className="friend-profile-modal__section">
                            <h3 className="friend-profile-modal__section-title">{t("friendsUi.topConsoles")}</h3>
                            {friendProfile.topConsoles.map(c => (
                              <div key={c.name} className="friend-profile-modal__game">
                                <span className="friend-profile-modal__game-name">{c.name}</span>
                                <span className="friend-profile-modal__game-time">
                                  {c.seconds >= 3600 ? `${Math.floor(c.seconds / 3600)}h${String(Math.floor((c.seconds % 3600) / 60)).padStart(2, '0')}` : c.seconds >= 60 ? `${Math.floor(c.seconds / 60)} min` : `${c.seconds}s`}
                                </span>
                              </div>
                            ))}
                          </div>
                        )}
                      </div>
                    </div>
                  )}

                  {compareData && (
                    <div className="friend-profile-overlay" onClick={() => setCompareData(null)}>
                      <div className="friend-profile-modal" style={{ maxWidth: 700, width: "90%" }} onClick={(e) => e.stopPropagation()}>
                        <button className="friend-profile-modal__close" onClick={() => setCompareData(null)}>
                          <X size={16} />
                        </button>
                        <h2 style={{ textAlign: "center", marginBottom: 20, fontSize: 18 }}><BarChart2 size={18} style={{ verticalAlign: "middle" }} /> {t("friendsUi.comparison")}</h2>

                        <div style={{ display: "grid", gridTemplateColumns: "1fr auto 1fr", gap: 16, alignItems: "center", marginBottom: 24 }}>
                          <div style={{ textAlign: "center" }}>
                            <div className="friend-card__avatar" style={{ margin: "0 auto 8px", transform: "scale(1.2)" }}>
                              {compareData.me.avatar_url ? <img src={compareData.me.avatar_url} alt="" /> : <div className="friend-card__avatar-placeholder">{(compareData.me.username).slice(0, 2).toUpperCase()}</div>}
                            </div>
                            <div style={{ fontWeight: 600, fontSize: 14 }}>{compareData.me.username}</div>
                          </div>
                          <div style={{ fontSize: 20, fontWeight: 700, opacity: 0.3 }}>{t("friendsUi.vs")}</div>
                          <div style={{ textAlign: "center" }}>
                            <div className="friend-card__avatar" style={{ margin: "0 auto 8px", transform: "scale(1.2)" }}>
                              {compareData.friend.avatar_url ? <img src={compareData.friend.avatar_url} alt="" /> : <div className="friend-card__avatar-placeholder">{(compareData.friend.username).slice(0, 2).toUpperCase()}</div>}
                            </div>
                            <div style={{ fontWeight: 600, fontSize: 14 }}>{compareData.friend.username}</div>
                          </div>
                        </div>

                        {(() => {
                          const fmtT = (s: number) => s >= 3600 ? `${Math.floor(s / 3600)}h${String(Math.floor((s % 3600) / 60)).padStart(2, "0")}` : s >= 60 ? `${Math.floor(s / 60)} min` : `${s}s`;
                          const rows: { label: string; myVal: string; friendVal: string; myWins: boolean }[] = [
                            { label: t("friendsUi.totalTime"), myVal: fmtT(compareData.me.totalSeconds), friendVal: fmtT(compareData.friend.totalSeconds), myWins: compareData.me.totalSeconds > compareData.friend.totalSeconds },
                            { label: t("friendsUi.launches"), myVal: String(compareData.me.totalLaunches), friendVal: String(compareData.friend.totalLaunches), myWins: compareData.me.totalLaunches > compareData.friend.totalLaunches },
                            { label: t("friendsUi.gamesPlayed"), myVal: String(compareData.me.gamesPlayed), friendVal: String(compareData.friend.gamesPlayed), myWins: compareData.me.gamesPlayed > compareData.friend.gamesPlayed },
                            { label: t("friendsUi.achievements"), myVal: String(compareData.me.achievements), friendVal: String(compareData.friend.achievements), myWins: compareData.me.achievements > compareData.friend.achievements },
                          ];
                          return (
                            <div style={{ marginBottom: 20 }}>
                              {rows.map(r => (
                                <div key={r.label} style={{ display: "grid", gridTemplateColumns: "1fr auto 1fr", gap: 12, padding: "8px 0", borderBottom: "1px solid var(--line)", alignItems: "center" }}>
                                  <span style={{ textAlign: "right", fontWeight: r.myWins ? 700 : 400, color: r.myWins ? "#4ade80" : "inherit" }}>{r.myVal}</span>
                                  <span style={{ fontSize: 11, opacity: 0.5, textAlign: "center", minWidth: 80 }}>{r.label}</span>
                                  <span style={{ textAlign: "left", fontWeight: !r.myWins && r.myVal !== r.friendVal ? 700 : 400, color: !r.myWins && r.myVal !== r.friendVal ? "#4ade80" : "inherit" }}>{r.friendVal}</span>
                                </div>
                              ))}
                            </div>
                          );
                        })()}

                        {compareData.commonGames.length > 0 && (
                          <div>
                            <h3 style={{ fontSize: 14, fontWeight: 600, marginBottom: 10, opacity: 0.8 }}>{t("friendsUi.gamesInCommon")}</h3>
                            {compareData.commonGames.map(g => {
                              const fmtT = (s: number) => s >= 3600 ? `${Math.floor(s / 3600)}h${String(Math.floor((s % 3600) / 60)).padStart(2, "0")}` : s >= 60 ? `${Math.floor(s / 60)} min` : `${s}s`;
                              return (
                                <div key={`${g.console}::${g.name}`} style={{ display: "grid", gridTemplateColumns: "1fr auto 1fr", gap: 8, padding: "6px 0", borderBottom: "1px solid var(--line)", alignItems: "center", fontSize: 13 }}>
                                  <span style={{ textAlign: "right", color: g.mySeconds >= g.friendSeconds ? "#4ade80" : "inherit" }}>{fmtT(g.mySeconds)}</span>
                                  <span style={{ textAlign: "center", opacity: 0.7, fontSize: 12 }}>{g.name}</span>
                                  <span style={{ textAlign: "left", color: g.friendSeconds > g.mySeconds ? "#4ade80" : "inherit" }}>{fmtT(g.friendSeconds)}</span>
                                </div>
                              );
                            })}
                          </div>
                        )}
                      </div>
                    </div>
                  )}
                </div>
              )}

              {page === "stats" && (() => {
                const fmtTime = (s: number) => {
                  if (s >= 3600) return `${Math.floor(s / 3600)}h${String(Math.floor((s % 3600) / 60)).padStart(2, '0')}`;
                  if (s >= 60) return `${Math.floor(s / 60)} min`;
                  return `${s}s`;
                };
                const games = Object.values(playtime.games);
                const totalSeconds = games.reduce((acc, g) => acc + g.seconds, 0);
                const totalLaunches = games.reduce((acc, g) => acc + g.launches, 0);
                const gamesPlayed = games.filter(g => g.launches > 0).length;
                const favCount = games.filter(g => g.favorite).length;
                const topGames = [...games].filter(g => g.seconds > 0).sort((a, b) => b.seconds - a.seconds).slice(0, 8);
                const maxSeconds = topGames[0]?.seconds ?? 1;

                const consoleMap: Record<string, number> = {};
                games.forEach(g => { consoleMap[g.console] = (consoleMap[g.console] || 0) + g.seconds; });
                const topConsoles = Object.entries(consoleMap).sort((a, b) => b[1] - a[1]).slice(0, 6);
                const maxConsoleSec = topConsoles[0]?.[1] ?? 1;

                // Heatmap: last 12 weeks
                const today = new Date();
                const heatmapDays: { date: string; count: number }[] = [];
                for (let i = 83; i >= 0; i--) {
                  const d = new Date(today);
                  d.setDate(d.getDate() - i);
                  const ds = d.toISOString().slice(0, 10);
                  const count = games.filter(g => g.last_played?.startsWith(ds)).length;
                  heatmapDays.push({ date: ds, count });
                }

                // Streak
                let streak = 0;
                for (let i = 0; i < 365; i++) {
                  const d = new Date(today);
                  d.setDate(d.getDate() - i);
                  const ds = d.toISOString().slice(0, 10);
                  if (games.some(g => g.last_played?.startsWith(ds))) streak++;
                  else break;
                }

                return (
                  <div className="stats-page">
                    {/* Big numbers */}
                    <div className="stats-cards">
                      <div className="stats-card">
                        <div className="stats-card__value">{fmtTime(totalSeconds)}</div>
                        <div className="stats-card__label">{t("stats.totalPlaytime")}</div>
                      </div>
                      <div className="stats-card">
                        <div className="stats-card__value">{totalLaunches}</div>
                        <div className="stats-card__label">{t("stats.totalLaunches")}</div>
                      </div>
                      <div className="stats-card">
                        <div className="stats-card__value">{gamesPlayed}</div>
                        <div className="stats-card__label">{t("stats.gamesPlayed")}</div>
                      </div>
                      <div className="stats-card">
                        <div className="stats-card__value">{favCount}</div>
                        <div className="stats-card__label">{t("statsUi.favorites")}</div>
                      </div>
                      <div className="stats-card">
                        <div className="stats-card__value">{streak}j</div>
                        <div className="stats-card__label">{t("statsUi.streak")}</div>
                      </div>
                    </div>

                    {/* Top games bar chart */}
                    <div className="stats-section">
                      <h3 className="stats-section__title">{t("stats.topGames")}</h3>
                      <div className="stats-bars">
                        {topGames.map((g, i) => (
                          <div key={`${g.console}::${g.name}`} className="stats-bar-row">
                            <span className="stats-bar-row__rank">{i + 1}.</span>
                            <span className="stats-bar-row__name">{g.name}</span>
                            <div className="stats-bar-row__bar">
                              <div className="stats-bar-row__fill" style={{ width: `${(g.seconds / maxSeconds) * 100}%` }} />
                            </div>
                            <span className="stats-bar-row__time">{fmtTime(g.seconds)}</span>
                          </div>
                        ))}
                      </div>
                    </div>

                    {/* Top consoles */}
                    <div className="stats-section">
                      <h3 className="stats-section__title">{t("stats.topConsoles")}</h3>
                      <div className="stats-bars">
                        {topConsoles.map(([con, secs]) => (
                          <div key={con} className="stats-bar-row">
                            <span className="stats-bar-row__name">{con}</span>
                            <div className="stats-bar-row__bar">
                              <div className="stats-bar-row__fill stats-bar-row__fill--console" style={{ width: `${(secs / maxConsoleSec) * 100}%` }} />
                            </div>
                            <span className="stats-bar-row__time">{fmtTime(secs)}</span>
                          </div>
                        ))}
                      </div>
                    </div>

                    {/* Heatmap */}
                    <div className="stats-section">
                      <h3 className="stats-section__title">{t("stats.activity12Weeks")}</h3>
                      <div className="stats-heatmap">
                        {heatmapDays.map(d => (
                          <div
                            key={d.date}
                            className={`stats-heatmap__cell stats-heatmap__cell--${Math.min(d.count, 4)}`}
                            title={t("statsUi.heatmapDay", { date: d.date, count: d.count })}
                          />
                        ))}
                      </div>
                    </div>
                  </div>
                );
              })()}

              {page === "challenges" && (
                <ChallengesPage items={challengeItems} rewards={challengeRewards} now={new Date()} t={t} ranks={challengeRanks} rankingState={rankingState} />
              )}

              {page === "wrap" && (() => {
                const now = new Date();
                const pad2 = (n: number) => String(n).padStart(2, "0");
                const monthKeyOf = (d: Date) => `${d.getFullYear()}-${pad2(d.getMonth() + 1)}`;
                const monthKey = monthKeyOf(now);
                const prevMonthKey = monthKeyOf(new Date(now.getFullYear(), now.getMonth() - 1, 1));
                const monthStart = new Date(now.getFullYear(), now.getMonth(), 1);

                // Only the per-month counters recorded by the backend count here:
                // lifetime totals (g.seconds / g.launches) would credit this month
                // with weeks of older play.
                const allGames = Object.entries(playtime.games).map(([key, g]) => ({ key, ...g }));
                const monthSeconds = (key: string) => allGames.reduce((acc, g) => acc + (g.monthly?.[key]?.seconds ?? 0), 0);
                const games = allGames.flatMap(g => {
                  const m = g.monthly?.[monthKey];
                  return m ? [{ key: g.key, name: g.name, console: g.console, seconds: m.seconds, launches: m.launches, longest: m.longest_session }] : [];
                });

                const totalSeconds = monthSeconds(monthKey);
                const prevTotalSeconds = monthSeconds(prevMonthKey);
                const totalLaunches = games.reduce((acc, g) => acc + g.launches, 0);
                const topGames = games.filter(g => g.seconds > 0).sort((a, b) => b.seconds - a.seconds).slice(0, 5);
                const consoleMap: Record<string, number> = {};
                games.forEach(g => { consoleMap[g.console] = (consoleMap[g.console] || 0) + g.seconds; });
                const topConsoles = Object.entries(consoleMap).filter(([, secs]) => secs > 0).sort((a, b) => b[1] - a[1]).slice(0, 3);
                const uniqueGames = games.filter(g => g.seconds > 0 || g.launches > 0).length;
                const daysPlayed = new Set(allGames.flatMap(g => (g.active_days ?? []).filter(d => d.startsWith(`${monthKey}-`)))).size;
                const longestSession = games.reduce((acc, g) => Math.max(acc, g.longest), 0);

                // History recorded before per-month tracking only has lifetime
                // totals: we can't tell which month it belongs to, so we leave it
                // out and say so instead of guessing.
                const untrackedSeconds = (g: GameEntry) => g.seconds - Object.values(g.monthly ?? {}).reduce((acc, m) => acc + m.seconds, 0);
                const hasUntrackedHistory = allGames.some(g => untrackedSeconds(g) > 0);
                const earliestTrackedMonth = allGames.flatMap(g => Object.keys(g.monthly ?? {})).sort()[0] ?? null;
                const trackingCoversWholeMonth = (key: string) => earliestTrackedMonth !== null && earliestTrackedMonth < key;
                const monthIsPartial = !trackingCoversWholeMonth(monthKey)
                  && allGames.some(g => untrackedSeconds(g) > 0 && !!g.last_played && new Date(g.last_played) >= monthStart);
                const prevMonthComparable = !hasUntrackedHistory || trackingCoversWholeMonth(prevMonthKey);

                const fmtTime = (s: number) => {
                  if (s >= 3600) return `${Math.floor(s / 3600)}h${String(Math.floor((s % 3600) / 60)).padStart(2, '0')}`;
                  if (s >= 60) return `${Math.floor(s / 60)} min`;
                  return `${s}s`;
                };
                const monthName = now.toLocaleDateString(dateLocale, { month: "long", year: "numeric" });
                const pctChange = prevMonthComparable && prevTotalSeconds > 0 ? Math.round(((totalSeconds - prevTotalSeconds) / prevTotalSeconds) * 100) : null;

                return (
                  <div className="wrap-page">
                    <div className="wrap-page__header">
                      <Gift size={32} />
                      <h2>{t("wrap.title", { month: monthName })}</h2>
                      {pctChange !== null && (
                        <span className={`wrap-page__trend ${pctChange >= 0 ? "wrap-page__trend--up" : "wrap-page__trend--down"}`}>
                          {pctChange >= 0 ? "↗" : "↘"} {t("wrap.vsLastMonth", { pct: Math.abs(pctChange) })}
                        </span>
                      )}
                    </div>
                    {monthIsPartial && (
                      <p className="wrap-page__notice">{t("wrap.partialNotice")}</p>
                    )}
                    {totalSeconds === 0 ? (
                      !monthIsPartial && (
                        <div className="wrap-page__empty">
                          <p>{t("wrap.noData")}</p>
                        </div>
                      )
                    ) : (
                      <>
                        <div className="wrap-page__cards">
                          <motion.div className="wrap-card wrap-card--hero" initial={{ opacity: 0, y: 20 }} animate={{ opacity: 1, y: 0 }} transition={{ delay: 0.1 }}>
                            <div className="wrap-card__icon">⏱️</div>
                            <div className="wrap-card__value">{fmtTime(totalSeconds)}</div>
                            <div className="wrap-card__label">{t("wrap.totalPlaytime")}</div>
                          </motion.div>
                          <motion.div className="wrap-card" initial={{ opacity: 0, y: 20 }} animate={{ opacity: 1, y: 0 }} transition={{ delay: 0.2 }}>
                            <div className="wrap-card__icon">🎮</div>
                            <div className="wrap-card__value">{uniqueGames}</div>
                            <div className="wrap-card__label">{t("wrap.gamesPlayed")}</div>
                          </motion.div>
                          <motion.div className="wrap-card" initial={{ opacity: 0, y: 20 }} animate={{ opacity: 1, y: 0 }} transition={{ delay: 0.3 }}>
                            <div className="wrap-card__icon">🚀</div>
                            <div className="wrap-card__value">{totalLaunches}</div>
                            <div className="wrap-card__label">{t("wrap.launches")}</div>
                          </motion.div>
                          <motion.div className="wrap-card" initial={{ opacity: 0, y: 20 }} animate={{ opacity: 1, y: 0 }} transition={{ delay: 0.4 }}>
                            <div className="wrap-card__icon">📅</div>
                            <div className="wrap-card__value">{t(daysPlayed === 1 ? "wrap.dayOne" : "wrap.dayMany", { count: daysPlayed })}</div>
                            <div className="wrap-card__label">{t("wrap.activeDays")}</div>
                          </motion.div>
                          <motion.div className="wrap-card" initial={{ opacity: 0, y: 20 }} animate={{ opacity: 1, y: 0 }} transition={{ delay: 0.5 }}>
                            <div className="wrap-card__icon">⚡</div>
                            <div className="wrap-card__value">{fmtTime(longestSession)}</div>
                            <div className="wrap-card__label">{t("wrap.longestSession")}</div>
                          </motion.div>
                          <motion.div className="wrap-card" initial={{ opacity: 0, y: 20 }} animate={{ opacity: 1, y: 0 }} transition={{ delay: 0.6 }}>
                            <div className="wrap-card__icon">📊</div>
                            <div className="wrap-card__value">{fmtTime(Math.round(totalSeconds / Math.max(1, now.getDate())))}</div>
                            <div className="wrap-card__label">{t("wrap.dailyAverage")}</div>
                          </motion.div>
                        </div>

                        {topGames.length > 0 && (
                          <motion.div className="wrap-page__section" initial={{ opacity: 0 }} animate={{ opacity: 1 }} transition={{ delay: 0.7 }}>
                            <h3 className="wrap-page__section-title">{t("wrap.topGames")}</h3>
                            <div className="wrap-page__top-list">
                              {topGames.map((g, i) => (
                                <motion.div key={g.key} className="wrap-top-item" initial={{ opacity: 0, x: -20 }} animate={{ opacity: 1, x: 0 }} transition={{ delay: 0.8 + i * 0.1 }}>
                                  <span className="wrap-top-item__rank">{i === 0 ? "🥇" : i === 1 ? "🥈" : i === 2 ? "🥉" : `#${i + 1}`}</span>
                                  <span className="wrap-top-item__name">{g.name}</span>
                                  <span className="wrap-top-item__console">{g.console}</span>
                                  <span className="wrap-top-item__time">{fmtTime(g.seconds)}</span>
                                  <div className="wrap-top-item__bar">
                                    <div className="wrap-top-item__bar-fill" style={{ width: `${(g.seconds / topGames[0].seconds) * 100}%` }} />
                                  </div>
                                </motion.div>
                              ))}
                            </div>
                          </motion.div>
                        )}

                        {topConsoles.length > 0 && (
                          <motion.div className="wrap-page__section" initial={{ opacity: 0 }} animate={{ opacity: 1 }} transition={{ delay: 1.2 }}>
                            <h3 className="wrap-page__section-title">{t("wrap.topConsoles")}</h3>
                            <div className="wrap-page__top-list">
                              {topConsoles.map(([name, secs], i) => (
                                <motion.div key={name} className="wrap-top-item" initial={{ opacity: 0, x: -20 }} animate={{ opacity: 1, x: 0 }} transition={{ delay: 1.3 + i * 0.1 }}>
                                  <span className="wrap-top-item__rank">{i === 0 ? "🥇" : i === 1 ? "🥈" : "🥉"}</span>
                                  <span className="wrap-top-item__name">{name}</span>
                                  <span className="wrap-top-item__time">{fmtTime(secs)}</span>
                                  <div className="wrap-top-item__bar">
                                    <div className="wrap-top-item__bar-fill wrap-top-item__bar-fill--alt" style={{ width: `${(secs / topConsoles[0][1]) * 100}%` }} />
                                  </div>
                                </motion.div>
                              ))}
                            </div>
                          </motion.div>
                        )}
                      </>
                    )}
                  </div>
                );
              })()}

              {page === "backup" && (
                <div className="settings-content">
                  <div className="settings__group">
                    <div className="settings__group-title"><Cloud size={16} /> {t("backupUi.b2Title")}</div>
                    <p className="settings__field-desc" style={{ marginBottom: 12 }}>
                      Sauvegardez vos saves sur le cloud (Backblaze B2 — 10GB gratuit). Vos sauvegardes de tous les émulateurs sont zipées et uploadées.
                    </p>
                    <div className="settings__field">
                      <label className="settings__field-label">{t("backupUi.keyId")}</label>
                      <input className="settings__field-input" value={b2KeyId} onChange={(e) => setB2KeyId(e.target.value)} placeholder={t("backupUi.keyId")} />
                    </div>
                    <div className="settings__field">
                      <label className="settings__field-label">{t("backupUi.appKey")}</label>
                      <input className="settings__field-input" type="password" value={b2AppKey} onChange={(e) => setB2AppKey(e.target.value)} placeholder={t("backupUi.appKey")} />
                    </div>
                    <div className="settings__field">
                      <label className="settings__field-label">{t("backupUi.bucketId")}</label>
                      <input className="settings__field-input" value={b2BucketId} onChange={(e) => setB2BucketId(e.target.value)} placeholder={t("backupUi.bucketId")} />
                    </div>
                    <div className="settings__field">
                      <label className="settings__field-label">{t("backupUi.bucketName")}</label>
                      <input className="settings__field-input" value={b2BucketName} onChange={(e) => setB2BucketName(e.target.value)} placeholder={t("backupUi.bucketName")} />
                    </div>
                    <div className="settings__field" style={{ justifyContent: "flex-end", gap: 8 }}>
                      <button className="btn btn--primary btn--sm" onClick={handleSaveB2Config} disabled={!b2KeyId || !b2AppKey || !b2BucketId}>
                        <Check size={14} /> {t("backupUi.save")}
                      </button>
                    </div>
                  </div>

                  {b2KeyId && b2AppKey && (
                    <div className="settings__group">
                      <div className="settings__group-title" style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                        <span><HardDrive size={16} /> {t("backupUi.localSaves")}</span>
                        <span style={{ fontSize: "0.75rem", color: "var(--text-muted)" }}>{localSaves.length} fichiers</span>
                      </div>
                      {localSaves.length > 0 && (() => {
                        const grouped = localSaves.reduce((acc, s) => {
                          const key = s.emulator;
                          if (!acc[key]) acc[key] = { count: 0, size: 0 };
                          acc[key].count++;
                          acc[key].size += s.size;
                          return acc;
                        }, {} as Record<string, { count: number; size: number }>);
                        return (
                        <div style={{ maxHeight: 200, overflowY: "auto", marginBottom: 12 }}>
                          {Object.entries(grouped).map(([emu, info]) => (
                            <div key={emu} style={{ display: "flex", justifyContent: "space-between", padding: "6px 0", fontSize: "0.8rem", borderBottom: "1px solid var(--border)" }}>
                              <span style={{ color: "var(--text-secondary)", fontWeight: 600 }}>{emu}</span>
                              <span style={{ color: "var(--text-muted)" }}>{info.count} fichiers — {(info.size / 1024 / 1024).toFixed(1)} MB</span>
                            </div>
                          ))}
                        </div>
                        );
                      })()}
                      <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                        <button className="btn btn--success btn--sm" onClick={handleBackupToCloud} disabled={backupLoading}>
                          {backupLoading ? <RefreshCw size={14} className="animate-spin" /> : <Upload size={14} />}
                          {" "}{backupLoading ? t("backupUi.backingUp") : t("backupUi.backupToCloud")}
                        </button>
                        <button className="btn btn--ghost btn--sm" onClick={handleListCloudBackups} disabled={backupLoading}>
                          <RefreshCw size={14} /> {t("backupUi.viewCloud")}
                        </button>
                      </div>
                    </div>
                  )}

                  {cloudBackups.length > 0 && (
                    <div className="settings__group">
                      <div className="settings__group-title"><Cloud size={16} /> {t("backupUi.available")}</div>
                      {cloudBackups.map((b, i) => (
                        <div key={i} style={{ display: "flex", justifyContent: "space-between", alignItems: "center", padding: "8px 0", borderBottom: "1px solid var(--border)" }}>
                          <div>
                            <div style={{ fontSize: "0.8rem", fontWeight: 600 }}>{b.file_name.replace("emuworld/", "")}</div>
                            <div style={{ fontSize: "0.7rem", color: "var(--text-muted)" }}>{(b.size / 1024 / 1024).toFixed(1)} MB — {new Date(b.upload_timestamp).toLocaleDateString()}</div>
                          </div>
                          <div style={{ display: "flex", gap: "4px" }}>
                            <button className="btn btn--ghost btn--sm" onClick={() => handleRestoreBackup(b.file_id)} disabled={backupLoading}>
                              <Download size={14} /> {t("backupUi.restore")}
                            </button>
                            <button className="btn btn--danger btn--sm" onClick={() => handleDeleteBackup(b.file_id, b.file_name)} disabled={backupLoading}>
                              <Trash2 size={14} />
                            </button>
                          </div>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )}

              {page === "controller" && (
                <div className="controller-page">
                  {/* Controller selection */}
                  <div className="settings__group">
                    <div className="settings__group-title"><Gamepad2 size={16} /> {t("controllerUi.active")}</div>
                    {!gamepadActive ? (
                      <div className="controller-empty">
                        <div className="controller-empty__icon">🎮</div>
                        <p className="controller-empty__text">{t("controllerUi.connectPrompt")}</p>
                        <p className="controller-empty__hint">{t("controllerUi.compatible")}</p>
                      </div>
                    ) : (
                      <div className="controller-select">
                        <button className="controller-select__item controller-select__item--active gamepad-nav-item">
                          <span className="controller-select__icon">🎮</span>
                          <span className="controller-select__name">{gamepadName}</span>
                          <span className="controller-select__index">{t("controllerUi.player1")}</span>
                          <Check size={16} className="controller-select__check" />
                        </button>
                      </div>
                    )}
                  </div>

                  {/* Visual controller display */}
                  {gamepadActive && (() => {
                    void gamepadTick;
                    const gpState = gamepadStateRef.current;
                    return (
                      <div className="settings__group">
                        <div className="settings__group-title"><Activity size={16} /> {t("controllerUi.liveState")}</div>
                        <div className="controller-live">
                          <div className="controller-live__sticks">
                            <div className="controller-live__stick">
                              <div className="controller-live__stick-label">{t("controllerUi.leftStick")}</div>
                              <div className="controller-live__stick-ring">
                                <div
                                  className="controller-live__stick-dot"
                                  style={{
                                    transform: `translate(${(gpState.axes[0] ?? 0) * 20}px, ${(gpState.axes[1] ?? 0) * 20}px)`
                                  }}
                                />
                              </div>
                            </div>
                            <div className="controller-live__stick">
                              <div className="controller-live__stick-label">{t("controllerUi.rightStick")}</div>
                              <div className="controller-live__stick-ring">
                                <div
                                  className="controller-live__stick-dot"
                                  style={{
                                    transform: `translate(${(gpState.axes[2] ?? 0) * 20}px, ${(gpState.axes[3] ?? 0) * 20}px)`
                                  }}
                                />
                              </div>
                            </div>
                          </div>
                          <div className="controller-live__buttons">
                            {gpState.buttons.slice(0, 17).map((pressed, i) => (
                              <div key={i} className={`controller-live__btn ${pressed ? "controller-live__btn--pressed" : ""}`}>
                                {i}
                              </div>
                            ))}
                          </div>
                        </div>
                      </div>
                    );
                  })()}

                  {/* Button mapping */}
                  {gamepadActive && (
                    <div className="settings__group">
                      <div className="settings__group-title"><Settings size={16} /> {t("controllerUi.mappingTitle")}</div>
                      <p className="settings__field-desc">{t("controllerUi.mappingDesc")}</p>
                      <div className="controller-mapping">
                        {gamepadConfig.mappings.map(mapping => (
                          <div key={mapping.action} className="controller-mapping__row">
                            <span className="controller-mapping__action">{(locale === "fr" ? GAMEPAD_ACTIONS_FR : GAMEPAD_ACTIONS_EN)[mapping.action]}</span>
                            <button
                              className={`controller-mapping__btn gamepad-nav-item ${remappingAction === mapping.action ? "controller-mapping__btn--listening" : ""}`}
                              onClick={() => setRemappingAction(remappingAction === mapping.action ? null : mapping.action)}
                            >
                              {remappingAction === mapping.action ? t("controllerUi.pressKey") : t("controllerUi.buttonN", { n: mapping.buttonIndex })}
                            </button>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  {/* Deadzone */}
                  {gamepadActive && (
                    <div className="settings__group">
                      <div className="settings__group-title"><Activity size={16} /> {t("controllerUi.deadzone")}</div>
                      <div className="controller-deadzone">
                        <input
                          type="range"
                          min="0.05"
                          max="0.5"
                          step="0.01"
                          value={gamepadConfig.deadzone}
                          onChange={e => setGamepadConfig(prev => ({ ...prev, deadzone: parseFloat(e.target.value) }))}
                          className="controller-deadzone__slider gamepad-nav-item"
                        />
                        <span className="controller-deadzone__value">{gamepadConfig.deadzone.toFixed(2)}</span>
                      </div>
                    </div>
                  )}

                  {/* Reset */}
                  {gamepadActive && (
                    <div className="settings__group">
                      <button
                        className="btn btn--danger btn--sm gamepad-nav-item"
                        onClick={() => setGamepadConfig({ selectedIndex: gamepadConfig.selectedIndex, deadzone: 0.15, mappings: [...DEFAULT_GAMEPAD_MAPPINGS] })}
                      >
                        <RefreshCw size={14} /> {t("controllerUi.resetMapping")}
                      </button>
                    </div>
                  )}
                </div>
              )}

              {page === "discover" && (() => {
                const gameEntries = Object.entries(playtime.games).map(([key, entry]) => {
                  const sep = key.indexOf("::");
                  const gameName = sep >= 0 ? key.slice(sep + 2) : key;
                  const gameConsole = sep >= 0 ? key.slice(0, sep) : entry.console;
                  return { ...entry, name: gameName, console: gameConsole, _key: key };
                });
                const today = new Date().toISOString().slice(0, 10);
                const hashCode = today.split("").reduce((a, c) => ((a << 5) - a + c.charCodeAt(0)) | 0, 0);

                const classicGames = [
                  { name: "Super Mario World", console: "SNES" }, { name: "The Legend of Zelda: A Link to the Past", console: "SNES" },
                  { name: "Chrono Trigger", console: "SNES" }, { name: "Super Metroid", console: "SNES" },
                  { name: "Final Fantasy VI", console: "SNES" }, { name: "Donkey Kong Country 2", console: "SNES" },
                  { name: "Super Mario 64", console: "Nintendo 64" }, { name: "Ocarina of Time", console: "Nintendo 64" },
                  { name: "Banjo-Kazooie", console: "Nintendo 64" }, { name: "GoldenEye 007", console: "Nintendo 64" },
                  { name: "Paper Mario", console: "Nintendo 64" }, { name: "Majora's Mask", console: "Nintendo 64" },
                  { name: "Pokémon Emerald", console: "Game Boy Advance" }, { name: "Metroid Fusion", console: "Game Boy Advance" },
                  { name: "Fire Emblem", console: "Game Boy Advance" }, { name: "Golden Sun", console: "Game Boy Advance" },
                  { name: "Castlevania: Aria of Sorrow", console: "Game Boy Advance" },
                  { name: "Pokémon HeartGold", console: "Nintendo DS" }, { name: "Mario Kart DS", console: "Nintendo DS" },
                  { name: "Phoenix Wright: Ace Attorney", console: "Nintendo DS" }, { name: "Advance Wars: Dual Strike", console: "Nintendo DS" },
                  { name: "Resident Evil 4", console: "GameCube / Wii" }, { name: "Metroid Prime", console: "GameCube / Wii" },
                  { name: "Wind Waker", console: "GameCube / Wii" }, { name: "Super Smash Bros. Melee", console: "GameCube / Wii" },
                  { name: "Crash Bandicoot 3: Warped", console: "PlayStation" }, { name: "Metal Gear Solid", console: "PlayStation" },
                  { name: "Final Fantasy VII", console: "PlayStation" }, { name: "Castlevania: Symphony of the Night", console: "PlayStation" },
                  { name: "Shadow of the Colossus", console: "PlayStation 2" }, { name: "Persona 4", console: "PlayStation 2" },
                  { name: "Kingdom Hearts II", console: "PlayStation 2" }, { name: "God of War II", console: "PlayStation 2" },
                  { name: "Sonic Adventure 2", console: "Dreamcast" }, { name: "Jet Set Radio", console: "Dreamcast" },
                  { name: "Mega Man X", console: "SNES" }, { name: "Super Mario Bros. 3", console: "NES" },
                  { name: "Contra", console: "NES" }, { name: "Castlevania III", console: "NES" },
                ];
                const suggestion = classicGames[Math.abs(hashCode) % classicGames.length];
                const suggestionInLibrary = roms.find(r => r.name.toLowerCase().includes(suggestion.name.toLowerCase().slice(0, 10)));
                const gameOfTheDay = roms.length > 0 ? roms[Math.abs(hashCode) % roms.length] : null;
                const topGames = gameEntries
                  .filter(g => g.seconds > 0)
                  .sort((a, b) => b.seconds - a.seconds)
                  .slice(0, 5);
                const unplayed = roms.filter(r => !playtime.games[`${r.console}::${r.name}`] || playtime.games[`${r.console}::${r.name}`].launches === 0).slice(0, 8);
                const formatTime = (s: number) => s >= 3600 ? `${Math.floor(s / 3600)}h${Math.floor((s % 3600) / 60).toString().padStart(2, "0")}` : `${Math.floor(s / 60)}min`;

                return (
                  <HomePage
                    t={t}
                    dateLocale={dateLocale}
                    resume={homeResume}
                    consoles={consoleTiles(roms)}
                    recent={homeRecent.slice(1)}
                    friends={homeFriends}
                    challenges={homeChallenges}
                    streak={challengeRewards.streak}
                    month={monthSummary(playtime.games, achievements, new Date())}
                    canLobby={(rom) => !!user && lobbyEmulatorFor(rom.console) !== null}
                    onPlay={handleLaunch}
                    onLobby={handleCreateLobby}
                    onOpenConsole={openLibraryConsole}
                    consoleLogo={(name) => <ConsoleLogo name={name} size={36} />}
                    onSeeAllGames={() => navigateTo("library")}
                    onOpenStore={() => navigateTo("store")}
                    onOpenFriend={(f) => viewFriendProfile(f.id, f.name, f.avatarUrl)}
                    onOpenChallenges={() => navigateTo("challenges")}
                    onSignIn={() => setShowLoginModal(true)}
                  >
                  <div className="discover-page">
                    {versusChallenges.filter(v => v.status === "active").length > 0 && (
                      <div className="discover-versus">
                        <h3 className="discover-section-title"><Swords size={16} /> {t("versus.title")}</h3>
                        <div className="discover-versus__grid">
                          {versusChallenges.filter(v => v.status === "active").map(v => {
                            const isChallenger = v.challenger_id === user?.id;
                            const myProgress = isChallenger ? v.challenger_progress : v.opponent_progress;
                            const theirProgress = isChallenger ? v.opponent_progress : v.challenger_progress;
                            const opponent = isChallenger ? v.opponent_profile : v.challenger_profile;
                            const total = myProgress + theirProgress || 1;
                            return (
                              <div key={v.id} className="discover-versus__card gamepad-nav-item" tabIndex={0}>
                                <div className="discover-versus__title">{v.goal_description}</div>
                                <div className="discover-versus__bar">
                                  <div className="discover-versus__bar-me" style={{ width: `${(myProgress / total) * 100}%` }} />
                                </div>
                                <div className="discover-versus__scores">
                                  <span className="discover-versus__me">{t("friendsUi.youColon")} <strong>{v.challenge_type === "playtime" ? `${Math.floor(myProgress / 60)}h${myProgress % 60}m` : myProgress}</strong></span>
                                  <span className="discover-versus__them">{opponent?.username || t("versusUi.opponent")}: <strong>{v.challenge_type === "playtime" ? `${Math.floor(theirProgress / 60)}h${theirProgress % 60}m` : theirProgress}</strong></span>
                                </div>
                                {v.ends_at && <div className="discover-versus__timer">{t("versusUi.endsOn", { date: new Date(v.ends_at).toLocaleDateString(dateLocale) })}</div>}
                              </div>
                            );
                          })}
                        </div>
                      </div>
                    )}

                    {gameOfTheDay && homeResume?.kind !== "gameOfTheDay" && (
                      <div className="discover-hero gamepad-nav-item" onClick={() => handleLaunch(gameOfTheDay)}>
                        <div className="discover-hero__bg" />
                        <div className="discover-hero__content">
                          <span className="discover-hero__badge"><Star size={14} /> {t("discover.gameOfTheDay")}</span>
                          <h2 className="discover-hero__title">{gameOfTheDay.name}</h2>
                          <p className="discover-hero__console">{gameOfTheDay.console}</p>
                          {playtime.games[`${gameOfTheDay.console}::${gameOfTheDay.name}`] && (
                            <p className="discover-hero__stats">
                              {t("home.played", { time: formatTime(playtime.games[`${gameOfTheDay.console}::${gameOfTheDay.name}`].seconds) })} · {t("card.launchesTitle", { count: playtime.games[`${gameOfTheDay.console}::${gameOfTheDay.name}`].launches })}
                            </p>
                          )}
                          <button className="btn btn--primary btn--sm discover-hero__play"><Play size={14} /> {t("discover.play")}</button>
                        </div>
                      </div>
                    )}

                    <section className="discover-section">
                      <h3 className="discover-section__title"><Compass size={16} /> {t("discover.suggestion")}</h3>
                      <div style={{ background: "var(--accent-soft)", borderRadius: 12, padding: "16px 20px", border: "1px solid color-mix(in srgb, var(--accent) 15%, transparent)", display: "flex", alignItems: "center", gap: 16 }}>
                        <SuggestionCover gameName={suggestion.name} console={suggestion.console} />
                        <div style={{ flex: 1 }}>
                          <div style={{ fontWeight: 700, fontSize: 16 }}>{suggestion.name}</div>
                          <div style={{ fontSize: 13, opacity: 0.6, marginTop: 2 }}>{suggestion.console}</div>
                        </div>
                        {suggestionInLibrary ? (
                          <button className="btn btn--primary btn--sm" onClick={() => handleLaunch(suggestionInLibrary)}><Play size={14} /> {t("discover.play")}</button>
                        ) : (
                          <button className="btn btn--ghost btn--sm" onClick={() => { setVimmSearch(suggestion.name); setPage("store"); }}>{t("discover.findInStore")}</button>
                        )}
                      </div>
                    </section>

                    {topGames.length > 0 && (
                      <section className="discover-section">
                        <h3 className="discover-section__title"><Trophy size={16} /> {t("discover.topGames")}</h3>
                        <div className="discover-top-list">
                          {topGames.map((g, i) => {
                            const rom = roms.find(r => r.name === g.name && r.console === g.console);
                            return (
                              <div key={g.name} className="discover-top-item gamepad-nav-item" onClick={() => rom && handleLaunch(rom)}>
                                <span className="discover-top-item__rank">#{i + 1}</span>
                                <div className="discover-top-item__info">
                                  <span className="discover-top-item__name">{g.name}</span>
                                  <span className="discover-top-item__meta">{g.console} · {formatTime(g.seconds)} · {t("card.launchesTitle", { count: g.launches })}</span>
                                </div>
                              </div>
                            );
                          })}
                        </div>
                      </section>
                    )}

                    {unplayed.length > 0 && (
                      <section className="discover-section">
                        <h3 className="discover-section__title"><Compass size={16} /> {t("discover.toDiscover")}</h3>
                        <div className="discover-grid">
                          {unplayed.map(rom => (
                            <div key={rom.path} className="discover-card gamepad-nav-item" onClick={() => handleLaunch(rom)}>
                              <DiscoverCover rom={rom} />
                              <div className="discover-card__info">
                                <span className="discover-card__name">{rom.name}</span>
                                <span className="discover-card__meta">{rom.console}</span>
                              </div>
                            </div>
                          ))}
                        </div>
                      </section>
                    )}

                  </div>
                  </HomePage>
                );
              })()}

              {page === "lobby" && (
                <LobbyPage
                  t={t}
                  signedIn={!!user}
                  current={currentLobby ? {
                    id: currentLobby.id,
                    game: currentLobby.game_name,
                    console: currentLobby.game_console,
                    host: currentLobby.host_id === user?.id ? t("lobby.you") : (currentLobby.members || []).find(m => m.user_id === currentLobby.host_id)?.profile?.username || t("lobby.player"),
                    players: (currentLobby.members || []).length,
                  } : null}
                  invites={lobbyInvites.map(l => ({ id: l.id, game: l.game_name, console: l.game_console, host: l.host_profile?.username || t("lobby.player") }))}
                  games={roms.filter(r => lobbyEmulatorFor(r.console) !== null).sort((x, y) => x.name.localeCompare(y.name))}
                  panel={renderLobbyPanel("page")}
                  onAccept={handleJoinLobby}
                  onDecline={declineLobbyInvite}
                  onCreate={handleCreateLobby}
                  onSignIn={() => setShowLoginModal(true)}
                />
              )}

              {page === "marketplace" && (
                <div className="marketplace">
                  <div className="marketplace__header">
                    <h1 className="page-title">{t("marketplace.title")}</h1>
                    <p className="page-subtitle">{t("marketplace.subtitle")}</p>
                    {user && (
                      <button className="btn btn--primary btn--sm" onClick={() => setPublishingTheme(true)}>
                        <Palette size={14} /> {t("marketplace.publishMine")}
                      </button>
                    )}
                  </div>

                  {publishingTheme && (
                    <motion.div className="marketplace__publish" initial={{ opacity: 0, y: -10 }} animate={{ opacity: 1, y: 0 }}>
                      <input
                        className="marketplace__input gamepad-nav-item"
                        placeholder={t("marketplace.namePlaceholder")}
                        value={newThemeName}
                        onChange={(e) => setNewThemeName(e.target.value)}
                        autoFocus
                      />
                      <input
                        className="marketplace__input gamepad-nav-item"
                        placeholder={t("marketplace.descPlaceholder")}
                        value={newThemeDesc}
                        onChange={(e) => setNewThemeDesc(e.target.value)}
                      />
                      <div className="marketplace__publish-info">
                        {t("marketplace.currentTheme", { name: t(themeNameKey(theme)) })}
                        {accentHue !== null && <> {t("marketplace.plusAccent")} <span className="marketplace__hue-badge" style={{ background: `hsl(${accentHue}, 80%, 65%)` }} /></>}
                      </div>
                      <div className="marketplace__publish-actions">
                        <button className="btn btn--ghost btn--sm" onClick={() => setPublishingTheme(false)}>{t("marketplace.cancel")}</button>
                        <button className="btn btn--primary btn--sm" onClick={handlePublishTheme} disabled={!newThemeName.trim()}>{t("marketplace.publishBtn")}</button>
                      </div>
                    </motion.div>
                  )}

                  <section className="marketplace__variants">
                    <h2 className="marketplace__section-title">{t("marketplace.variantsTitle")}</h2>
                    <p className="page-subtitle">{t("marketplace.variantsDesc")}</p>
                    <div className="marketplace__grid">
                      {DARK_VARIANTS.map((v) => (
                        <div key={v.id} className="marketplace__card">
                          <div className="marketplace__card-preview" data-theme={v.id}>
                            <div className="marketplace__card-colors">
                              <span className="marketplace__swatch" style={{ background: v.accent }} />
                              <span className="marketplace__swatch" style={{ background: v.panel }} />
                            </div>
                          </div>
                          <div className="marketplace__card-info">
                            <h3 className="marketplace__card-name">{t(themeNameKey(v.id))}</h3>
                          </div>
                          <div className="marketplace__card-actions">
                            {theme === v.id ? (
                              <span className="marketplace__active">{t("marketplace.active")}</span>
                            ) : (
                              <button className="btn btn--primary btn--sm gamepad-nav-item" onClick={() => { setTheme(v.id); setAccentHue(null); }}>{t("marketplace.apply")}</button>
                            )}
                          </div>
                        </div>
                      ))}
                    </div>
                  </section>

                  {marketplaceLoading ? (
                    <div className="loading-spinner" style={{ margin: "3rem auto" }}><span className="spinner" /></div>
                  ) : (
                    <div className="marketplace__grid">
                      {marketplaceThemes.map((theme) => (
                        <motion.div key={theme.id} className="marketplace__card gamepad-nav-item" whileHover={{ scale: 1.02 }}>
                          <div className="marketplace__card-preview" data-theme={theme.base_theme !== "default" ? theme.base_theme : undefined}>
                            <div className="marketplace__card-colors">
                              <span className="marketplace__swatch" style={{ background: theme.accent_hue !== null ? `hsl(${theme.accent_hue}, 68%, 64%)` : themeSwatch(theme.base_theme) }} />
                              <span className="marketplace__swatch marketplace__swatch--dark" />
                            </div>
                          </div>
                          <div className="marketplace__card-info">
                            <h3 className="marketplace__card-name">{theme.name}</h3>
                            {theme.description && <p className="marketplace__card-desc">{theme.description}</p>}
                            <div className="marketplace__card-meta">
                              {theme.profile?.avatar_url && <img src={theme.profile.avatar_url} className="marketplace__card-avatar" alt="" />}
                              <span className="marketplace__card-author">{theme.profile?.username || t("marketplace.anonymous")}</span>
                              <span className="marketplace__card-downloads"><Download size={12} /> {theme.downloads}</span>
                            </div>
                          </div>
                          <div className="marketplace__card-actions">
                            <button className="btn btn--primary btn--sm" onClick={() => handleApplyMarketplaceTheme(theme)}>{t("marketplace.apply")}</button>
                            {user?.id === theme.user_id && (
                              <button className="btn btn--danger btn--sm" onClick={() => handleDeleteMarketplaceTheme(theme.id)}><Trash2 size={12} /></button>
                            )}
                          </div>
                        </motion.div>
                      ))}
                      {marketplaceThemes.length === 0 && !marketplaceLoading && (
                        <div className="marketplace__empty">
                          <Palette size={48} />
                          <p>{t("marketplaceEmpty.noThemes")}</p>
                          <p>{t("marketplaceEmpty.beFirst")}</p>
                        </div>
                      )}
                    </div>
                  )}
                </div>
              )}

              {page === "changelogs" && (
                <div className="changelogs">
                  {changelogs.map((log: ChangelogEntry) => (
                    <div key={log.version} className="changelog-card gamepad-nav-item">
                      <div className="changelog-card__header">
                        <h2 className="changelog-card__version">Version {log.version}</h2>
                        <span className="changelog-card__date">{log.date}</span>
                      </div>
                      <ul className="changelog-card__list">
                        {log.changes.map((change: string, i: number) => (
                          <li key={i} className="changelog-card__item">{change}</li>
                        ))}
                      </ul>
                    </div>
                  ))}
                </div>
              )}
            </motion.div>
          </AnimatePresence>
        </main>
      </div>

      {/* Gamepad context menu */}
      <AnimatePresence>
        {gamepadContextMenu && (() => {
          if (gamepadContextMenu.type === "rom") {
            const rom = roms.find(r => r.path === gamepadContextMenu.romPath);
            if (!rom) return null;
            const isFav = playtime.games[rom.name]?.favorite ?? false;
            return (
              <motion.div
                className="gamepad-context-overlay"
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                onClick={() => setGamepadContextMenu(null)}
              >
                <motion.div
                  className="gamepad-context-menu"
                  initial={{ opacity: 0, scale: 0.9 }}
                  animate={{ opacity: 1, scale: 1 }}
                  exit={{ opacity: 0, scale: 0.9 }}
                  style={{ left: gamepadContextMenu.x, top: gamepadContextMenu.y }}
                  onClick={e => e.stopPropagation()}
                >
                  <div className="gamepad-context-menu__title">{rom.name}</div>
                  <button
                    className="gamepad-context-menu__btn gamepad-context-menu__btn--play gamepad-ctx-focused"
                    onClick={() => { setGamepadContextMenu(null); handleLaunch(rom); }}
                  >
                    <Play size={14} /> {t("gameMenu.play")}
                  </button>
                  <button
                    className="gamepad-context-menu__btn"
                    onClick={() => { setGamepadContextMenu(null); handleToggleFavorite(rom); }}
                  >
                    {isFav ? t("gameMenu.removeFavorite") : t("gameMenu.addFavorite")}
                  </button>
                  {playtime.collections.length > 0 && playtime.collections.map(col => (
                    <button
                      key={col.name}
                      className="gamepad-context-menu__btn"
                      onClick={() => { setGamepadContextMenu(null); handleAddToCollection(col.name, rom); }}
                    >
                      <Package size={14} /> + {col.name}
                    </button>
                  ))}
                  <button
                    className="gamepad-context-menu__btn"
                    onClick={() => { setGamepadContextMenu(null); setCoverPickerRom(rom); }}
                  >
                    <ImagePlus size={14} /> {t("coverPicker.menu")}
                  </button>
                  <button
                    className="gamepad-context-menu__btn"
                    onClick={() => { setGamepadContextMenu(null); handleOpenNotes(rom); }}
                  >
                    <StickyNote size={14} /> {t("gameMenu.notes")}
                  </button>
                  <button
                    className="gamepad-context-menu__btn"
                    onClick={async () => { setGamepadContextMenu(null); const entries = await invoke<{ path: string; data_url: string }[]>("get_screenshots", { gameName: rom.name, console: rom.console }); setScreenshotGallery({ gameName: rom.name, console: rom.console, entries }); }}
                  >
                    <Camera size={14} /> {t("gameMenu.screenshots")}
                  </button>
                  <button
                    className="gamepad-context-menu__btn"
                    onClick={() => { setGamepadContextMenu(null); handleOpenGuide(rom); }}
                  >
                    <BookOpen size={14} /> {t("gameMenu.guide")}
                  </button>
                  {rom.console === "Nintendo Switch" && (
                    <button
                      className="gamepad-context-menu__btn"
                      onClick={() => { setGamepadContextMenu(null); setModsRom(rom); }}
                    >
                      <Boxes size={14} /> {t("gameMenu.mods")}
                    </button>
                  )}
                  <button
                    className="gamepad-context-menu__btn"
                    onClick={() => { setGamepadContextMenu(null); handleOpenReviews(rom); }}
                  >
                    <MessageCircle size={14} /> {t("gameMenu.reviews")}
                  </button>
                  <button
                    className="gamepad-context-menu__btn"
                    onClick={() => { setGamepadContextMenu(null); handleShowRecommendations(rom); }}
                  >
                    <Sparkles size={14} /> {t("gameMenu.similar")}
                  </button>
                  <button
                    className="gamepad-context-menu__btn gamepad-context-menu__btn--danger"
                    onClick={() => { setGamepadContextMenu(null); handleDeleteRom(rom); }}
                  >
                    <Trash2 size={14} /> {t("gameMenu.delete")}
                  </button>
                </motion.div>
              </motion.div>
            );
          } else {
            const emu = catalog.find(e => e.id === gamepadContextMenu.emuId);
            if (!emu) return null;
            const isInstalled = installed.includes(emu.id);
            return (
              <motion.div
                className="gamepad-context-overlay"
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                onClick={() => setGamepadContextMenu(null)}
              >
                <motion.div
                  className="gamepad-context-menu"
                  initial={{ opacity: 0, scale: 0.9 }}
                  animate={{ opacity: 1, scale: 1 }}
                  exit={{ opacity: 0, scale: 0.9 }}
                  style={{ left: gamepadContextMenu.x, top: gamepadContextMenu.y }}
                  onClick={e => e.stopPropagation()}
                >
                  <div className="gamepad-context-menu__title">{emu.name}</div>
                  {isInstalled ? (
                    <button
                      className="gamepad-context-menu__btn gamepad-context-menu__btn--play gamepad-ctx-focused"
                      onClick={() => { setGamepadContextMenu(null); handleLaunch({ name: "", path: "", console: emu.console, extension: "", size: 0 }); }}
                    >
                      <Play size={14} /> {t("emuMenu.launch")}
                    </button>
                  ) : (
                    <button
                      className="gamepad-context-menu__btn gamepad-context-menu__btn--play gamepad-ctx-focused"
                      onClick={() => { setGamepadContextMenu(null); handleInstall(emu.id); }}
                    >
                      <Download size={14} /> {t("emuMenu.install")}
                    </button>
                  )}
                  {isInstalled && (
                    <button
                      className="gamepad-context-menu__btn gamepad-context-menu__btn--danger"
                      onClick={() => { setGamepadContextMenu(null); handleUninstall(emu.id); }}
                    >
                      <Trash2 size={14} /> {t("emuMenu.uninstall")}
                    </button>
                  )}
                  <button
                    className="gamepad-context-menu__btn"
                    onClick={() => { setGamepadContextMenu(null); window.open(emu.website, "_blank"); }}
                  >
                    <ExternalLink size={14} /> {t("emuMenu.website")}
                  </button>
                </motion.div>
              </motion.div>
            );
          }
        })()}
      </AnimatePresence>

      {/* Virtual keyboard for gamepad */}
      <AnimatePresence>
        {gamepadKeyboard && (
          <motion.div
            className="gamepad-keyboard-overlay"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            onClick={() => setGamepadKeyboard(null)}
          >
            <motion.div
              className="gamepad-keyboard"
              initial={{ opacity: 0, y: 40 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: 40 }}
              onClick={e => e.stopPropagation()}
            >
              <div className="gamepad-keyboard__preview">
                {gamepadKeyboard.inputEl.value}<span className="gamepad-keyboard__cursor">|</span>
              </div>
              <div className="gamepad-keyboard__grid">
                {VIRTUAL_KB_KEYS.map((key, i) => (
                  <button
                    key={i}
                    className={`gamepad-keyboard__key ${i === gamepadKeyboard.keyIdx ? "gamepad-keyboard__key--focused" : ""} ${key === "⌫" ? "gamepad-keyboard__key--backspace" : ""} ${key === "OK" ? "gamepad-keyboard__key--ok" : ""} ${key === " " ? "gamepad-keyboard__key--space" : ""}`}
                    onClick={() => {
                      const kb = gamepadKeyboard;
                      const nativeInputValueSetter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value')!.set!;
                      if (key === "⌫") {
                        nativeInputValueSetter.call(kb.inputEl, kb.inputEl.value.slice(0, -1));
                      } else if (key === "OK") {
                        setGamepadKeyboard(null);
                        return;
                      } else {
                        nativeInputValueSetter.call(kb.inputEl, kb.inputEl.value + key);
                      }
                      kb.inputEl.dispatchEvent(new Event('input', { bubbles: true }));
                    }}
                  >
                    {key === " " ? "␣" : key}
                  </button>
                ))}
              </div>
              <div className="gamepad-keyboard__hints">
                <span>A = taper</span>
                <span>X = effacer</span>
                <span>B = fermer</span>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>

      <AnimatePresence>
        {downloading.length > 0 && (
          <motion.div
            className="download-banner"
            initial={{ opacity: 0, y: 40 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: 40 }}
          >
            <div className="download-banner__icon">
              <Download size={16} className="download-banner__pulse" />
            </div>
            <div className="download-banner__content">
              {downloading.map(id => {
                const name = downloadNames[id] || id;
                const stats = downloadProgress[id];
                const progress = stats?.progress || 0;
                const speed = stats?.speed_bps || 0;
                const eta = stats?.eta || 0;
                const formatBytes = (bytes: number) => {
                  if (bytes === 0) return '0 B';
                  const k = 1024;
                  const sizes = ['B', 'KB', 'MB', 'GB'];
                  const i = Math.floor(Math.log(bytes) / Math.log(k));
                  return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i];
                };
                const formatEta = (s: number) => {
                  if (s <= 0) return '';
                  if (s < 60) return `${s}s`;
                  return `${Math.floor(s / 60)}m${s % 60}s`;
                };
                const statusLabel = stats?.status === "extracting" ? t("store.extracting")
                  : stats?.status === "human_check" ? t("store.vimmWindowHint")
                  : stats?.status === "no_file" ? t("store.vimmNoFile")
                  : stats?.status === "done" ? t("store.done")
                  : `${progress}%${speed > 0 ? ` · ${formatBytes(speed)}/s` : ''}${eta > 0 ? ` · ${formatEta(eta)}` : ''}`;
                return (
                  <div key={id} className="download-banner__item">
                    <div className="download-banner__info">
                      <span className="download-banner__name">{name}</span>
                      <span className="download-banner__stats">
                        {statusLabel}
                      </span>
                    </div>
                    <div className="download-banner__bar">
                      <div className="download-banner__bar-fill" style={{ width: `${progress}%` }} />
                    </div>
                  </div>
                );
              })}
            </div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* Right-click context menu on game cards */}
      {versusModal && (
        <div className="modal-backdrop" onClick={() => setVersusModal(null)}>
          <motion.div className="versus-modal" onClick={(e) => e.stopPropagation()} initial={{ opacity: 0, scale: 0.9 }} animate={{ opacity: 1, scale: 1 }}>
            <h2><Swords size={20} /> Défier {versusModal.friendName}</h2>
            <div className="versus-modal__field">
              <label>{t("versus.type")}</label>
              <select value={versusForm.type} onChange={(e) => setVersusForm({ ...versusForm, type: e.target.value })} className="versus-modal__select gamepad-nav-item" tabIndex={0}>
                <option value="playtime">{t("versus.playtime")}</option>
                <option value="launches">{t("versus.launches")}</option>
                <option value="streak">{t("versus.streak")}</option>
              </select>
            </div>
            <div className="versus-modal__field">
              <label>{t("versus.specificGame")}</label>
              <input className="versus-modal__input gamepad-nav-item" tabIndex={0} placeholder={t("versusUi.allGames")} value={versusForm.game} onChange={(e) => setVersusForm({ ...versusForm, game: e.target.value })} />
            </div>
            <div className="versus-modal__field">
              <label>{t("versus.duration")}</label>
              <select value={versusForm.days} onChange={(e) => setVersusForm({ ...versusForm, days: parseInt(e.target.value) })} className="versus-modal__select gamepad-nav-item" tabIndex={0}>
                <option value={3}>{t("versusUi.days", { n: 3 })}</option>
                <option value={7}>{t("versusUi.days", { n: 7 })}</option>
                <option value={14}>{t("versusUi.days", { n: 14 })}</option>
                <option value={30}>{t("versusUi.days", { n: 30 })}</option>
              </select>
            </div>
            <div className="versus-modal__actions">
              <button className="btn btn--ghost" onClick={() => setVersusModal(null)}>{t("versusUi.cancel")}</button>
              <button className="btn btn--primary" onClick={handleCreateVersus}><Swords size={14} /> {t("versus.sendChallenge")}</button>
            </div>
          </motion.div>
        </div>
      )}

      {page !== "lobby" && lobbyUi}

      {romContextMenu && (
        <div className="rom-context-overlay" onClick={() => setRomContextMenu(null)}>
          <div className="rom-context-menu" style={{ left: romContextMenu.x, top: romContextMenu.y }} onClick={(e) => e.stopPropagation()}>
            <button className="rom-context-menu__btn" onClick={() => { handleLaunch(romContextMenu.rom); setRomContextMenu(null); }}>
              <Play size={14} /> {t("gameMenu.play")}
            </button>
            <button className="rom-context-menu__btn" onClick={() => { setCoverPickerRom(romContextMenu.rom); setRomContextMenu(null); }}>
              <ImagePlus size={14} /> {t("coverPicker.menu")}
            </button>
            <button className="rom-context-menu__btn" onClick={() => { handleToggleFavorite(romContextMenu.rom); setRomContextMenu(null); }}>
              {playtime.games[`${romContextMenu.rom.console}::${romContextMenu.rom.name}`]?.favorite ? t("gameMenu.removeFavorite") : t("gameMenu.addFavorite")}
            </button>
            <button className="rom-context-menu__btn" onClick={() => { handleOpenNotes(romContextMenu.rom); setRomContextMenu(null); }}>
              <StickyNote size={14} /> {t("gameMenu.notes")}
            </button>
            <div className="rom-context-menu__sep" />
            {playtime.collections.map(col => {
              const inCol = col.games.includes(`${romContextMenu.rom.console}::${romContextMenu.rom.name}`);
              return (
                <button key={col.name} className="rom-context-menu__btn" onClick={() => {
                  if (inCol) handleRemoveFromCollection(col.name, romContextMenu.rom);
                  else handleAddToCollection(col.name, romContextMenu.rom);
                  setRomContextMenu(null);
                }}>
                  <Package size={14} /> {inCol ? `✓ ${col.name}` : `+ ${col.name}`}
                </button>
              );
            })}
            <button className="rom-context-menu__btn" onClick={() => { setRomContextMenu(null); setShowCollectionModal(true); }}>
              <Package size={14} /> {t("gameMenu.newCollection")}
            </button>
            <button className="rom-context-menu__btn" onClick={async () => {
              const entries = await invoke<{ path: string; data_url: string }[]>("get_screenshots", { gameName: romContextMenu.rom.name, console: romContextMenu.rom.console });
              setScreenshotGallery({ gameName: romContextMenu.rom.name, console: romContextMenu.rom.console, entries });
              setRomContextMenu(null);
            }}>
              <Camera size={14} /> {t("gameMenu.screenshots")}
            </button>
            <button className="rom-context-menu__btn" onClick={() => { setSaveStatesRom(romContextMenu.rom); setRomContextMenu(null); }}>
              <Save size={14} /> {t("saveStates.menu")}
            </button>
            {romContextMenu.rom.console === "Nintendo Switch" && (
              <button className="rom-context-menu__btn" onClick={() => { setModsRom(romContextMenu.rom); setRomContextMenu(null); }}>
                <Boxes size={14} /> {t("gameMenu.mods")}
              </button>
            )}
            <button className="rom-context-menu__btn" onClick={() => { setSpeedrunRom(romContextMenu.rom); setRomContextMenu(null); }}>
              <Timer size={14} /> {t("speedrun.menu")}
            </button>
            <div className="rom-context-menu__sep" />
            <button className="rom-context-menu__btn" onClick={() => { setRomContextMenu(null); handleOpenGuide(romContextMenu.rom); }}>
              <BookOpen size={14} /> {t("gameMenu.guide")}
            </button>
            <button className="rom-context-menu__btn" onClick={() => { setRomContextMenu(null); handleOpenReviews(romContextMenu.rom); }}>
              <MessageCircle size={14} /> {t("gameMenu.reviews")}
            </button>
            <button className="rom-context-menu__btn" onClick={() => { setRomContextMenu(null); handleShowRecommendations(romContextMenu.rom); }}>
              <Sparkles size={14} /> {t("gameMenu.similar")}
            </button>
            {user && lobbyEmulatorFor(romContextMenu.rom.console) && (
              <button className="rom-context-menu__btn" onClick={() => { setRomContextMenu(null); handleCreateLobby(romContextMenu.rom); }}>
                <Users size={14} /> {t("lobby.createLobby")}
              </button>
            )}
            <div className="rom-context-menu__sep" />
            <button className="rom-context-menu__btn rom-context-menu__btn--danger" onClick={() => { handleDeleteRom(romContextMenu.rom); setRomContextMenu(null); }}>
              <Trash2 size={14} /> {t("gameMenu.delete")}
            </button>
          </div>
        </div>
      )}

      {speedrunRom && (
        <SpeedrunModal rom={speedrunRom} t={t} onClose={closeSpeedrun} onNotify={showToast} />
      )}

      {coverPickerRom && (
        <CoverPicker rom={coverPickerRom} t={t} onClose={closeCoverPicker} onNotify={showToast} />
      )}

      {modsRom && (
        <ModsModal rom={modsRom} t={t} onClose={closeMods} onOpenEmulators={openModsEmulators} onNotify={showToast} />
      )}

      {saveStatesRom && (
        <SaveStatesModal
          rom={saveStatesRom}
          t={t}
          locale={locale}
          userId={user?.id ?? null}
          friends={shareFriends}
          onClose={closeSaveStates}
          onResume={(slot) => { const rom = saveStatesRom; setSaveStatesRom(null); handleLaunch(rom, slot); }}
          onNotify={showToast}
          onShared={(friend) => {
            if (!user) return;
            supabase.from("messages").insert({
              sender_id: user.id,
              receiver_id: friend.id,
              content: tl("saveStates.chatMessage", { game: saveStatesRom.name }),
            }).then(() => {}, () => {});
          }}
        />
      )}

      {/* Screenshots Gallery Modal */}
      {screenshotGallery && (
        <div className="rom-context-overlay" onClick={() => setScreenshotGallery(null)}>
          <div className="screenshot-gallery" onClick={(e) => e.stopPropagation()}>
            <div className="screenshot-gallery__header">
              <h3><Camera size={16} /> {screenshotGallery.gameName}</h3>
              <button className="btn btn--ghost btn--sm" onClick={() => setScreenshotGallery(null)}><X size={14} /></button>
            </div>
            {screenshotGallery.entries.length === 0 ? (
              <p className="settings__field-desc" style={{ textAlign: "center", padding: 40 }}>
                {t("screenshotsUi.none")} <strong>Ctrl+F12</strong> {t("screenshotsUi.noneEnd")}
              </p>
            ) : (
              <div className="screenshot-gallery__grid">
                {screenshotGallery.entries.map(s => (
                  <div key={s.path} className="screenshot-gallery__item">
                    <img src={s.data_url} alt="" onClick={() => setScreenshotLightbox(s.data_url)} />
                    <button className="screenshot-gallery__delete gamepad-nav-item" onClick={async () => {
                      try {
                        await invoke("delete_screenshot", { path: s.path });
                      } catch (e) {
                        showToast(tl("screenshotsUi.deleteFailed", { error: String(e) }), "error");
                        return;
                      }
                      setScreenshotGallery(prev => prev ? { ...prev, entries: prev.entries.filter(x => x.path !== s.path) } : null);
                    }}><Trash2 size={12} /></button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      )}

      {/* All Screenshots Gallery Modal */}
      {showAllScreenshots && (
        <div className="rom-context-overlay" onClick={() => setShowAllScreenshots(false)}>
          <div className="screenshot-gallery screenshot-gallery--all" onClick={(e) => e.stopPropagation()}>
            <div className="screenshot-gallery__header">
              <h3><Camera size={16} /> {t("screenshotsUi.all")}</h3>
              <button className="btn btn--ghost btn--sm" onClick={() => setShowAllScreenshots(false)}><X size={14} /></button>
            </div>
            {allScreenshots.length === 0 ? (
              <p className="settings__field-desc" style={{ textAlign: "center", padding: 40 }}>
                {t("screenshotsUi.none")} <strong>Ctrl+F12</strong> {t("screenshotsUi.noneEnd")}
              </p>
            ) : (
              <div className="screenshot-gallery__games">
                {allScreenshots.map(group => (
                  <div key={`${group.console}-${group.game_name}`} className="screenshot-gallery__game-section">
                    <h4 className="screenshot-gallery__game-title">{group.game_name} <span style={{ opacity: 0.5, fontSize: 12 }}>({group.console})</span></h4>
                    <div className="screenshot-gallery__grid">
                      {group.screenshots.map(s => (
                        <div key={s.path} className="screenshot-gallery__item">
                          <img src={s.data_url} alt="" onClick={() => setScreenshotLightbox(s.data_url)} />
                          <button className="screenshot-gallery__delete gamepad-nav-item" onClick={async () => {
                            try {
                              await invoke("delete_screenshot", { path: s.path });
                            } catch (e) {
                              showToast(tl("screenshotsUi.deleteFailed", { error: String(e) }), "error");
                              return;
                            }
                            setAllScreenshots(prev => prev.map(g =>
                              g.game_name === group.game_name && g.console === group.console
                                ? { ...g, screenshots: g.screenshots.filter(x => x.path !== s.path) }
                                : g
                            ).filter(g => g.screenshots.length > 0));
                          }}><Trash2 size={12} /></button>
                        </div>
                      ))}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      )}



      {/* Screenshot Lightbox */}
      {screenshotLightbox && (
        <div className="screenshot-lightbox" onClick={() => setScreenshotLightbox(null)}>
          <img src={screenshotLightbox} alt="" />
          <button className="screenshot-lightbox__close" onClick={() => setScreenshotLightbox(null)}><X size={20} /></button>
        </div>
      )}

      {/* Collections Modal */}
      <AnimatePresence>
        {showCollectionModal && (
          <motion.div
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            className="notes-modal-overlay"
            onClick={() => setShowCollectionModal(false)}
          >
            <motion.div
              initial={{ scale: 0.9, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              exit={{ scale: 0.95, opacity: 0 }}
              className="notes-modal"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="notes-modal__header">
                <Package size={16} />
                <span>{t("collectionsUi.title")}</span>
                <button className="btn btn--ghost btn--sm" onClick={() => setShowCollectionModal(false)}><X size={14} /></button>
              </div>
              <div style={{ display: "flex", gap: 8, marginBottom: 12 }}>
                <input
                  className="settings__field-input"
                  value={newCollectionName}
                  onChange={(e) => setNewCollectionName(e.target.value)}
                  placeholder={t("collectionsUi.newPlaceholder")}
                  onKeyDown={(e) => { if (e.key === "Enter" && newCollectionName.trim()) handleCreateCollection(newCollectionName.trim()); }}
                  style={{ flex: 1 }}
                />
                <button className="btn btn--primary btn--sm" onClick={() => { if (newCollectionName.trim()) handleCreateCollection(newCollectionName.trim()); }} disabled={!newCollectionName.trim()}>
                  <Check size={14} /> {t("collectionsUi.create")}
                </button>
              </div>
              {playtime.collections.length === 0 ? (
                <p style={{ fontSize: "0.8rem", color: "var(--text-muted)" }}>{t("collectionsUi.none")}</p>
              ) : (
                <div style={{ display: "flex", flexDirection: "column", gap: 6, maxHeight: 250, overflowY: "auto" }}>
                  {playtime.collections.map(col => (
                    <div key={col.name} style={{ display: "flex", justifyContent: "space-between", alignItems: "center", padding: "8px 10px", borderRadius: 6, background: "color-mix(in srgb, var(--ink) 3%, transparent)", border: "1px solid var(--border)" }}>
                      <div>
                        <div style={{ fontWeight: 600, fontSize: "0.85rem" }}>{col.name}</div>
                        <div style={{ fontSize: "0.7rem", color: "var(--text-muted)" }}>{col.games.length} jeu{col.games.length > 1 ? "x" : ""}</div>
                      </div>
                      <button className="btn btn--danger btn--sm" onClick={() => handleDeleteCollection(col.name)}><Trash2 size={12} /></button>
                    </div>
                  ))}
                </div>
              )}
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* Notes Modal */}
      <AnimatePresence>
        {notesModal && (
          <motion.div
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            className="notes-modal-overlay"
            onClick={() => setNotesModal(null)}
          >
            <motion.div
              initial={{ scale: 0.9, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              exit={{ scale: 0.95, opacity: 0 }}
              className="notes-modal"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="notes-modal__header">
                <StickyNote size={16} />
                <span>Notes — {notesModal.rom.name}</span>
                <button className="btn btn--ghost btn--sm" onClick={() => setNotesModal(null)}><X size={14} /></button>
              </div>
              <textarea
                className="notes-modal__textarea"
                value={notesModal.text}
                onChange={(e) => setNotesModal({ ...notesModal, text: e.target.value })}
                placeholder={t("notesUi.placeholder")}
                autoFocus
              />
              <div className="notes-modal__actions">
                <button className="btn btn--ghost btn--sm" onClick={() => setNotesModal(null)}>{t("notesUi.cancel")}</button>
                <button className="btn btn--primary btn--sm" onClick={handleSaveNotes}><Check size={14} /> {t("notesUi.save")}</button>
              </div>
            </motion.div>
          </motion.div>
        )}
        {recsModal && (
          <motion.div
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            className="notes-modal-overlay"
            onClick={() => setRecsModal(null)}
          >
            <motion.div
              initial={{ scale: 0.9, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              exit={{ scale: 0.95, opacity: 0 }}
              className="recs-modal"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="recs-modal__header">
                <Sparkles size={16} />
                <span>Si t'as aimé {recsModal.rom.name}...</span>
                <button className="btn btn--ghost btn--sm" onClick={() => setRecsModal(null)}><X size={14} /></button>
              </div>
              <div className="recs-modal__list">
                {recsModal.recs.length === 0 ? (
                  <p className="recs-modal__empty">{t("recsUi.none")}</p>
                ) : (
                  recsModal.recs.map((rec) => (
                    <div key={rec.name} className="recs-modal__item">
                      <div className="recs-modal__item-info">
                        <span className="recs-modal__item-name">{rec.name}</span>
                        <span className="recs-modal__item-console">{rec.console}</span>
                        <div className="recs-modal__item-tags">
                          {rec.tags.slice(0, 3).map(t => <span key={t} className="recs-modal__tag">{t}</span>)}
                        </div>
                      </div>
                      <button
                        className="btn btn--primary btn--sm"
                        onClick={() => { setRecsModal(null); setStoreMode("vimm"); setVimmSearch(rec.name); setPage("store"); }}
                      >
                        <Search size={12} /> {t("recsUi.find")}
                      </button>
                    </div>
                  ))
                )}
              </div>
            </motion.div>
          </motion.div>
        )}
        {reviewsModal && (
          <motion.div
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            className="notes-modal-overlay"
            onClick={() => setReviewsModal(null)}
          >
            <motion.div
              initial={{ scale: 0.9, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              exit={{ scale: 0.95, opacity: 0 }}
              className="reviews-modal"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="reviews-modal__header">
                <MessageCircle size={16} />
                <span>Avis — {reviewsModal.rom.name}</span>
                <button className="btn btn--ghost btn--sm" onClick={() => setReviewsModal(null)}><X size={14} /></button>
              </div>
              {user && (
                <div className="reviews-modal__form">
                  <div className="reviews-modal__stars">
                    {[1, 2, 3, 4, 5].map(s => (
                      <button key={s} className={`reviews-modal__star gamepad-nav-item ${reviewDraft.rating >= s ? "reviews-modal__star--filled" : ""}`} onClick={() => setReviewDraft(d => ({ ...d, rating: d.rating === s ? 0 : s }))}>★</button>
                    ))}
                  </div>
                  <textarea
                    className="reviews-modal__textarea gamepad-nav-item"
                    value={reviewDraft.comment}
                    onChange={(e) => setReviewDraft(d => ({ ...d, comment: e.target.value }))}
                    placeholder={t("reviewsUi.placeholder")}
                    rows={2}
                  />
                  <div className="reviews-modal__form-actions">
                    <button className="btn btn--primary btn--sm" disabled={reviewDraft.rating === 0} onClick={handleSubmitReview}>
                      <Send size={12} /> {t("guidesUi.publish")}
                    </button>
                    {reviewsModal.reviews.some((r: any) => r.user_id === user.id) && (
                      <button className="btn btn--ghost btn--sm" onClick={handleDeleteReview}><Trash2 size={12} /> {t("reviewsUi.deleteMine")}</button>
                    )}
                  </div>
                </div>
              )}
              {!user && <p className="reviews-modal__login-hint">{t("reviewsUi.signIn")}</p>}
              <div className="reviews-modal__list">
                {reviewsModal.loading ? (
                  <p className="reviews-modal__empty">{t("reviewsUi.loading")}</p>
                ) : reviewsModal.reviews.length === 0 ? (
                  <p className="reviews-modal__empty">{t("reviewsUi.none")}</p>
                ) : (
                  reviewsModal.reviews.map((r: any) => (
                    <div key={r.id} className="reviews-modal__review">
                      <div className="reviews-modal__review-header">
                        {r.profiles?.avatar_url && <img src={r.profiles.avatar_url} className="reviews-modal__avatar" alt="" />}
                        <span className="reviews-modal__username">{r.profiles?.username || t("friendsUi.anonymous")}</span>
                        <span className="reviews-modal__review-stars">{"★".repeat(r.rating)}{"☆".repeat(5 - r.rating)}</span>
                        <span className="reviews-modal__date">{new Date(r.created_at).toLocaleDateString(dateLocale)}</span>
                      </div>
                      {r.comment && <p className="reviews-modal__comment">{r.comment}</p>}
                    </div>
                  ))
                )}
              </div>
            </motion.div>
          </motion.div>
        )}
        {guideModal && (
          <motion.div
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            className="notes-modal-overlay"
            onClick={() => setGuideModal(null)}
          >
            <motion.div
              initial={{ scale: 0.9, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              exit={{ scale: 0.95, opacity: 0 }}
              className="guide-modal"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="guide-modal__header">
                <BookOpen size={16} />
                <span>Guide — {guideModal.rom.name}</span>
                <button className="btn btn--ghost btn--sm" onClick={() => setGuideModal(null)}><X size={14} /></button>
              </div>
              <div className="guide-modal__tabs">
                {(["presentation", "tips", "achievements", "secrets"] as const).map(tab => (
                  <button
                    key={tab}
                    className={`guide-modal__tab gamepad-nav-item ${guideModal.tab === tab ? "guide-modal__tab--active" : ""}`}
                    onClick={() => setGuideModal({ ...guideModal, tab, writing: false })}
                  >
                    {tab === "presentation" ? t("guidesUi.tabPresentation") : tab === "tips" ? t("guidesUi.tabTips") : tab === "achievements" ? t("guidesUi.tabAchievements") : t("guidesUi.tabSecrets")}
                  </button>
                ))}
              </div>
              <div className="guide-modal__content">
                {guideModal.loading ? (
                  <p className="guide-modal__empty">{t("guidesUi.loading")}</p>
                ) : (() => {
                  const filtered = guideModal.guides.filter((g: any) => g.section === guideModal.tab);
                  const scraped = guideModal.scraped;
                  const hasScrapedContent = (guideModal.tab === "presentation" && scraped?.summary) ||
                    (guideModal.tab === "achievements" && scraped?.achievements && scraped.achievements.length > 0);
                  return (
                    <>
                      {guideModal.tab === "presentation" && scraped?.summary && (
                        <div className="guide-modal__scraped">
                          <div className="guide-modal__scraped-badge">Wikipedia</div>
                          <p className="guide-modal__scraped-text">{scraped.summary}</p>
                        </div>
                      )}
                      {guideModal.tab === "achievements" && scraped?.achievements && scraped.achievements.length > 0 && (
                        <div className="guide-modal__scraped">
                          <div className="guide-modal__scraped-badge">RetroAchievements — {scraped.achievements.length} succès</div>
                          <div className="guide-modal__achievements-list">
                            {scraped.achievements.slice(0, 30).map((ach, i) => (
                              <div key={i} className="guide-modal__achievement">
                                {ach.badge_url && <img src={ach.badge_url} className="guide-modal__achievement-badge" alt="" />}
                                <div className="guide-modal__achievement-info">
                                  <span className="guide-modal__achievement-title">{ach.title}</span>
                                  <span className="guide-modal__achievement-desc">{ach.description}</span>
                                </div>
                                <span className="guide-modal__achievement-points">{ach.points} pts</span>
                              </div>
                            ))}
                          </div>
                        </div>
                      )}
                      {filtered.length === 0 && !guideModal.writing && !hasScrapedContent ? (
                        <div className="guide-modal__empty">
                          <p>{t("guidesExtra.noInSection")}</p>
                          {user && <button className="btn btn--primary btn--sm" onClick={() => setGuideModal({ ...guideModal, writing: true })}><BookOpen size={12} /> {t("guidesUi.writeFirst")}</button>}
                        </div>
                      ) : (
                        <>
                          {filtered.map((g: any) => (
                            <div key={g.id} className="guide-modal__entry">
                              <div className="guide-modal__entry-header">
                                {g.profile?.avatar_url && <img src={g.profile.avatar_url} className="guide-modal__avatar" alt="" />}
                                <span className="guide-modal__author">{g.profile?.username || t("friendsUi.anonymous")}</span>
                                <span className="guide-modal__date">{new Date(g.created_at).toLocaleDateString(dateLocale)}</span>
                                <button
                                  className={`guide-modal__vote-btn gamepad-nav-item ${guideVotes.includes(g.id) ? "guide-modal__vote-btn--active" : ""}`}
                                  onClick={() => handleVoteGuide(g.id)}
                                  title={t("guidesUi.useful")}
                                >
                                  <ThumbsUp size={12} /> {g.upvotes}
                                </button>
                                {g.user_id === user?.id && (
                                  <button className="btn btn--ghost btn--sm" onClick={() => handleDeleteGuide(g.id)} title={t("guidesUi.delete")}><Trash2 size={12} /></button>
                                )}
                              </div>
                              <h4 className="guide-modal__entry-title">{g.title}</h4>
                              <div className="guide-modal__entry-content">{g.content}</div>
                            </div>
                          ))}
                          {!guideModal.writing && user && (
                            <button className="btn btn--ghost btn--sm" style={{ marginTop: 12 }} onClick={() => setGuideModal({ ...guideModal, writing: true })}>
                              + Ajouter un guide
                            </button>
                          )}
                        </>
                      )}
                    </>
                  );
                })()}
                {guideModal.writing && user && (
                  <div className="guide-modal__write">
                    <input
                      className="guide-modal__write-title gamepad-nav-item"
                      value={guideDraft.title}
                      onChange={(e) => setGuideDraft(d => ({ ...d, title: e.target.value }))}
                      placeholder={t("guides.titlePlaceholder")}
                      autoFocus
                    />
                    <textarea
                      className="guide-modal__write-content gamepad-nav-item"
                      value={guideDraft.content}
                      onChange={(e) => setGuideDraft(d => ({ ...d, content: e.target.value }))}
                      placeholder={t("guides.contentPlaceholder")}
                      rows={6}
                    />
                    <div className="guide-modal__write-actions">
                      <button className="btn btn--ghost btn--sm" onClick={() => setGuideModal({ ...guideModal, writing: false })}>{t("guidesUi.cancel")}</button>
                      <button className="btn btn--primary btn--sm" disabled={!guideDraft.title.trim() || !guideDraft.content.trim()} onClick={handleSubmitGuide}>
                        <Send size={12} /> {t("guidesUi.publish")}
                      </button>
                    </div>
                  </div>
                )}
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* Launch Splash */}
      <AnimatePresence>
        {launchSplash && (
          <motion.div
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.3 }}
            className="launch-splash"
          >
            <motion.div
              initial={{ scale: 0.5, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              exit={{ scale: 1.2, opacity: 0 }}
              transition={{ type: "spring", stiffness: 200, damping: 20 }}
              className="launch-splash__content"
            >
              <div className="launch-splash__console-icon">
                {launchSplash.console.includes("Switch") ? "🎮" :
                 launchSplash.console.includes("Wii U") ? "🎮" :
                 launchSplash.console.includes("Wii") ? "🕹️" :
                 launchSplash.console.includes("GameCube") ? "🟣" :
                 launchSplash.console.includes("Nintendo 64") ? "🔴" :
                 launchSplash.console.includes("SNES") || launchSplash.console.includes("Super Nintendo") ? "🟪" :
                 launchSplash.console.includes("NES") ? "⬜" :
                 launchSplash.console.includes("Game Boy") ? "🟩" :
                 launchSplash.console.includes("DS") || launchSplash.console.includes("3DS") ? "📱" :
                 launchSplash.console.includes("PlayStation") || launchSplash.console.includes("PS") ? "🔵" :
                 launchSplash.console.includes("PSP") ? "⚫" :
                 launchSplash.console.includes("Xbox") ? "🟢" :
                 launchSplash.console.includes("Dreamcast") ? "🌀" :
                 launchSplash.console.includes("Sega") || launchSplash.console.includes("Mega Drive") ? "🔷" :
                 "🎮"}
              </div>
              <div className="launch-splash__game">{launchSplash.gameName}</div>
              <div className="launch-splash__console-name">{launchSplash.console}</div>
              <motion.div
                className="launch-splash__bar"
                initial={{ scaleX: 0 }}
                animate={{ scaleX: 1 }}
                transition={{ duration: 2.2, ease: "linear" }}
              />
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* Session Recap Popup */}
      <AnimatePresence>
        {sessionRecap && (
          <motion.div
            initial={{ opacity: 0, y: 40, scale: 0.9 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 20, scale: 0.95 }}
            className="session-recap"
            onClick={() => setSessionRecap(null)}
          >
            <div className="session-recap__header">
              <Gamepad2 size={20} />
              <span>{t("session.ended")}</span>
            </div>
            <div className="session-recap__game">{sessionRecap.gameName}</div>
            <div className="session-recap__console">{sessionRecap.console}</div>
            <div className="session-recap__stats">
              <div className="session-recap__stat">
                <span className="session-recap__stat-value">
                  {sessionRecap.sessionSeconds >= 3600
                    ? `${Math.floor(sessionRecap.sessionSeconds / 3600)}h${String(Math.floor((sessionRecap.sessionSeconds % 3600) / 60)).padStart(2, '0')}`
                    : sessionRecap.sessionSeconds >= 60
                    ? `${Math.floor(sessionRecap.sessionSeconds / 60)} min`
                    : `${sessionRecap.sessionSeconds}s`}
                </span>
                <span className="session-recap__stat-label">{t("sessionUi.thisSession")}</span>
              </div>
              <div className="session-recap__stat">
                <span className="session-recap__stat-value">{sessionRecap.totalLaunches}</span>
                <span className="session-recap__stat-label">launch{sessionRecap.totalLaunches > 1 ? "es" : ""}</span>
              </div>
              <div className="session-recap__stat">
                <span className="session-recap__stat-value">
                  {sessionRecap.totalSeconds >= 3600
                    ? `${Math.floor(sessionRecap.totalSeconds / 3600)}h${String(Math.floor((sessionRecap.totalSeconds % 3600) / 60)).padStart(2, '0')}`
                    : `${Math.floor(sessionRecap.totalSeconds / 60)} min`}
                </span>
                <span className="session-recap__stat-label">{t("sessionUi.total")}</span>
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>


      <AchievementCelebration queue={celebrations} onDone={dismissCelebration} t={t} />
      {toastsUi}

      {/* ===== ACCOUNT MODAL (RESTRICTED) ===== */}
      <AnimatePresence>
        {showAccountModal && user && (
          <motion.div
            className="account-overlay"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            onClick={() => setShowAccountModal(false)}
          >
            <motion.div
              className="account-modal"
              initial={{ opacity: 0, scale: 0.95, y: 10 }}
              animate={{ opacity: 1, scale: 1, y: 0 }}
              exit={{ opacity: 0, scale: 0.95, y: 10 }}
              onClick={(e) => e.stopPropagation()}
            >
              <div className="account-modal__header">
                <h2 className="account-modal__title">{t("account.title")}</h2>
                <button className="account-modal__close" onClick={() => setShowAccountModal(false)}>
                  <X size={20} />
                </button>
              </div>

              <div className="account-modal__content">
                {/* Avatar Section */}
                <div className="account-modal__section">
                  <label className="account-modal__label">{t("account.picture")}</label>
                  <div className="account-modal__avatar-container">
                    <div className="account-modal__avatar-wrapper">
                      {profile?.avatar_url ? (
                        <img src={`${profile.avatar_url}${avatarCacheKey ? `?v=${avatarCacheKey}` : ""}`} alt={t("account.avatar")} className="account-modal__avatar" />
                      ) : (
                        <div className="account-modal__avatar-placeholder">
                          <UserIcon size={32} />
                        </div>
                      )}
                      <label className="account-modal__avatar-edit">
                        <Camera size={16} />
                        <input type="file" accept="image/*" onChange={handleAvatarUpload} hidden />
                      </label>
                    </div>
                    <div className="account-modal__avatar-info">
                      <p className="account-modal__text">{t("account.uploadHint")}</p>
                      <p className="account-modal__hint">{t("account.maxSize")}</p>
                    </div>
                  </div>
                </div>

                {/* Profile showcase editor */}
                <div className="account-modal__section">
                  <label className="account-modal__label">{t("profile.customize")}</label>
                  {myShowcaseLoadError && (
                    <div className="account-modal__text">
                      <p>{t("profile.showcaseLoadError")}</p>
                      <button type="button" className="btn btn--sm gamepad-nav-item" onClick={() => setMyShowcaseReload((n) => n + 1)}>
                        {t("profile.retry")}
                      </button>
                    </div>
                  )}
                  {myShowcaseLoaded && (
                    <ShowcaseEditor
                      initial={myShowcase}
                      games={showcaseGames}
                      unlocked={achievements.filter((a) => a.unlocked).map((a) => ({ id: a.id, name: a.name, icon: a.icon }))}
                      onSave={async (s) => {
                        try {
                          await saveShowcase(user.id, s);
                          setMyShowcase(s);
                          invoke("log_event", { level: "INFO", message: "Profil: personnalisation enregistrée" }).catch(() => {});
                          showToast(t("toast.showcaseSaved"), "success");
                        } catch (err) {
                          const msg = err instanceof Error ? err.message : String(err);
                          invoke("log_event", { level: "ERROR", message: `Profil: enregistrement de la personnalisation → échec: ${msg}` }).catch(() => {});
                          const key = showcaseSaveErrorKey(msg);
                          showToast(key === "toast.showcaseBadgeNotSynced" ? t("toast.showcaseBadgeNotSynced") : t("toast.showcaseError", { error: msg }), "error");
                          throw err;
                        }
                      }}
                    />
                  )}
                </div>

                {/* Gaming Profile Section — kept minimal here; full stats live on the web profile */}
                {profileStats && (profileStats.total_seconds > 0 || profileStats.favorite_count > 0) && (
                  <div className="account-modal__section">
                    <label className="account-modal__label">{t("account.gamingProfile")}</label>
                    <div className="gaming-profile">
                      <div className="gaming-profile__tiles">
                        <div className="gaming-profile__tile">
                          <div className="gaming-profile__tile-value">{formatPlaytime(profileStats.total_seconds) || "0m"}</div>
                          <div className="gaming-profile__tile-label">{t("account.totalPlaytime")}</div>
                        </div>
                        <div className="gaming-profile__tile">
                          <div className="gaming-profile__tile-value">{profileStats.games_played}</div>
                          <div className="gaming-profile__tile-label">{t("account.gamesPlayed")}</div>
                        </div>
                      </div>
                    </div>
                  </div>
                )}

                {/* Achievements Section */}
                <div className="account-modal__section">
                  <label className="account-modal__label">
                    Achievements {achievementRank.icon} {achievementRank.rank} — {achievementRank.count}/{achievementRank.total}
                  </label>
                  <div className="achievements-grid">
                    {achievements.map((a) => (
                      <div
                        key={a.id}
                        className={`achievement-badge ${a.unlocked ? "achievement-badge--unlocked" : ""} ${a.hidden && !a.unlocked ? "achievement-badge--hidden" : ""}`}
                        title={a.hidden && !a.unlocked ? t("account.secretAchievement") : a.unlocked ? t("account.unlockedOn", { name: a.name, description: a.description, date: a.unlocked_at ? new Date(a.unlocked_at).toLocaleDateString(dateLocale) : "" }) : t("account.achievementTitle", { name: a.name, description: a.description })}
                      >
                        <span className="achievement-badge__icon">{a.hidden && !a.unlocked ? "❓" : a.icon}</span>
                        <span className="achievement-badge__name">{a.hidden && !a.unlocked ? "???" : a.name}</span>
                      </div>
                    ))}
                  </div>
                </div>

                {/* Username Section */}
                <div className="account-modal__section">
                  <label className="account-modal__label">{t("account.displayName")}</label>
                  <div className="account-modal__field">
                    <UserIcon size={16} className="account-modal__field-icon" />
                    <input
                      type="text"
                      className="account-modal__input"
                      value={newPseudo || profile?.username || ""}
                      onChange={(e) => setNewPseudo(e.target.value)}
                      placeholder={t("account.newPseudo")}
                    />
                    <button 
                      className="account-modal__save" 
                      onClick={handleUpdateProfile}
                      disabled={isUpdatingProfile || !newPseudo || newPseudo === profile?.username}
                    >
                      {isUpdatingProfile ? <RefreshCw size={14} className="animate-spin" /> : "Save"}
                    </button>
                  </div>
                </div>

                {/* Cloud & public profile */}
                <div className="account-modal__section">
                  <label className="account-modal__label">{t("account.publicProfile")}</label>
                  <div className="public-profile-toggle">
                    <div className="public-profile-toggle__info">
                      <div className="public-profile-toggle__title">
                        {profile?.public_profile ? "🌐 Public" : "🔒 Private"}
                      </div>
                      <div className="public-profile-toggle__desc">
                        {profile?.public_profile
                          ? t("account.publicOn")
                          : t("account.publicOff")}
                      </div>
                    </div>
                    <button
                      className={`public-profile-toggle__switch ${profile?.public_profile ? "public-profile-toggle__switch--on" : ""}`}
                      onClick={handleTogglePublicProfile}
                      disabled={isTogglingPublic}
                      title={t("account.togglePublic")}
                    >
                      <span className="public-profile-toggle__knob" />
                    </button>
                  </div>
                  {profile?.public_profile && profile.username && (
                    <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap", marginTop: 8 }}>
                      <button
                        className="btn btn--ghost btn--sm public-profile-toggle__view"
                        onClick={async () => {
                          const url = profileUrl(profile.username!);
                          await openUrl(url).catch(() => window.open(url, "_blank"));
                        }}
                      >
                        <ExternalLink size={12} /> {t("friends.viewProfile")}
                      </button>
                      <button
                        className="btn btn--ghost btn--sm"
                        onClick={async () => {
                          await navigator.clipboard.writeText(profileUrl(profile.username!));
                          showToast(tl("toast.linkCopied"), "success");
                        }}
                      >
                        <Copy size={12} /> {t("webPanel.copyLink")}
                      </button>
                      <span style={{ fontSize: 11, opacity: 0.4, fontFamily: "monospace" }}>
                        {profileUrlLabel(profile.username)}
                      </span>
                    </div>
                  )}
                </div>

                {/* Linked Accounts Section */}
                <div className="account-modal__section">
                  <label className="account-modal__label">{t("account.linked")}</label>
                  <div className="account-modal__identities">
                    {user.identities?.map((id) => (
                      <div key={id.id} className="account-modal__identity">
                        {id.provider === 'discord' && <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor"><path d="M20.317 4.37a19.791 19.791 0 0 0-4.885-1.515.074.074 0 0 0-.079.037c-.21.375-.444.864-.608 1.25a18.27 18.27 0 0 0-5.487 0 12.64 12.64 0 0 0-.617-1.25.077.077 0 0 0-.079-.037A19.736 19.736 0 0 0 3.677 4.37a.07.07 0 0 0-.032.027C.533 9.046-.32 13.58.099 18.057a.082.082 0 0 0 .031.057 19.9 19.9 0 0 0 5.993 3.03.078.078 0 0 0 .084-.028c.462-.63.874-1.295 1.226-1.994a.076.076 0 0 0-.041-.106 13.107 13.107 0 0 1-1.872-.892.077.077 0 0 1-.008-.128 10.2 10.2 0 0 0 .372-.292.074.074 0 0 1 .077-.01c3.928 1.793 8.18 1.793 12.062 0a.074.074 0 0 1 .078.01c.12.098.246.198.373.292a.077.077 0 0 1-.006.127 12.299 12.299 0 0 1-1.873.892.077.077 0 0 0-.041.107c.36.698.772 1.362 1.225 1.993a.076.076 0 0 0 .084.028 19.839 19.839 0 0 0 6.002-3.03.077.077 0 0 0 .032-.054c.5-5.177-.838-9.674-3.549-13.66a.061.061 0 0 0-.031-.03z"/></svg>}
                        {id.provider === 'google' && <svg viewBox="0 0 24 24" width="16" height="16"><path d="M22.56 12.25c0-.78-.07-1.53-.2-2.25H12v4.26h5.92a5.06 5.06 0 0 1-2.2 3.32v2.77h3.57c2.08-1.92 3.27-4.74 3.27-8.1z" fill="#4285F4"/><path d="M12 23c2.97 0 5.46-.98 7.28-2.66l-3.57-2.77c-.98.66-2.23 1.06-3.71 1.06-2.86 0-5.29-1.93-6.16-4.53H2.18v2.84C3.99 20.53 7.7 23 12 23z" fill="#34A853"/><path d="M5.84 14.09c-.22-.66-.35-1.36-.35-2.09s.13-1.43.35-2.09V7.07H2.18C1.43 8.55 1 10.22 1 12s.43 3.45 1.18 4.93l2.85-2.22.81-.62z" fill="#FBBC05"/><path d="M12 5.38c1.62 0 3.06.56 4.21 1.64l3.15-3.15C17.45 2.09 14.97 1 12 1 7.7 1 3.99 3.47 2.18 7.07l3.66 2.84c.87-2.6 3.3-4.53 6.16-4.53z" fill="#EA4335"/></svg>}
                        {id.provider === 'github' && <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor"><path d="M12 0c-6.626 0-12 5.373-12 12 0 5.302 3.438 9.8 8.207 11.387.599.111.793-.261.793-.577v-2.234c-3.338.726-4.033-1.416-4.033-1.416-.546-1.387-1.333-1.756-1.333-1.756-1.089-.745.083-.729.083-.729 1.205.084 1.839 1.237 1.839 1.237 1.07 1.834 2.807 1.304 3.492.997.107-.775.418-1.305.762-1.604-2.665-.305-5.467-1.334-5.467-5.931 0-1.311.469-2.381 1.236-3.221-.124-.303-.535-1.524.117-3.176 0 0 1.008-.322 3.301 1.23.957-.266 1.983-.399 3.003-.404 1.02.005 2.047.138 3.006.404 2.291-1.552 3.297-1.23 3.297-1.23.653 1.653.242 2.874.118 3.176.77.84 1.235 1.911 1.235 3.221 0 4.609-2.807 5.624-5.479 5.921.43.372.823 1.102.823 2.222v3.293c0 .319.192.694.801.576 4.765-1.589 8.199-6.086 8.199-11.386 0-6.627-5.373-12-12-12z"/></svg>}
                        {id.provider === 'email' && <Mail size={16} />}
                        <span className="capitalize">{id.provider}</span>
                        <ShieldCheck size={14} className="account-modal__identity-check" />
                      </div>
                    ))}
                  </div>
                </div>
              </div>

              <div className="account-modal__footer">
                <button
                  className="account-modal__logout"
                  onClick={async () => {
                    await supabase.auth.signOut();
                    setShowAccountModal(false);
                  }}
                >
                  <LogOut size={16} />
                  {t("account.signOut")}
                </button>
                <button
                  className="account-modal__web-btn"
                  onClick={async () => {
                    const { data: { session } } = await supabase.auth.getSession();
                    if (!session) return;
                    await openUrl(accountUrl());
                  }}
                >
                  <ExternalLink size={14} />
                  {t("webPanel.manageAccount")}
                </button>
                <button
                  className="account-modal__delete-btn btn gamepad-nav-item"
                  onClick={async () => {
                    if (!confirm(t("auth.deleteAccountConfirm"))) return;
                    try {
                      const { error } = await supabase.functions.invoke("delete-account");
                      if (error) throw error;
                      await supabase.auth.signOut();
                      setShowAccountModal(false);
                      showToast(t("auth.deleteAccountSuccess"), "success");
                    } catch {
                      showToast(t("auth.deleteAccountError"), "error");
                    }
                  }}
                >
                  <Trash2 size={14} />
                  {t("auth.deleteAccount")}
                </button>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* ===== RETROACHIEVEMENTS MODAL ===== */}
      <AnimatePresence>
        {raModalRom && (
          <motion.div
            className="ra-overlay"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            onClick={() => { setRaModalRom(null); setRaGameInfo(null); }}
          >
            <motion.div
              className="ra-modal"
              initial={{ opacity: 0, scale: 0.9, y: 20 }}
              animate={{ opacity: 1, scale: 1, y: 0 }}
              exit={{ opacity: 0, scale: 0.9, y: 20 }}
              onClick={(e) => e.stopPropagation()}
            >
              <button className="ra-modal__close" onClick={() => { setRaModalRom(null); setRaGameInfo(null); }}>
                <X size={18} />
              </button>

              {raLoading ? (
                <div className="ra-modal__loading">
                  <RefreshCw size={32} className="animate-spin" />
                  <p>{t("ra.searching")}</p>
                </div>
              ) : raGameInfo ? (
                <>
                  <div className="ra-modal__header">
                    {raGameInfo.image_icon && (
                      <img
                        src={`https://retroachievements.org${raGameInfo.image_icon}`}
                        alt={raGameInfo.title}
                        className="ra-modal__game-icon"
                      />
                    )}
                    <div className="ra-modal__game-info">
                      <h2 className="ra-modal__title">{raGameInfo.title}</h2>
                      <span className="ra-modal__console">{raGameInfo.console_name}</span>
                    </div>
                  </div>

                  <div className="ra-modal__progress">
                    <div className="ra-modal__progress-bar">
                      <div
                        className="ra-modal__progress-fill"
                        style={{ width: `${raGameInfo.num_achievements > 0 ? (raGameInfo.num_earned / raGameInfo.num_achievements) * 100 : 0}%` }}
                      />
                    </div>
                    <div className="ra-modal__progress-text">
                      <span>{raGameInfo.num_earned} / {raGameInfo.num_achievements} débloqués</span>
                      <span className="ra-modal__points">
                        {raGameInfo.achievements.filter(a => a.date_earned).reduce((s, a) => s + a.points, 0)} / {raGameInfo.achievements.reduce((s, a) => s + a.points, 0)} pts
                      </span>
                    </div>
                  </div>

                  <div className="ra-modal__achievements">
                    {raGameInfo.achievements.map(ach => (
                      <div key={ach.id} className={`ra-achievement ${ach.date_earned ? "ra-achievement--unlocked" : ""}`}>
                        <img
                          src={`https://retroachievements.org/Badge/${ach.badge_name}.png`}
                          alt={ach.title}
                          className={`ra-achievement__badge ${!ach.date_earned ? "ra-achievement__badge--locked" : ""}`}
                        />
                        <div className="ra-achievement__info">
                          <div className="ra-achievement__title">
                            {ach.title}
                            <span className="ra-achievement__points">{ach.points} pts</span>
                          </div>
                          <div className="ra-achievement__desc">{ach.description}</div>
                          {ach.date_earned && (
                            <div className="ra-achievement__date">
                              {ach.date_earned_hardcore ? "🏆" : "✓"} {ach.date_earned}
                            </div>
                          )}
                        </div>
                      </div>
                    ))}
                    {raGameInfo.achievements.length === 0 && (
                      <div className="ra-modal__empty">{t("raUi.none")}</div>
                    )}
                  </div>
                </>
              ) : (
                <div className="ra-modal__empty">
                  <p>{t("ra.notFound")}</p>
                  <p className="ra-modal__hint">{t("raUi.checkCredentials")}</p>
                </div>
              )}
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* ===== ONBOARDING WIZARD ===== */}
      {showOnboarding && (
        <div className="onboarding-overlay">
          <div className="onboarding-modal">
            <div className="onboarding-modal__progress">
              {[0, 1, 2, 3, 4].map(i => (
                <div key={i} className={`onboarding-modal__dot ${onboardingStep >= i ? "onboarding-modal__dot--active" : ""}`} />
              ))}
            </div>

            {onboardingStep === 0 && (
              <div className="onboarding-modal__step">
                <img src={appIcon} alt="" className="onboarding-modal__icon app-logo" />
                <h1 className="onboarding-modal__title">{t("onboarding.welcome")}</h1>
                <p className="onboarding-modal__desc">
                  {t("onboarding.welcomeDesc")}
                </p>
                <button className="btn btn--primary btn--lg" onClick={() => setOnboardingStep(1)}>
                  {t("onboarding.start")}
                </button>
              </div>
            )}

            {onboardingStep === 1 && (
              <div className="onboarding-modal__step">
                <div className="onboarding-modal__icon">📁</div>
                <h1 className="onboarding-modal__title">{t("onboarding.romsTitle")}</h1>
                <p className="onboarding-modal__desc">
                  {t("onboarding.romsDesc")}
                </p>
                {config.roms_directory && (
                  <div className="onboarding-modal__path">{config.roms_directory}</div>
                )}
                <button className="btn btn--primary" onClick={async () => {
                  const selected = await open({ directory: true, title: t("onboarding.romsDialog") });
                  if (selected) {
                    const newConfig = { ...config, roms_directory: selected as string };
                    setConfig(newConfig);
                    await invoke("save_config", { config: newConfig });
                  }
                }}>
                  <FolderOpen size={16} /> {t("onboarding.chooseFolder")}
                </button>
                <div className="onboarding-modal__nav">
                  <button className="btn btn--ghost" onClick={() => setOnboardingStep(0)}>{t("onboarding.back")}</button>
                  <button className="btn btn--primary" onClick={() => setOnboardingStep(2)} disabled={!config.roms_directory}>{t("onboarding.next")}</button>
                </div>
              </div>
            )}

            {onboardingStep === 2 && (
              <div className="onboarding-modal__step">
                <div className="onboarding-modal__icon">🕹️</div>
                <h1 className="onboarding-modal__title">{t("onboarding.emusTitle")}</h1>
                <p className="onboarding-modal__desc">
                  {t("onboarding.emusDesc")}
                </p>
                {config.emulators_directory && (
                  <div className="onboarding-modal__path">{config.emulators_directory}</div>
                )}
                <button className="btn btn--primary" onClick={async () => {
                  const selected = await open({ directory: true, title: t("onboarding.emusDialog") });
                  if (selected) {
                    const newConfig = { ...config, emulators_directory: selected as string };
                    setConfig(newConfig);
                    await invoke("save_config", { config: newConfig });
                  }
                }}>
                  <FolderOpen size={16} /> {t("onboarding.chooseFolder")}
                </button>
                <div className="onboarding-modal__nav">
                  <button className="btn btn--ghost" onClick={() => setOnboardingStep(1)}>{t("onboarding.back")}</button>
                  <button className="btn btn--primary" onClick={() => setOnboardingStep(3)} disabled={!config.emulators_directory}>{t("onboarding.next")}</button>
                </div>
              </div>
            )}

            {onboardingStep === 3 && (
              <div className="onboarding-modal__step onboarding-modal__step--covers">
                <div className="onboarding-modal__icon">🖼️</div>
                <h1 className="onboarding-modal__title">{t("onboarding.coversTitle")}</h1>
                <p className="onboarding-modal__desc">{t("onboarding.coversDesc")}</p>
                <div className="onboarding-modal__keys">
                  <IidbSettings t={t} />
                  <SgdbSettings t={t} />
                </div>
                <p className="onboarding-modal__tip"><ImagePlus size={14} /> {t("onboarding.coversTip")}</p>
                <div className="onboarding-modal__nav">
                  <button className="btn btn--ghost" onClick={() => setOnboardingStep(2)}>{t("onboarding.back")}</button>
                  <button className="btn btn--primary" onClick={() => setOnboardingStep(4)}>{t("onboarding.coversNext")}</button>
                </div>
              </div>
            )}

            {onboardingStep === 4 && (
              <div className="onboarding-modal__step">
                <div className="onboarding-modal__icon">✨</div>
                <h1 className="onboarding-modal__title">{t("onboarding.readyTitle")}</h1>
                <p className="onboarding-modal__desc">
                  {t("onboarding.readyDesc")}
                </p>
                <button className="btn btn--primary btn--lg" onClick={() => {
                  localStorage.setItem("emuworld_onboarding_done", "1");
                  setShowOnboarding(false);
                  loadData();
                  setTourStep(0);
                }}>
                  {t("onboarding.launch")}
                </button>
                <button className="btn btn--ghost" onClick={() => {
                  localStorage.setItem("emuworld_onboarding_done", "1");
                  setShowOnboarding(false);
                  loadData();
                }}>
                  {t("onboarding.skipTour")}
                </button>
              </div>
            )}
          </div>
        </div>
      )}

      {/* ===== GUIDED TOUR ===== */}
      {tourStep !== null && (() => {
        const steps = [
          { selector: "[data-tour='store']", title: t("tour.storeTitle"), desc: t("tour.storeDesc"), position: "right" as const, page: "store" as Page },
          { selector: "[data-tour='emulators']", title: t("tour.emulatorsTitle"), desc: t("tour.emulatorsDesc"), position: "right" as const, page: "catalog" as Page },
          { selector: "[data-tour='library']", title: t("tour.libraryTitle"), desc: t("tour.libraryDesc"), position: "right" as const, page: "library" as Page },
          { selector: "[data-tour='cover']", title: t("tour.coverTitle"), desc: t("tour.coverDesc"), position: "right" as const, page: "library" as Page },
          { selector: "[data-tour='play']", title: t("tour.playTitle"), desc: t("tour.playDesc"), position: "top" as const, page: "library" as Page },
          { selector: "[data-tour='friends']", title: t("tour.friendsTitle"), desc: t("tour.friendsDesc"), position: "right" as const, page: "friends" as Page },
        ];
        const step = steps[tourStep];
        if (step.page && page !== step.page) setPage(step.page);
        const el = document.querySelector<HTMLElement>(step.selector);
        const rect = el?.getBoundingClientRect();
        return (
          <div className="tour-overlay" onClick={() => setTourStep(null)}>
            {rect && <div className="tour-highlight" style={{ top: rect.top - 4, left: rect.left - 4, width: rect.width + 8, height: rect.height + 8 }} />}
            <div
              className={`tour-tooltip tour-tooltip--${step.position}`}
              style={rect ? {
                top: step.position === "top" ? rect.top - 120 : rect.top + rect.height / 2 - 40,
                left: step.position === "right" ? rect.right + 16 : rect.left + rect.width / 2 - 140,
              } : { top: "50%", left: "50%", transform: "translate(-50%, -50%)" }}
              onClick={(e) => e.stopPropagation()}
            >
              <h3 className="tour-tooltip__title">{step.title}</h3>
              <p className="tour-tooltip__desc">{step.desc}</p>
              <div className="tour-tooltip__nav">
                {tourStep > 0 && <button className="btn btn--ghost btn--sm" onClick={() => setTourStep(tourStep - 1)}>{t("tour.prev")}</button>}
                {tourStep < steps.length - 1 ? (
                      <button className="btn btn--primary btn--sm" onClick={() => setTourStep(tourStep + 1)}>{t("tour.next")}</button>
                    ) : (
                      <button className="btn btn--primary btn--sm" onClick={() => setTourStep(null)}>{t("tour.finish")}</button>
                    )}
                  </div>
                  <span className="tour-tooltip__count">{tourStep + 1}/{steps.length}</span>
                </div>
          </div>
        );
      })()}

      {/* ===== LOGIN MODAL ===== */}
      <AnimatePresence>
        {installChoiceModal && (
          <div className="modal-backdrop" onClick={() => setInstallChoiceModal(null)}>
            <motion.div className="install-choice-modal" onClick={e => e.stopPropagation()} initial={{ opacity: 0, scale: 0.9 }} animate={{ opacity: 1, scale: 1 }}>
              <h3>{t("emulators.installChoice")}</h3>
              <p className="install-choice-modal__desc">{t("emulators.installChoiceDesc")}</p>
              <div className="install-choice-modal__options">
                <button className="btn btn--primary gamepad-nav-item" onClick={() => doInstall(installChoiceModal.standalone)}>
                  <span className="install-choice-modal__label">{catalog.find((e: any) => e.id === installChoiceModal.standalone)?.name || installChoiceModal.standalone}</span>
                  <span className="install-choice-modal__tag">{t("emulators.standalone")}</span>
                </button>
                <button className="btn btn--success gamepad-nav-item" onClick={() => doInstall(installChoiceModal.retroarch)}>
                  <span className="install-choice-modal__label">RetroArch</span>
                  <span className="install-choice-modal__tag">{t("emulators.multiSupported")}</span>
                </button>
              </div>
              <button className="btn btn--ghost btn--sm" onClick={() => setInstallChoiceModal(null)}>{t("common.cancel")}</button>
            </motion.div>
          </div>
        )}

        {/* Batch Download Modal */}
        {showBatchModal && (
          <div className="modal-backdrop" onClick={() => setShowBatchModal(false)}>
            <motion.div className="install-choice-modal" initial={{ opacity: 0, scale: 0.9 }} animate={{ opacity: 1, scale: 1 }} onClick={(e) => e.stopPropagation()} style={{ maxWidth: 560, width: "90%" }}>
              <h3 style={{ marginBottom: 12 }}><Download size={18} /> {t("store.batchDownload")}</h3>
              <p style={{ color: "var(--text-secondary)", marginBottom: 12, fontSize: 13 }}>
                {t("store.batchDesc")}
              </p>
              <textarea
                className="batch-urls-input gamepad-nav-item"
                rows={8}
                placeholder={t("store.batchPlaceholder")}
                value={batchUrls}
                onChange={(e) => setBatchUrls(e.target.value)}
                style={{ width: "100%", marginBottom: 12, background: "var(--bg-tertiary)", border: "1px solid var(--border)", borderRadius: 8, padding: 10, color: "var(--text-primary)", resize: "vertical", fontFamily: "monospace", fontSize: 12 }}
              />
              <div style={{ display: "flex", gap: 8, marginBottom: 12 }}>
                <input
                  className="search-bar__input gamepad-nav-item"
                  placeholder={t("store.batchConsole")}
                  value={batchConsole}
                  onChange={(e) => setBatchConsole(e.target.value)}
                  style={{ flex: 1 }}
                />
                <input
                  className="search-bar__input gamepad-nav-item"
                  placeholder={t("store.batchPwd")}
                  value={batchPassword}
                  onChange={(e) => setBatchPassword(e.target.value)}
                  style={{ width: 140 }}
                />
              </div>
              <div style={{ display: "flex", gap: 8, justifyContent: "flex-end" }}>
                <button className="btn btn--ghost gamepad-nav-item" onClick={() => setShowBatchModal(false)}>
                  {t("common.cancel")}
                </button>
                <button
                  className="btn btn--ghost gamepad-nav-item"
                  disabled={!batchUrls.trim() || !batchConsole.trim()}
                  onClick={() => {
                    saveCollection(batchConsole.trim(), batchConsole.trim(), batchUrls, batchPassword || undefined);
                    setShowBatchModal(false);
                    setBatchUrls("");
                  }}
                >
                  {t("store.saveAsCollection")}
                </button>
                <button
                  className="btn btn--primary gamepad-nav-item"
                  disabled={!batchUrls.trim() || !batchConsole.trim()}
                  onClick={() => {
                    const urls = batchUrls.split('\n').map(u => u.trim()).filter(u => u.startsWith('http'));
                    if (urls.length === 0) return;
                    handleBatchDownload(urls, batchConsole.trim(), batchPassword || undefined);
                    setShowBatchModal(false);
                    setBatchUrls("");
                  }}
                >
                  <Download size={14} /> {t("store.batchStart")} ({batchUrls.split('\n').filter(u => u.trim().startsWith('http')).length})
                </button>
              </div>
            </motion.div>
          </div>
        )}

        {/* Link Collection Modal */}
        {showLinkCollectionModal && (
          <div className="modal-backdrop" onClick={() => setShowLinkCollectionModal(false)}>
            <motion.div className="install-choice-modal" initial={{ opacity: 0, scale: 0.9 }} animate={{ opacity: 1, scale: 1 }} onClick={(e) => e.stopPropagation()} style={{ maxWidth: 600, width: "90%", maxHeight: "80vh", display: "flex", flexDirection: "column" }}>
              <h3 style={{ marginBottom: 12 }}>{t("store.createCollection")}</h3>
              <p style={{ color: "var(--text-secondary)", marginBottom: 12, fontSize: 13 }}>
                {t("store.collectionDesc")}
              </p>
              <div style={{ display: "flex", gap: 8, marginBottom: 12 }}>
                <input
                  className="search-bar__input gamepad-nav-item"
                  placeholder={t("store.collectionName")}
                  value={linkColName}
                  onChange={(e) => setLinkColName(e.target.value)}
                  style={{ flex: 1 }}
                />
                <input
                  className="search-bar__input gamepad-nav-item"
                  placeholder={t("store.batchConsole")}
                  value={linkColConsole}
                  onChange={(e) => setLinkColConsole(e.target.value)}
                  style={{ width: 120 }}
                />
                <input
                  className="search-bar__input gamepad-nav-item"
                  placeholder={t("store.batchPwd")}
                  value={linkColPwd}
                  onChange={(e) => setLinkColPwd(e.target.value)}
                  style={{ width: 120 }}
                />
              </div>
              <textarea
                className="gamepad-nav-item"
                rows={6}
                placeholder={t("store.collectionLinksPlaceholder")}
                value={linkColLinks}
                onChange={(e) => setLinkColLinks(e.target.value)}
                style={{ width: "100%", marginBottom: 12, background: "var(--bg-tertiary)", border: "1px solid var(--border)", borderRadius: 8, padding: 10, color: "var(--text-primary)", resize: "vertical", fontFamily: "monospace", fontSize: 12 }}
              />
              <div style={{ display: "flex", gap: 8, justifyContent: "flex-end" }}>
                <button className="btn btn--ghost gamepad-nav-item" onClick={() => setShowLinkCollectionModal(false)}>
                  {t("common.cancel")}
                </button>
                <button
                  className="btn btn--primary gamepad-nav-item"
                  disabled={!linkColName.trim() || !linkColConsole.trim() || !linkColLinks.trim()}
                  onClick={() => {
                    saveCollection(linkColName.trim(), linkColConsole.trim(), linkColLinks, linkColPwd || undefined);
                    setShowLinkCollectionModal(false);
                    setLinkColName("");
                    setLinkColConsole("");
                    setLinkColLinks("");
                    setLinkColPwd("");
                  }}
                >
                  {t("common.save")}
                </button>
              </div>
            </motion.div>
          </div>
        )}

        {/* Download Queue Panel */}
        {showDownloadPanel && downloadQueue.length > 0 && (
          <motion.div
            className="download-panel"
            initial={{ y: 100, opacity: 0 }}
            animate={{ y: 0, opacity: 1 }}
            style={{ position: "fixed", bottom: 16, right: 16, width: 380, maxHeight: 400, background: "var(--bg-secondary)", border: "1px solid var(--border)", borderRadius: 12, overflow: "hidden", zIndex: 9999, boxShadow: "0 8px 32px rgba(0,0,0,0.4)" }}
          >
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", padding: "12px 16px", borderBottom: "1px solid var(--border)" }}>
              <span style={{ fontWeight: 600, fontSize: 14 }}>
                <Download size={14} /> {t("store.downloadQueue")} ({downloadQueue.filter(d => d.status === 'complete').length}/{downloadQueue.length})
              </span>
              <div style={{ display: "flex", gap: 4 }}>
                {downloadQueue.every(d => d.status === 'complete' || d.status === 'error') && (
                  <button className="btn btn--ghost btn--sm" onClick={() => { setDownloadQueue([]); setShowDownloadPanel(false); }}>
                    {t("common.close")}
                  </button>
                )}
                <button className="btn btn--ghost btn--sm" onClick={() => setShowDownloadPanel(false)}>—</button>
              </div>
            </div>
            <div style={{ overflowY: "auto", maxHeight: 340, padding: 8 }}>
              {downloadQueue.map((item) => (
                <div key={item.id} style={{ padding: "8px 12px", borderRadius: 8, marginBottom: 4, background: "var(--bg-tertiary)", fontSize: 12 }}>
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 4 }}>
                    <span style={{ color: "var(--text-primary)", fontWeight: 500, maxWidth: 200, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                      {item.fileName || item.url.split('?')[0].split('/').pop() || 'File'}
                    </span>
                    <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                      {(item.status === 'downloading' || item.status === 'pending' || item.status === 'resolving') && (
                        <button
                          className="btn btn--ghost btn--sm gamepad-nav-item"
                          style={{ padding: "2px 6px", fontSize: 10, color: "var(--danger)" }}
                          onClick={() => invoke("cancel_download", { downloadId: item.id })}
                          title={t("common.cancel")}
                        >
                          ✗
                        </button>
                      )}
                      <span style={{ color: item.status === 'complete' ? 'var(--accent)' : item.status === 'error' ? '#ef4444' : item.status === 'waiting' || item.status === 'resolving' ? '#f59e0b' : 'var(--text-secondary)' }}>
                        {item.status === 'complete' ? '✓' : item.status === 'error' ? '✗' : item.status === 'waiting' ? '⏳' : item.status === 'resolving' ? '⏳' : item.status === 'downloading' ? `${item.progress}%` : '...'}
                      </span>
                    </div>
                  </div>
                  {(item.status === 'downloading' || item.status === 'resolving') && (
                    <div style={{ height: 3, background: "var(--bg-primary)", borderRadius: 2, overflow: "hidden" }}>
                      <div style={{ height: "100%", width: `${item.progress}%`, background: item.status === 'resolving' ? '#f59e0b' : "var(--accent)", transition: "width 0.3s" }} />
                    </div>
                  )}
                  {item.message && (item.status === 'error' || item.status === 'resolving') && (
                    <div style={{ color: item.status === 'error' ? "#ef4444" : "#f59e0b", fontSize: 11, marginTop: 4 }}>{item.message}</div>
                  )}
                  {item.speed && item.status === 'downloading' && (
                    <div style={{ color: "var(--text-secondary)", fontSize: 11, marginTop: 2 }}>
                      {(item.speed / 1024 / 1024).toFixed(1)} MB/s {item.eta ? `• ${Math.ceil(item.eta / 60)}min` : ''}
                    </div>
                  )}
                </div>
              ))}
            </div>
          </motion.div>
        )}

        {/* Mini badge when panel is hidden */}
        {!showDownloadPanel && downloadQueue.some(d => d.status === 'downloading' || d.status === 'pending' || d.status === 'resolving') && (
          <button
            className="download-badge"
            onClick={() => setShowDownloadPanel(true)}
            style={{ position: "fixed", bottom: 16, right: 16, background: "var(--accent)", color: "var(--on-solid)", border: "none", borderRadius: 50, width: 48, height: 48, display: "flex", alignItems: "center", justifyContent: "center", cursor: "pointer", zIndex: 9999, boxShadow: "0 4px 16px rgba(0,0,0,0.3)" }}
          >
            <Download size={20} />
          </button>
        )}

        {announcement && (
          <div className="modal-backdrop" onClick={() => {
            localStorage.setItem("emuworld_dismissed_announcements", (localStorage.getItem("emuworld_dismissed_announcements") || "") + announcement.id + ",");
            setAnnouncement(null);
          }}>
            <motion.div className="install-choice-modal" initial={{ opacity: 0, scale: 0.9 }} animate={{ opacity: 1, scale: 1 }} onClick={(e) => e.stopPropagation()} style={{ borderLeft: `4px solid ${announcement.type === "critical" ? "#ef4444" : announcement.type === "warning" ? "#f59e0b" : "var(--accent)"}` }}>
              <h3 style={{ marginBottom: 12 }}>{announcement.type === "critical" ? "⚠️" : announcement.type === "warning" ? "⚠️" : "ℹ️"} {announcement.title}</h3>
              <p style={{ color: "var(--text-secondary)", marginBottom: 16, lineHeight: 1.6, whiteSpace: "pre-wrap" }}>
                {announcement.message}
              </p>
              {announcement.link_url && (
                <a href={announcement.link_url} target="_blank" rel="noopener noreferrer" className="btn btn--primary gamepad-nav-item" style={{ marginBottom: 8, display: "inline-flex" }}>
                  {announcement.link_label || announcement.link_url}
                </a>
              )}
              <button className="btn gamepad-nav-item" onClick={() => {
                localStorage.setItem("emuworld_dismissed_announcements", (localStorage.getItem("emuworld_dismissed_announcements") || "") + announcement.id + ",");
                setAnnouncement(null);
              }} style={{ marginTop: 8 }}>
                {t("common.close")}
              </button>
            </motion.div>
          </div>
        )}

        {showEmailConfirmModal && (
          <div className="modal-backdrop" onClick={() => setShowEmailConfirmModal(false)}>
            <motion.div className="install-choice-modal" initial={{ opacity: 0, scale: 0.9 }} animate={{ opacity: 1, scale: 1 }} onClick={(e) => e.stopPropagation()}>
              <h3 style={{ marginBottom: 12 }}>📧 {t("auth.checkEmailTitle")}</h3>
              <p style={{ color: "var(--text-secondary)", marginBottom: 8, lineHeight: 1.5 }}>
                {t("auth.checkEmailDesc")}
              </p>
              <p style={{ color: "var(--text-secondary)", fontSize: 13, marginBottom: 16 }}>
                <strong>{loginEmail}</strong>
              </p>
              <button className="btn btn--primary gamepad-nav-item" onClick={() => setShowEmailConfirmModal(false)}>
                {t("common.close")}
              </button>
            </motion.div>
          </div>
        )}

        {showLoginModal && (
          <motion.div
            className="login-overlay"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            onClick={() => setShowLoginModal(false)}
          >
            <motion.div
              className="login-modal"
              initial={{ opacity: 0, scale: 0.9, y: 20 }}
              animate={{ opacity: 1, scale: 1, y: 0 }}
              exit={{ opacity: 0, scale: 0.9, y: 20 }}
              onClick={(e) => e.stopPropagation()}
            >
              {loginView === "forgot" ? (
                <ForgotPasswordForm
                  initialEmail={loginEmail}
                  onSend={sendPasswordReset}
                  onBack={() => setLoginView("auth")}
                />
              ) : (<>
              <div className="login-modal__header">
                <img src={appIcon} alt="" className="login-modal__logo app-logo" />
                <h2 className="login-modal__title">{isSignUp ? t("login.createTitle") : t("login.welcomeBack")}</h2>
                <p className="login-modal__subtitle">{isSignUp ? t("login.createSubtitle") : t("login.signInSubtitle")}</p>
              </div>

              {authError && (
                <div className="login-modal__error">
                  <AlertCircle size={14} />
                  {authError}
                </div>
              )}

              <div className="login-modal__socials">
                <button className="login-modal__social-btn login-modal__social-btn--discord" onClick={() => handleSocialLogin('discord')} disabled={authLoading}>
                  <svg viewBox="0 0 24 24" width="18" height="18" fill="currentColor"><path d="M20.317 4.37a19.791 19.791 0 0 0-4.885-1.515.074.074 0 0 0-.079.037c-.21.375-.444.864-.608 1.25a18.27 18.27 0 0 0-5.487 0 12.64 12.64 0 0 0-.617-1.25.077.077 0 0 0-.079-.037A19.736 19.736 0 0 0 3.677 4.37a.07.07 0 0 0-.032.027C.533 9.046-.32 13.58.099 18.057a.082.082 0 0 0 .031.057 19.9 19.9 0 0 0 5.993 3.03.078.078 0 0 0 .084-.028c.462-.63.874-1.295 1.226-1.994a.076.076 0 0 0-.041-.106 13.107 13.107 0 0 1-1.872-.892.077.077 0 0 1-.008-.128 10.2 10.2 0 0 0 .372-.292.074.074 0 0 1 .077-.01c3.928 1.793 8.18 1.793 12.062 0a.074.074 0 0 1 .078.01c.12.098.246.198.373.292a.077.077 0 0 1-.006.127 12.299 12.299 0 0 1-1.873.892.077.077 0 0 0-.041.107c.36.698.772 1.362 1.225 1.993a.076.076 0 0 0 .084.028 19.839 19.839 0 0 0 6.002-3.03.077.077 0 0 0 .032-.054c.5-5.177-.838-9.674-3.549-13.66a.061.061 0 0 0-.031-.03z"/></svg>
                  Discord
                </button>
                <button className="login-modal__social-btn login-modal__social-btn--google" onClick={() => handleSocialLogin('google')} disabled={authLoading}>
                  <svg viewBox="0 0 24 24" width="18" height="18"><path d="M22.56 12.25c0-.78-.07-1.53-.2-2.25H12v4.26h5.92a5.06 5.06 0 0 1-2.2 3.32v2.77h3.57c2.08-1.92 3.27-4.74 3.27-8.1z" fill="#4285F4"/><path d="M12 23c2.97 0 5.46-.98 7.28-2.66l-3.57-2.77c-.98.66-2.23 1.06-3.71 1.06-2.86 0-5.29-1.93-6.16-4.53H2.18v2.84C3.99 20.53 7.7 23 12 23z" fill="#34A853"/><path d="M5.84 14.09c-.22-.66-.35-1.36-.35-2.09s.13-1.43.35-2.09V7.07H2.18C1.43 8.55 1 10.22 1 12s.43 3.45 1.18 4.93l2.85-2.22.81-.62z" fill="#FBBC05"/><path d="M12 5.38c1.62 0 3.06.56 4.21 1.64l3.15-3.15C17.45 2.09 14.97 1 12 1 7.7 1 3.99 3.47 2.18 7.07l3.66 2.84c.87-2.6 3.3-4.53 6.16-4.53z" fill="#EA4335"/></svg>
                  Google
                </button>
              </div>

              <div className="login-modal__divider">
                <span>{t("login.orEmail")}</span>
              </div>

              <div className="login-modal__form">
                {isSignUp && (
                  <div className="login-modal__field">
                    <UserIcon size={16} className="login-modal__field-icon" />
                    <input
                      type="text"
                      placeholder={t("login.usernamePlaceholder")}
                      value={loginPseudo}
                      onChange={(e) => setLoginPseudo(e.target.value)}
                      className="login-modal__input"
                    />
                  </div>
                )}
                <div className="login-modal__field">
                  <Mail size={16} className="login-modal__field-icon" />
                  <input
                    type="email"
                    placeholder={t("login.emailPlaceholder")}
                    value={loginEmail}
                    onChange={(e) => setLoginEmail(e.target.value)}
                    className="login-modal__input"
                  />
                </div>
                <div className="login-modal__field">
                  <button className="login-modal__eye" onClick={() => setShowPassword(!showPassword)} type="button">
                    {showPassword ? <EyeOff size={16} /> : <Eye size={16} />}
                  </button>
                  <input
                    type={showPassword ? "text" : "password"}
                    placeholder={t("login.passwordPlaceholder")}
                    value={loginPassword}
                    onChange={(e) => setLoginPassword(e.target.value)}
                    className="login-modal__input"
                    onKeyDown={(e) => e.key === 'Enter' && handleEmailAuth()}
                  />
                </div>
                {!isSignUp && (
                  <button
                    type="button"
                    className="login-modal__switch login-modal__forgot-link gamepad-nav-item"
                    onClick={() => { setLoginView("forgot"); setAuthError(null); }}
                  >
                    {t("auth.forgotPassword")}
                  </button>
                )}
                <button className="login-modal__submit" onClick={handleEmailAuth} disabled={authLoading}>
                  {authLoading ? t("login.loading") : isSignUp ? t("login.createButton") : t("login.signInButton")}
                </button>
              </div>

              <div className="login-modal__footer">
                <button className="login-modal__switch" onClick={() => { setIsSignUp(!isSignUp); setAuthError(null); }}>
                  {isSignUp ? t("login.haveAccount") : t("login.noAccount")}
                </button>
              </div>
              </>)}
            </motion.div>
          </motion.div>
        )}
        {showNewPassword && (
          <NewPasswordModal
            onSave={saveRecoveredPassword}
            onClose={() => setShowNewPassword(false)}
          />
        )}
      </AnimatePresence>

    </>
  );
}
