import { describe, expect, it, vi, beforeEach } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { emit } from "@tauri-apps/api/event";
import { mockBackend, type Handler } from "./test/tauriMock";
import { ModsModal } from "./ModsModal";
import fr from "./i18n/fr";

/** The real French strings, so the test reads like the UI. */
const t = (key: string, params: Record<string, string | number> = {}) => {
  let v = key.split(".").reduce<unknown>((o, k) => (o as Record<string, unknown>)?.[k], fr);
  if (typeof v !== "string") return key;
  for (const [k, val] of Object.entries(params)) v = (v as string).replace(`{${k}}`, String(val));
  return v as string;
};

const rom = { name: "Zelda TOTK", path: "D:\\Roms\\Switch\\Zelda TOTK.xci", console: "Nintendo Switch" };
const TID = "0100F2C0115B6000";

const summary = (over: Record<string, unknown> = {}) => ({
  id: "m1", title_ids: [TID], name: "60 FPS", summary: "Passe le jeu à 60 images/s", author: "Léo", type: "fps",
  demo: false, source: "github", source_url: "https://github.com/leo/fps", preview_url: null, updated_at: null, ...over,
});
const detail = (over: Record<string, unknown> = {}) => ({
  ...summary(), description: "Une longue description", external: null, github: null, ...over,
});
const manifest = (over: Record<string, unknown> = {}) => ({
  source: "github", mod_id: "m1", title_id: TID, name: "60 FPS", author: "Léo", source_url: "https://github.com/leo/fps",
  version: "abc", file_id: null, file_name: null, file_uploaded_at: null, page_newest_uploaded_at: null, variant: null, cheats: [],
  installed_at: "2026-12-01T10:00:00Z", files: [], ...over,
});
const installedMod = (over: Record<string, unknown> = {}) => ({
  folder: "60 FPS", name: "60 FPS", manifest: manifest(), enabled: true, cheats: [], ...over,
});
const list = (over: Record<string, unknown> = {}) => ({ catalog: [], installed: [], updates: [], catalog_error: null, ...over });
const overview = (over: Record<string, unknown> = {}) => ({ title_id: TID, ryubing_installed: true, ...over });

function renderModal(handlers: Record<string, Handler> = {}) {
  const onNotify = vi.fn();
  const onClose = vi.fn();
  const onOpenEmulators = vi.fn();
  const backend = mockBackend({ mods_overview: () => overview(), ...handlers });
  const view = render(<ModsModal rom={rom} t={t} onClose={onClose} onOpenEmulators={onOpenEmulators} onNotify={onNotify} />);
  return { backend, onNotify, onClose, onOpenEmulators, ...view };
}

beforeEach(() => {
  vi.clearAllMocks();
});

describe("Mods window", () => {
  it("shows_ryubing_missing_message", async () => {
    const { onOpenEmulators, backend } = renderModal({ mods_overview: () => overview({ ryubing_installed: false, title_id: null }) });
    expect(await screen.findByText(/Ryubing n'est pas installé/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Installer Ryubing" }));
    expect(onOpenEmulators).toHaveBeenCalledTimes(1);
    expect(backend.count("mods_list")).toBe(0);
  });

  it("missing_title_id_offers_search_and_links", async () => {
    let linked = false;
    const { backend } = renderModal({
      mods_overview: () => overview({ title_id: null }),
      mods_search_games: () => [{ title_id: TID, name: "The Legend of Zelda: TOTK", mod_count: 12 }],
      mods_link_title: () => { linked = true; return null; },
      mods_list: () => list({ catalog: linked ? [summary()] : [] }),
    });
    const input = await screen.findByRole("textbox", { name: "Nom du jeu" });
    expect((input as HTMLInputElement).value).toBe("Zelda TOTK");
    fireEvent.change(input, { target: { value: "Zelda" } });
    fireEvent.click(await screen.findByRole("button", { name: /The Legend of Zelda: TOTK/ }));
    expect(await screen.findByText("60 FPS")).toBeTruthy();
    expect(backend.calls.find((c) => c.cmd === "mods_link_title")?.args).toEqual({ romPath: rom.path, titleId: TID });
    expect(backend.calls.filter((c) => c.cmd === "mods_list").slice(-1)[0]?.args).toEqual({ titleId: TID });
    // The Title ID is shown with a button to change it.
    expect(screen.getByText(`Title ID : ${TID}`)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Changer" }));
    expect(await screen.findByRole("textbox", { name: "Nom du jeu" })).toBeTruthy();
  });

  it("lists_mods_with_author_and_source_link", async () => {
    const { backend } = renderModal({
      mods_list: () => list({ catalog: [summary({ preview_url: "https://images.gamebanana.com/x.jpg" })] }),
    });
    expect(await screen.findByText("60 FPS")).toBeTruthy();
    expect(screen.getByText("par Léo · GitHub")).toBeTruthy();
    expect(screen.getByText("Compatibilité non vérifiée")).toBeTruthy();
    const img = document.querySelector("img[loading='lazy']") as HTMLImageElement;
    expect(img.getAttribute("src")).toBe("https://images.gamebanana.com/x.jpg");
    expect(img.getAttribute("alt")).toBe("60 FPS");
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: /Voir la source/ }));
    });
    const open = backend.calls.find((c) => c.cmd === "plugin:opener|open_url");
    expect(open?.args).toMatchObject({ url: "https://github.com/leo/fps" });
  });

  it("filters_by_type", async () => {
    renderModal({
      mods_list: () => list({ catalog: [summary(), summary({ id: "m2", name: "Cheats vie infinie", type: "cheat" })] }),
    });
    await screen.findByText("60 FPS");
    expect(screen.getByText("Cheats vie infinie")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Cheats" }));
    expect(screen.queryByText("60 FPS")).toBeNull();
    expect(screen.getByText("Cheats vie infinie")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Tous" }));
    expect(screen.getByText("60 FPS")).toBeTruthy();
  });

  it("install_shows_installed_state", async () => {
    let done = false;
    const { backend, onNotify } = renderModal({
      mods_list: () => list({ catalog: [summary()], installed: done ? [installedMod()] : [] }),
      mods_install: () => { done = true; return { status: "installed", installed: installedMod() }; },
    });
    fireEvent.click(await screen.findByRole("button", { name: "Installer" }));
    await waitFor(() => expect(screen.getAllByText("Installé").length).toBeGreaterThan(0));
    expect(backend.calls.find((c) => c.cmd === "mods_install")?.args).toEqual({ titleId: TID, modId: "m1", fileId: null });
    expect(onNotify).toHaveBeenCalledWith("60 FPS installé !", "success");
    expect(screen.queryByRole("button", { name: "Installer" })).toBeNull();
  });

  it("variant_choice_calls_choose_variant", async () => {
    let done = false;
    const { backend } = renderModal({
      mods_list: () => list({ catalog: [summary()], installed: done ? [installedMod()] : [] }),
      mods_install: () => ({ status: "choose_variant", staging_id: "stg1", variants: ["1.0.0", "1.1.0"], preselected: "1.1.0" }),
      mods_choose_variant: () => { done = true; return { status: "installed", installed: installedMod() }; },
    });
    fireEvent.click(await screen.findByRole("button", { name: "Installer" }));
    const second = (await screen.findByRole("radio", { name: "1.1.0" })) as HTMLInputElement;
    expect(second.checked).toBe(true); // preselected
    fireEvent.click(screen.getByRole("radio", { name: "1.0.0" }));
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Installer" }));
    });
    expect(backend.calls.find((c) => c.cmd === "mods_choose_variant")?.args).toEqual({ stagingId: "stg1", variant: "1.0.0" });
    await waitFor(() => expect(screen.getAllByText("Installé").length).toBeGreaterThan(0));
  });

  it("cancelling_or_closing_a_pending_variant_cancels_the_install", async () => {
    const choose: Handler = () => ({ status: "choose_variant", staging_id: "stg9", variants: ["a", "b"], preselected: null });
    const first = renderModal({ mods_list: () => list({ catalog: [summary()] }), mods_install: choose });
    fireEvent.click(await screen.findByRole("button", { name: "Installer" }));
    await screen.findByRole("radio", { name: "a" });
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
    });
    expect(first.backend.calls.find((c) => c.cmd === "mods_cancel_install")?.args).toEqual({ stagingId: "stg9" });
    expect(screen.queryByRole("radio", { name: "a" })).toBeNull();
    first.unmount();

    const second = renderModal({ mods_list: () => list({ catalog: [summary()] }), mods_install: choose });
    fireEvent.click(await screen.findByRole("button", { name: "Installer" }));
    await screen.findByRole("radio", { name: "a" });
    second.unmount();
    expect(second.backend.count("mods_cancel_install")).toBe(1);
  });

  it("link_only_makes_source_the_main_action", async () => {
    const { backend } = renderModal({
      mods_list: () => list({ catalog: [summary()] }),
      mods_install: () => ({ status: "link_only", reason: "no_download", source_url: "https://github.com/leo/fps" }),
    });
    fireEvent.click(await screen.findByRole("button", { name: "Installer" }));
    const main = await screen.findByRole("button", { name: "Ouvrir la page source" });
    expect(main.className).toContain("btn--primary");
    expect(screen.getByText(/pas de patch installable/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Installer" })).toBeNull();
    await act(async () => {
      fireEvent.click(main);
    });
    expect(backend.calls.find((c) => c.cmd === "plugin:opener|open_url")?.args).toMatchObject({ url: "https://github.com/leo/fps" });
  });

  it("unknown_source_has_no_install_button_and_opens_the_source", async () => {
    const { backend } = renderModal({
      mods_list: () => list({ catalog: [summary({ source: "newsource", source_url: "https://example.org/mod" })] }),
    });
    await screen.findByText("60 FPS");
    expect(screen.queryByRole("button", { name: "Installer" })).toBeNull();
    expect(screen.queryByRole("button", { name: /Voir la source/ })).toBeNull();
    const main = screen.getByRole("button", { name: "Ouvrir la page source" });
    expect(main.className).toContain("btn--primary");
    await act(async () => {
      fireEvent.click(main);
    });
    expect(backend.calls.find((c) => c.cmd === "plugin:opener|open_url")?.args).toMatchObject({ url: "https://example.org/mod" });
    expect(backend.count("mods_install")).toBe(0);
  });

  it("opener_fallback_only_opens_https_links", async () => {
    const open = vi.spyOn(window, "open").mockImplementation(() => null);
    const { backend } = renderModal({
      mods_list: () => list({
        catalog: [
          summary({ source_url: "javascript:alert(1)" }),
          summary({ id: "m2", name: "Autre", source_url: "https://github.com/leo/other" }),
        ],
      }),
      "plugin:opener|open_url": () => { throw new Error("hors du scope"); },
    });
    await screen.findByText("Autre");
    const [bad, good] = screen.getAllByRole("button", { name: /Voir la source/ });
    await act(async () => {
      fireEvent.click(bad);
    });
    await waitFor(() => expect(backend.count("plugin:opener|open_url")).toBe(1));
    await act(async () => {});
    expect(open).not.toHaveBeenCalled();
    await act(async () => {
      fireEvent.click(good);
    });
    await waitFor(() => expect(open).toHaveBeenCalledWith("https://github.com/leo/other", "_blank"));
    expect(open).toHaveBeenCalledTimes(1);
    open.mockRestore();
  });

  it("link_only_with_an_unknown_reason_falls_back_to_a_generic_message", async () => {
    renderModal({
      mods_list: () => list({ catalog: [summary()] }),
      mods_install: () => ({ status: "link_only", reason: "brand_new_code", source_url: null }),
    });
    fireEvent.click(await screen.findByRole("button", { name: "Installer" }));
    expect(await screen.findByText(/ne peut pas être installé automatiquement/)).toBeTruthy();
  });

  it("update_badge_reinstalls", async () => {
    const { backend } = renderModal({
      mods_list: () => list({ catalog: [summary()], installed: [installedMod()], updates: ["60 FPS"] }),
      mods_install: () => ({ status: "installed", installed: installedMod() }),
    });
    expect(await screen.findByText("Mise à jour")).toBeTruthy();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Mettre à jour" }));
    });
    expect(backend.calls.find((c) => c.cmd === "mods_install")?.args).toEqual({ titleId: TID, modId: "m1", fileId: null });
  });

  it("hand_added_mods_have_no_buttons", async () => {
    renderModal({
      mods_list: () => list({ installed: [installedMod({ folder: "Mon mod", name: "Mon mod", manifest: null })] }),
    });
    const heading = await screen.findByText("Ajoutés à la main");
    const section = heading.closest("section") as HTMLElement;
    expect(within(section).getByText("Mon mod")).toBeTruthy();
    expect(within(section).queryAllByRole("button")).toHaveLength(0);
    expect(within(section).queryAllByRole("checkbox")).toHaveLength(0);
  });

  it("toggle_and_cheat_checkbox_call_the_backend", async () => {
    const { backend } = renderModal({
      mods_list: () => list({
        installed: [installedMod({ cheats: [{ name: "Vie infinie", enabled: false }, { name: "Argent", enabled: true }] })],
      }),
    });
    const cheat = (await screen.findByRole("checkbox", { name: "Vie infinie" })) as HTMLInputElement;
    expect(cheat.checked).toBe(false);
    expect((screen.getByRole("checkbox", { name: "Argent" }) as HTMLInputElement).checked).toBe(true);
    await act(async () => {
      fireEvent.click(cheat);
    });
    expect(backend.calls.find((c) => c.cmd === "mods_set_cheat")?.args).toEqual({
      titleId: TID, folder: "60 FPS", cheat: "Vie infinie", enabled: true,
    });
    await act(async () => {
      fireEvent.click(screen.getByRole("switch", { name: "Activer 60 FPS" }));
    });
    expect(backend.calls.find((c) => c.cmd === "mods_set_enabled")?.args).toEqual({ titleId: TID, folder: "60 FPS", enabled: false });
  });

  it("uninstall_asks_for_confirmation_first", async () => {
    const { backend } = renderModal({ mods_list: () => list({ installed: [installedMod()] }) });
    fireEvent.click(await screen.findByRole("button", { name: "Désinstaller" }));
    expect(backend.count("mods_uninstall")).toBe(0);
    fireEvent.click(screen.getByRole("button", { name: "Annuler" }));
    expect(backend.count("mods_uninstall")).toBe(0);
    fireEvent.click(screen.getByRole("button", { name: "Désinstaller" }));
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Oui, désinstaller" }));
    });
    expect(backend.calls.find((c) => c.cmd === "mods_uninstall")?.args).toEqual({ titleId: TID, folder: "60 FPS" });
  });

  it("catalog_error_keeps_installed_mods_manageable", async () => {
    renderModal({
      mods_list: () => list({ installed: [installedMod()], catalog_error: "network" }),
    });
    expect(await screen.findByText(/Catalogue injoignable/)).toBeTruthy();
    expect(screen.getByText("60 FPS")).toBeTruthy();
    expect(screen.getByRole("switch", { name: "Activer 60 FPS" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Désinstaller" })).toBeTruthy();
    expect(screen.queryByText(/Aucun mod dans le catalogue/)).toBeNull();
  });

  it("gamebanana_with_several_files_passes_file_id", async () => {
    const gb = summary({ id: "gb1", name: "Textures HD", source: "gamebanana", source_url: "https://gamebanana.com/mods/1" });
    const files = [
      { id: 11, name: "v1.zip", size_bytes: 10, uploaded_at: "2026-01-01T00:00:00Z", download_url: "https://gamebanana.com/dl/11", sha256: null, ambiguous_layout: false },
      { id: 12, name: "v2.zip", size_bytes: 10, uploaded_at: "2026-06-01T00:00:00Z", download_url: "https://gamebanana.com/dl/12", sha256: null, ambiguous_layout: false },
    ];
    const { backend } = renderModal({
      mods_list: () => list({ catalog: [gb] }),
      mods_detail: () => detail({
        ...gb, external: { id: 1, credits: [{ name: "Alice", role: "Textures", url: null }], preview_urls: [], files, compatibility: null },
      }),
      mods_install: () => ({ status: "installed", installed: installedMod() }),
    });
    fireEvent.click(await screen.findByRole("button", { name: "Installer" }));
    const select = (await screen.findByRole("combobox", { name: "Fichier" })) as HTMLSelectElement;
    expect(select.value).toBe("12"); // newest preselected
    expect(backend.count("mods_install")).toBe(0);
    expect(screen.getByText(/Alice/)).toBeTruthy(); // credits
    fireEvent.change(select, { target: { value: "11" } });
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Installer ce fichier" }));
    });
    expect(backend.calls.find((c) => c.cmd === "mods_install")?.args).toEqual({ titleId: TID, modId: "gb1", fileId: 11 });
  });

  it("shows_progress_while_installing", async () => {
    let finish: (v: unknown) => void = () => {};
    renderModal({
      mods_list: () => list({ catalog: [summary()] }),
      mods_install: () => new Promise((resolve) => { finish = resolve; }),
    });
    fireEvent.click(await screen.findByRole("button", { name: "Installer" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Installer" })).toBeNull());
    await act(async () => {
      await emit("mods-progress", { mod_id: "m1", stage: "download", done: 50, total: 200 });
    });
    const bar = await screen.findByRole("progressbar");
    expect(bar.getAttribute("aria-valuenow")).toBe("25");
    await act(async () => {
      await emit("mods-progress", { mod_id: "m1", stage: "extract", done: 0, total: 0 });
    });
    expect(screen.getByText("Extraction…")).toBeTruthy();
    expect(screen.getByRole("progressbar").getAttribute("aria-valuenow")).toBeNull(); // unknown length: indeterminate
    await act(async () => {
      finish({ status: "link_only", reason: "demo", source_url: null });
    });
  });

  it("translates every catalog type, including cheats, translation and unknown ones", async () => {
    renderModal({
      mods_list: () => list({
        catalog: [
          summary({ id: "a", name: "A", type: "cheats" }),
          summary({ id: "b", name: "B", type: "translation" }),
          summary({ id: "c", name: "C", type: "brand_new" }),
        ],
      }),
    });
    await screen.findByText("A");
    expect(screen.getByRole("button", { name: "Cheats" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Traductions" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Autres" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "brand_new" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Autres" }));
    expect(screen.queryByText("A")).toBeNull();
    expect(screen.getByText("C")).toBeTruthy();
  });

  it("ignores_a_stale_mods_list_response_after_switching_game", async () => {
    const TID_B = "0100AAAA00000000";
    let resolveA: (v: unknown) => void = () => {};
    const { backend } = renderModal({
      mods_search_games: () => [{ title_id: TID_B, name: "Autre jeu", mod_count: 1 }],
      mods_list: (args) =>
        (args as { titleId: string }).titleId === TID
          ? new Promise((resolve) => { resolveA = resolve; })
          : list({ catalog: [summary({ id: "b1", name: "Mod du jeu B" })] }),
    });
    fireEvent.click(await screen.findByRole("button", { name: "Changer" }));
    fireEvent.click(await screen.findByRole("button", { name: /Autre jeu/ }));
    expect(await screen.findByText("Mod du jeu B")).toBeTruthy();
    await act(async () => {
      resolveA(list({ catalog: [summary({ id: "a1", name: "Mod du jeu A" })] }));
    });
    expect(screen.queryByText("Mod du jeu A")).toBeNull();
    expect(screen.getByText("Mod du jeu B")).toBeTruthy();
    expect(backend.count("mods_list")).toBe(2);
  });

  it("cancels_the_staging_when_the_window_closed_during_install", async () => {
    let finish: (v: unknown) => void = () => {};
    const { backend, unmount } = renderModal({
      mods_list: () => list({ catalog: [summary()] }),
      mods_install: () => new Promise((resolve) => { finish = resolve; }),
    });
    fireEvent.click(await screen.findByRole("button", { name: "Installer" }));
    await waitFor(() => expect(backend.count("mods_install")).toBe(1));
    unmount();
    await act(async () => {
      finish({ status: "choose_variant", staging_id: "late1", variants: ["a"], preselected: null });
    });
    await waitFor(() => expect(backend.calls.find((c) => c.cmd === "mods_cancel_install")?.args).toEqual({ stagingId: "late1" }));
  });

  it("uses_a_distinct_confirm_label_once_the_file_picker_is_open", async () => {
    const gb = summary({ id: "gb1", name: "Textures HD", source: "gamebanana" });
    const files = [
      { id: 11, name: "v1.zip", size_bytes: 1, uploaded_at: "2026-01-01T00:00:00Z", download_url: "x", sha256: null, ambiguous_layout: false },
      { id: 12, name: "v2.zip", size_bytes: 1, uploaded_at: "2026-06-01T00:00:00Z", download_url: "x", sha256: null, ambiguous_layout: false },
    ];
    renderModal({
      mods_list: () => list({ catalog: [gb] }),
      mods_detail: () => detail({ ...gb, external: { id: 1, credits: [], preview_urls: [], files, compatibility: null } }),
    });
    fireEvent.click(await screen.findByRole("button", { name: "Installer" }));
    expect(await screen.findByRole("button", { name: "Installer ce fichier" })).toBeTruthy();
  });

  it("every_button_is_gamepad_navigable", async () => {
    renderModal({
      mods_list: () => list({
        catalog: [summary(), summary({ id: "m2", name: "Autre", type: "cheat" })],
        installed: [installedMod({ cheats: [{ name: "Vie infinie", enabled: false }] })],
        updates: ["60 FPS"],
      }),
    });
    await screen.findByText("Autre");
    const controls = Array.from(document.querySelectorAll("button, input, select"));
    expect(controls.length).toBeGreaterThan(5);
    const missing = controls.filter((c) => !c.classList.contains("gamepad-nav-item")).map((c) => c.outerHTML);
    expect(missing).toEqual([]);
  });
});
