// Mod store for one Switch game (Ryubing): finds the game's Title ID, lists the
// Lichii catalog, installs / updates / removes mods, switches them and their
// cheats on and off. All network and disk work is in Rust (`mods_*` commands).
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Boxes, Download, ExternalLink, RefreshCw, Trash2, X } from "lucide-react";

type Notify = (message: string, type?: "success" | "error" | "info") => void;
type T = (key: string, params?: Record<string, string | number>) => string;

export interface ModSummary {
  id: string;
  title_ids: string[];
  name: string;
  summary: string | null;
  author: string | null;
  type: string;
  demo: boolean;
  source: string;
  source_url: string | null;
  preview_url: string | null;
  updated_at: string | null;
}
interface GbFile {
  id: number;
  name: string;
  size_bytes: number;
  uploaded_at: string | null;
}
interface ModDetail extends ModSummary {
  description: string;
  external: { credits: { name: string; role: string | null }[]; files: GbFile[] } | null;
}
interface Manifest {
  source: string;
  mod_id: string;
  version: string;
  author: string | null;
  source_url: string | null;
  file_id: number | null;
  file_uploaded_at: string | null;
}
interface InstalledMod {
  folder: string;
  name: string;
  manifest: Manifest | null;
  enabled: boolean;
  cheats: { name: string; enabled: boolean }[];
}
interface ModsList {
  catalog: ModSummary[];
  installed: InstalledMod[];
  updates: string[];
  catalog_error: string | null;
}
interface CatalogGame {
  title_id: string;
  name: string;
  mod_count: number;
}
type InstallStep =
  | { status: "installed"; installed: InstalledMod }
  | { status: "choose_variant"; staging_id: string; variants: string[]; preselected: string | null }
  | { status: "link_only"; reason: string; source_url: string | null };
interface Progress {
  mod_id: string;
  stage: "download" | "extract" | "install";
  done: number;
  total: number;
}

const CATALOG_URL = "https://lichii-mod-api.pages.dev/";

const isHttps = (url: string) => {
  try {
    return new URL(url).protocol === "https:";
  } catch {
    return false;
  }
};

/** Opens a catalog link; the browser fallback only ever takes https links. */
const openExternal = (url: string) => {
  openUrl(url).catch(() => {
    if (isHttps(url)) window.open(url, "_blank");
  });
};

/** Sources EmuWorld knows how to install; any other one only gets its link. */
const INSTALLABLE_SOURCES = ["github", "gamebanana"];

/** File to preselect: the newest, or the installed one when nothing newer exists. */
export function pickFile(files: GbFile[], installed?: Manifest | null): number | null {
  if (files.length === 0) return null;
  const newest = files.reduce((a, b) => ((b.uploaded_at ?? "") > (a.uploaded_at ?? "") ? b : a));
  if (!installed?.file_id) return newest.id;
  const current = files.find((f) => f.id === installed.file_id);
  if (!current) return newest.id;
  const since = current.uploaded_at ?? installed.file_uploaded_at ?? "";
  return newest.id !== current.id && (newest.uploaded_at ?? "") > since ? newest.id : current.id;
}

interface Props {
  rom: { name: string; path: string; console: string };
  t: T;
  onClose: () => void;
  onOpenEmulators: () => void;
  /** Must be stable (it is an effect dependency). */
  onNotify: Notify;
}

export function ModsModal({ rom, t, onClose, onOpenEmulators, onNotify }: Props) {
  const [overview, setOverview] = useState<{ title_id: string | null; ryubing_installed: boolean } | null>(null);
  const [titleId, setTitleId] = useState<string | null>(null);
  const [changing, setChanging] = useState(false);
  const [query, setQuery] = useState(rom.name);
  const [games, setGames] = useState<CatalogGame[] | null>(null);
  const [data, setData] = useState<ModsList | null>(null);
  const [filter, setFilter] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [details, setDetails] = useState<Record<string, ModDetail>>({});
  const [open, setOpen] = useState<string | null>(null);
  const [picking, setPicking] = useState<string | null>(null);
  const [fileChoice, setFileChoice] = useState<Record<string, number>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [linkOnly, setLinkOnly] = useState<Record<string, { reason: string; source_url: string | null }>>({});
  const [variant, setVariant] = useState<{ modId: string; name: string; stagingId: string; variants: string[]; choice: string } | null>(null);
  const [confirmRemove, setConfirmRemove] = useState<string | null>(null);
  const pendingStaging = useRef<string | null>(null);
  const searchSeq = useRef(0);
  const loadSeq = useRef(0);
  const mounted = useRef(true);

  const fail = useCallback((key: string, e: unknown) => onNotify(t(key, { error: String(e) }), "error"), [onNotify, t]);

  // A staged install is cleaned up when the window goes away.
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      loadSeq.current++;
    };
  }, []);
  useEffect(() => () => {
    const id = pendingStaging.current;
    if (id) {
      pendingStaging.current = null;
      invoke("mods_cancel_install", { stagingId: id }).catch(() => {});
    }
  }, []);

  useEffect(() => {
    let alive = true;
    invoke<{ title_id: string | null; ryubing_installed: boolean }>("mods_overview", { romPath: rom.path, romName: rom.name })
      .then((o) => {
        if (!alive) return;
        setOverview(o);
        setTitleId(o.title_id);
      })
      .catch((e) => {
        if (!alive) return;
        setOverview({ title_id: null, ryubing_installed: false });
        fail("mods.loadFailed", e);
      });
    return () => { alive = false; };
  }, [rom.path, rom.name, fail]);

  useEffect(() => {
    const un = listen<Progress>("mods-progress", (e) => setProgress(e.payload));
    return () => { un.then((f) => f()); };
  }, []);

  const load = useCallback(async (tid: string) => {
    const seq = ++loadSeq.current;
    try {
      const r = await invoke<ModsList>("mods_list", { titleId: tid });
      if (mounted.current && seq === loadSeq.current) setData(r);
    } catch (e) {
      if (!mounted.current || seq !== loadSeq.current) return;
      setData((d) => d ?? { catalog: [], installed: [], updates: [], catalog_error: null });
      fail("mods.loadFailed", e);
    }
  }, [fail]);

  useEffect(() => {
    if (titleId) load(titleId);
  }, [titleId, load]);

  // Game search (no Title ID yet, or "Change").
  const searching = !!overview?.ryubing_installed && (!titleId || changing);
  useEffect(() => {
    if (!searching || query.trim().length < 2) {
      setGames(null);
      return;
    }
    const seq = ++searchSeq.current;
    const timer = setTimeout(() => {
      invoke<CatalogGame[]>("mods_search_games", { query: query.trim() })
        .then((r) => { if (seq === searchSeq.current) setGames(r); })
        .catch((e) => { if (seq === searchSeq.current) { setGames([]); fail("mods.loadFailed", e); } });
    }, 250);
    return () => clearTimeout(timer);
  }, [searching, query, fail]);

  const link = async (g: CatalogGame) => {
    try {
      await invoke("mods_link_title", { romPath: rom.path, titleId: g.title_id });
      setChanging(false);
      setData(null);
      setDetails({});
      setLinkOnly({});
      setTitleId(g.title_id);
    } catch (e) {
      fail("mods.linkFailed", e);
    }
  };

  const catalogOf = (modId: string) => data?.catalog.find((m) => m.id === modId);

  const getDetail = async (modId: string): Promise<ModDetail | null> => {
    if (details[modId]) return details[modId];
    try {
      const d = await invoke<ModDetail>("mods_detail", { modId });
      setDetails((prev) => ({ ...prev, [modId]: d }));
      return d;
    } catch (e) {
      fail("mods.detailsFailed", e);
      return null;
    }
  };

  const toggleDetails = async (modId: string) => {
    if (open === modId) return setOpen(null);
    setOpen(modId);
    await getDetail(modId);
  };

  const handleStep = async (modId: string, name: string, step: InstallStep) => {
    if (step.status === "installed") {
      onNotify(t("mods.installOk", { name }), "success");
      setPicking(null);
      if (titleId) await load(titleId);
    } else if (step.status === "choose_variant") {
      if (!mounted.current) {
        // The window closed while the install was running: nobody can pick a variant.
        invoke("mods_cancel_install", { stagingId: step.staging_id }).catch(() => {});
        return;
      }
      pendingStaging.current = step.staging_id;
      setVariant({
        modId, name, stagingId: step.staging_id, variants: step.variants,
        choice: step.preselected && step.variants.includes(step.preselected) ? step.preselected : step.variants[0] ?? "",
      });
    } else {
      setLinkOnly((prev) => ({ ...prev, [modId]: { reason: step.reason, source_url: step.source_url } }));
      setPicking(null);
    }
  };

  const runInstall = async (mod: ModSummary, fileId: number | null) => {
    if (!titleId) return;
    setBusy(mod.id);
    setProgress(null);
    setLinkOnly(({ [mod.id]: _drop, ...rest }) => rest);
    try {
      const step = await invoke<InstallStep>("mods_install", { titleId, modId: mod.id, fileId });
      await handleStep(mod.id, mod.name, step);
    } catch (e) {
      fail("mods.installFailed", e);
    } finally {
      setBusy(null);
      setProgress(null);
    }
  };

  /** Install or update: a GameBanana page with several files asks which one first. */
  const startInstall = async (mod: ModSummary, installed?: Manifest | null) => {
    let fileId: number | null = null;
    if (mod.source === "gamebanana") {
      const d = await getDetail(mod.id);
      if (!d) return;
      const files = d.external?.files ?? [];
      if (files.length > 1) {
        if (picking !== mod.id) {
          setFileChoice((prev) => ({ ...prev, [mod.id]: pickFile(files, installed) ?? files[0].id }));
          setPicking(mod.id);
          setOpen(mod.id);
          return;
        }
        fileId = fileChoice[mod.id] ?? pickFile(files, installed);
      }
    }
    await runInstall(mod, fileId);
  };

  const confirmVariant = async () => {
    if (!variant) return;
    const v = variant;
    setBusy(v.modId);
    try {
      const step = await invoke<InstallStep>("mods_choose_variant", { stagingId: v.stagingId, variant: v.choice });
      pendingStaging.current = null;
      setVariant(null);
      await handleStep(v.modId, v.name, step);
    } catch (e) {
      pendingStaging.current = null;
      setVariant(null);
      fail("mods.installFailed", e);
    } finally {
      setBusy(null);
    }
  };

  const cancelVariant = async () => {
    const id = pendingStaging.current;
    pendingStaging.current = null;
    setVariant(null);
    if (id) await invoke("mods_cancel_install", { stagingId: id }).catch(() => {});
  };

  const close = () => {
    const id = pendingStaging.current;
    pendingStaging.current = null;
    if (id) invoke("mods_cancel_install", { stagingId: id }).catch(() => {});
    onClose();
  };

  const act = async (command: string, args: Record<string, unknown>, done?: string) => {
    if (!titleId) return;
    try {
      await invoke(command, { titleId, ...args });
      if (done) onNotify(done, "success");
    } catch (e) {
      fail("mods.actionFailed", e);
    }
    await load(titleId);
  };

  const types = useMemo(() => Array.from(new Set((data?.catalog ?? []).map((m) => m.type).filter(Boolean))), [data]);
  const typeLabel = (k: string) => {
    const key = `mods.type.${k}`;
    const v = t(key);
    return v === key ? t("mods.type.other") : v;
  };
  const reasonText = (code: string) => {
    const key = `mods.reason.${code}`;
    const v = t(key);
    return v === key ? t("mods.reason.unknown") : v;
  };
  const catalogErrorText = (code: string) => {
    if (code === "network" || code === "unavailable") return t(`mods.catalogError.${code}`);
    const m = /^http_(\d+)$/.exec(code);
    return m ? t("mods.catalogError.http", { status: m[1] }) : t("mods.catalogError.unknown");
  };
  const sourceName = (s: string) => (s === "github" ? t("mods.sourceGithub") : s === "gamebanana" ? t("mods.sourceGamebanana") : s);

  const installedIds = new Set((data?.installed ?? []).map((m) => m.manifest?.mod_id).filter(Boolean));
  const needle = search.trim().toLowerCase();
  const shown = (data?.catalog ?? []).filter((m) =>
    (!filter || m.type === filter) &&
    (!needle || [m.name, m.summary, m.author].some((s) => s?.toLowerCase().includes(needle))));
  const managed = (data?.installed ?? []).filter((m) => m.manifest);
  const byHand = (data?.installed ?? []).filter((m) => !m.manifest);

  const progressBar = (modId: string) => {
    if (busy !== modId) return null;
    const p = progress && progress.mod_id === modId ? progress : null;
    const known = !!p && p.stage === "download" && p.total > 0;
    const pct = known ? Math.min(100, Math.round((p.done / p.total) * 100)) : undefined;
    return (
      <div className="mods__progress">
        <div
          className={`progress-bar mods__bar${known ? "" : " mods__bar--indeterminate"}`}
          role="progressbar"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={pct}
        >
          <div className="progress-bar__fill" style={known ? { width: `${pct}%` } : undefined} />
        </div>
        <span className="save-states__meta">{t(`mods.stage.${p?.stage ?? "download"}`)}</span>
      </div>
    );
  };

  const filePicker = (mod: ModSummary, installed?: Manifest | null) => {
    const files = details[mod.id]?.external?.files ?? [];
    if (files.length < 2) return null;
    return (
      <select
        className="library-sort-select gamepad-nav-item"
        aria-label={t("mods.file")}
        value={fileChoice[mod.id] ?? pickFile(files, installed) ?? ""}
        onChange={(e) => setFileChoice((prev) => ({ ...prev, [mod.id]: Number(e.target.value) }))}
      >
        {files.map((f) => <option key={f.id} value={f.id}>{f.name}</option>)}
      </select>
    );
  };

  const sourceLink = (url: string | null) =>
    url ? (
      <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={() => openExternal(url)}>
        <ExternalLink size={12} /> {t("mods.viewSource")}
      </button>
    ) : null;

  const detailsBlock = (mod: ModSummary) => {
    const d = details[mod.id];
    if (open !== mod.id) return null;
    if (!d) return <p className="save-states__meta">{t("mods.loading")}</p>;
    const credits = d.external?.credits ?? [];
    return (
      <div className="mods__details">
        <p className="mods__description">{d.description || t("mods.noDescription")}</p>
        {credits.length > 0 && (
          <p className="save-states__meta">{t("mods.credits", { names: credits.map((c) => (c.role ? `${c.name} (${c.role})` : c.name)).join(", ") })}</p>
        )}
      </div>
    );
  };

  const body = () => {
    if (!overview) return <p className="settings__field-desc save-states__empty">{t("mods.loading")}</p>;
    if (!overview.ryubing_installed) {
      return (
        <div className="save-states__empty">
          <p className="settings__field-desc">{t("mods.ryubingMissing")}</p>
          <button className="btn btn--primary gamepad-nav-item" onClick={onOpenEmulators}>
            <Download size={14} /> {t("mods.installRyubing")}
          </button>
        </div>
      );
    }
    if (searching) {
      return (
        <div className="mods__search">
          <h4 className="save-states__section">{t("mods.findGame")}</h4>
          <p className="settings__field-desc">{t("mods.findGameHint")}</p>
          <input
            className="settings__field-input gamepad-nav-item"
            aria-label={t("mods.gameName")}
            placeholder={t("mods.gameName")}
            value={query}
            maxLength={80}
            onChange={(e) => setQuery(e.target.value)}
          />
          {games === null ? (
            query.trim().length >= 2 && <p className="save-states__meta">{t("mods.searching")}</p>
          ) : games.length === 0 ? (
            <p className="save-states__meta">{t("mods.noGameFound")}</p>
          ) : (
            <div className="mods__results">
              {games.map((g) => (
                <button key={g.title_id} className="btn btn--ghost gamepad-nav-item" onClick={() => link(g)}>
                  {t("mods.gameResult", { name: g.name, count: g.mod_count })}
                </button>
              ))}
            </div>
          )}
          {changing && titleId && (
            <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={() => setChanging(false)}>{t("mods.cancel")}</button>
          )}
        </div>
      );
    }
    if (variant) {
      return (
        <div className="mods__variant">
          <h4 className="save-states__section">{t("mods.variantTitle", { name: variant.name })}</h4>
          <p className="settings__field-desc">{t("mods.variantHint")}</p>
          {variant.variants.map((v) => (
            <label key={v} className="mods__check">
              <input
                type="radio"
                name="mods-variant"
                className="gamepad-nav-item"
                checked={variant.choice === v}
                onChange={() => setVariant({ ...variant, choice: v })}
              />
              {v}
            </label>
          ))}
          <div className="save-states__actions">
            <button className="btn btn--primary btn--sm gamepad-nav-item" disabled={busy === variant.modId || !variant.choice} onClick={confirmVariant}>
              {t("mods.install")}
            </button>
            <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={cancelVariant}>{t("mods.cancel")}</button>
          </div>
          {progressBar(variant.modId)}
        </div>
      );
    }
    if (!data) return <p className="settings__field-desc save-states__empty">{t("mods.loading")}</p>;

    return (
      <>
        {data.catalog_error && <p className="mods__banner">{catalogErrorText(data.catalog_error)}</p>}

        {managed.length > 0 && (
          <section className="mods__section">
            <h4 className="save-states__section">{t("mods.installedTitle")}</h4>
            {managed.map((m) => {
              const entry = catalogOf(m.manifest!.mod_id);
              const hasUpdate = data.updates.includes(m.folder);
              return (
                <div key={m.folder} className="save-states__item mods__item">
                  <div className="save-states__info">
                    <div className="save-states__name">
                      {m.name}
                      {hasUpdate && <span className="mods__badge mods__badge--update">{t("mods.updateBadge")}</span>}
                    </div>
                    <div className="save-states__meta">
                      {t("mods.by", { author: m.manifest!.author || t("mods.unknownAuthor") })} · {sourceName(m.manifest!.source)}
                    </div>
                    {m.cheats.length > 0 && (
                      <div className="mods__cheats">
                        <span className="save-states__meta">{t("mods.cheats")}</span>
                        {m.cheats.map((c) => (
                          <label key={c.name} className="mods__check">
                            <input
                              type="checkbox"
                              className="gamepad-nav-item"
                              checked={c.enabled}
                              onChange={(e) => act("mods_set_cheat", { folder: m.folder, cheat: c.name, enabled: e.target.checked })}
                            />
                            {c.name}
                          </label>
                        ))}
                      </div>
                    )}
                    {entry && picking === entry.id && filePicker(entry, m.manifest)}
                    {progressBar(m.manifest!.mod_id)}
                  </div>
                  <div className="save-states__actions">
                    <input
                      type="checkbox"
                      role="switch"
                      className="gamepad-nav-item"
                      aria-label={t("mods.enable", { name: m.name })}
                      checked={m.enabled}
                      onChange={(e) => act("mods_set_enabled", { folder: m.folder, enabled: e.target.checked })}
                    />
                    {sourceLink(m.manifest!.source_url)}
                    {hasUpdate && entry && (
                      <button className="btn btn--primary btn--sm gamepad-nav-item" disabled={busy !== null} onClick={() => startInstall(entry, m.manifest)}>
                        <RefreshCw size={12} /> {t(picking === entry.id ? "mods.installFile" : "mods.updateAction")}
                      </button>
                    )}
                    {confirmRemove === m.folder ? (
                      <>
                        <span className="save-states__meta">{t("mods.confirmUninstall", { name: m.name })}</span>
                        <button
                          className="btn btn--danger btn--sm gamepad-nav-item"
                          onClick={() => { setConfirmRemove(null); act("mods_uninstall", { folder: m.folder }, t("mods.uninstalled", { name: m.name })); }}
                        >
                          {t("mods.confirmUninstallYes")}
                        </button>
                        <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={() => setConfirmRemove(null)}>{t("mods.cancel")}</button>
                      </>
                    ) : (
                      <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={() => setConfirmRemove(m.folder)}>
                        <Trash2 size={12} /> {t("mods.uninstall")}
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </section>
        )}

        {byHand.length > 0 && (
          <section className="mods__section">
            <h4 className="save-states__section">{t("mods.handAdded")}</h4>
            <p className="save-states__meta">{t("mods.handAddedHint")}</p>
            {byHand.map((m) => (
              <div key={m.folder} className="save-states__item mods__item">
                <div className="save-states__name">{m.name}</div>
              </div>
            ))}
          </section>
        )}

        <section className="mods__section">
          {data.catalog.length > 0 && (
            <div className="mods__filters">
              <input
                className="settings__field-input gamepad-nav-item"
                aria-label={t("mods.searchMods")}
                placeholder={t("mods.searchMods")}
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
              <button className={`btn btn--sm gamepad-nav-item ${filter === null ? "btn--active" : "btn--ghost"}`} aria-pressed={filter === null} onClick={() => setFilter(null)}>
                {t("mods.filterAll")}
              </button>
              {types.map((k) => (
                <button key={k} className={`btn btn--sm gamepad-nav-item ${filter === k ? "btn--active" : "btn--ghost"}`} aria-pressed={filter === k} onClick={() => setFilter(k)}>
                  {typeLabel(k)}
                </button>
              ))}
            </div>
          )}
          {data.catalog.length === 0 ? (
            !data.catalog_error && <p className="settings__field-desc save-states__empty">{t("mods.empty")}</p>
          ) : shown.length === 0 ? (
            <p className="settings__field-desc save-states__empty">{t("mods.noResult")}</p>
          ) : (
            shown.map((m) => {
              const isInstalled = installedIds.has(m.id);
              const installable = INSTALLABLE_SOURCES.includes(m.source);
              const lo = linkOnly[m.id];
              const src = lo?.source_url ?? m.source_url;
              const linkIsMain = !!src && (!!lo || !installable);
              return (
                <div key={m.id} className="save-states__item mods__item mods__card">
                  <div className="save-states__thumb mods__thumb">
                    {m.preview_url ? <img src={m.preview_url} alt={m.name} loading="lazy" /> : <Boxes size={22} />}
                  </div>
                  <div className="save-states__info">
                    <div className="save-states__name">{m.name}</div>
                    <div className="save-states__meta">
                      {t("mods.by", { author: m.author || t("mods.unknownAuthor") })} · {sourceName(m.source)}
                    </div>
                    <div className="mods__badges">
                      <span className="mods__badge">{t("mods.unverified")}</span>
                      {isInstalled && <span className="mods__badge mods__badge--ok">{t("mods.installed")}</span>}
                    </div>
                    {m.summary && <div className="save-states__meta">{m.summary}</div>}
                    {lo && <div className="save-states__warning">{reasonText(lo.reason)}</div>}
                    {detailsBlock(m)}
                    {picking === m.id && !isInstalled && filePicker(m)}
                    {progressBar(m.id)}
                  </div>
                  <div className="save-states__actions">
                    {linkIsMain && src ? (
                      <button className="btn btn--primary btn--sm gamepad-nav-item" onClick={() => openExternal(src)}>
                        <ExternalLink size={12} /> {t("mods.openSource")}
                      </button>
                    ) : (
                      installable && !isInstalled && busy !== m.id && (
                        <button className="btn btn--primary btn--sm gamepad-nav-item" disabled={busy !== null} onClick={() => startInstall(m)}>
                          <Download size={12} /> {t(picking === m.id ? "mods.installFile" : "mods.install")}
                        </button>
                      )
                    )}
                    <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={() => toggleDetails(m.id)}>
                      {open === m.id ? t("mods.hideDetails") : t("mods.details")}
                    </button>
                    {!linkIsMain && sourceLink(m.source_url)}
                  </div>
                </div>
              );
            })
          )}
        </section>
      </>
    );
  };

  return (
    <div className="rom-context-overlay" onClick={close}>
      <div className="screenshot-gallery save-states mods" role="dialog" aria-label={t("mods.title")} onClick={(e) => e.stopPropagation()}>
        <div className="screenshot-gallery__header">
          <h3><Boxes size={16} /> {t("mods.title")} · {rom.name}</h3>
          <div className="save-states__actions">
            {titleId && !changing && overview?.ryubing_installed && (
              <>
                <span className="save-states__meta">{t("mods.titleId", { id: titleId })}</span>
                <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={() => setChanging(true)}>{t("mods.change")}</button>
              </>
            )}
            <button className="btn btn--ghost btn--sm gamepad-nav-item" onClick={close} aria-label={t("mods.close")}><X size={14} /></button>
          </div>
        </div>
        {body()}
        <p className="settings__field-desc save-states__hint">
          <button className="mods__footer-link gamepad-nav-item" onClick={() => openExternal(CATALOG_URL)}>{t("mods.catalog")}</button>
        </p>
      </div>
    </div>
  );
}
