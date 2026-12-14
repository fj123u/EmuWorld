import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import { mockBackend } from "./test/tauriMock";
import PerfStrip from "./PerfStrip";
import fr from "./i18n/fr";

const GB = 1024 ** 3;
const busy = {
  running: true, game_cpu: 25.4, game_ram_bytes: 2 * GB,
  system_cpu: 85, ram_used_bytes: 15.5 * GB, ram_total_bytes: 16 * GB, session_secs: 3909,
};

beforeEach(() => localStorage.setItem("emuworld-locale", "fr"));
afterEach(() => {
  vi.useRealTimers();
  localStorage.clear();
});

async function flush() {
  await act(async () => { await Promise.resolve(); await Promise.resolve(); });
}

describe("Perfs strip", () => {
  it("shows the emulator and PC numbers with their levels", async () => {
    mockBackend({ get_game_perf: () => busy });
    const { container } = render(<PerfStrip />);
    await screen.findByText(/1:05:09/);
    const text = container.textContent ?? "";
    expect(text).toContain("25 %");
    expect(text).toContain("2.0");
    expect(text).toContain("85 %");
    expect(text).toContain("15.5 / 16.0");
    expect(container.querySelector('[data-perf="system-cpu"]')!.className).toContain("perf-strip__value--warn");
    expect(container.querySelector('[data-perf="system-ram"]')!.className).toContain("perf-strip__value--high");
    expect(container.querySelector('[data-perf="game-cpu"]')!.className).not.toContain("--");
  });

  it("says no game is running when nothing is tracked", async () => {
    mockBackend({ get_game_perf: () => ({ ...busy, running: false, game_cpu: null, game_ram_bytes: null, session_secs: 0 }) });
    const { container } = render(<PerfStrip />);
    await screen.findByText(fr.perf.noGame);
    expect(container.querySelector('[data-perf="game-cpu"]')).toBeNull();
  });

  it("shows the no-game state when the backend fails", async () => {
    mockBackend({ get_game_perf: () => { throw new Error("boom"); } });
    render(<PerfStrip />);
    await screen.findByText(fr.perf.noGame);
  });

  it("polls every second and stops when closed", async () => {
    vi.useFakeTimers();
    const backend = mockBackend({ get_game_perf: () => busy });
    const { unmount } = render(<PerfStrip />);
    await flush();
    expect(backend.count("get_game_perf")).toBe(1);
    await act(async () => { vi.advanceTimersByTime(1000); });
    await flush();
    expect(backend.count("get_game_perf")).toBe(2);
    unmount();
    await act(async () => { vi.advanceTimersByTime(3000); });
    expect(backend.count("get_game_perf")).toBe(2);
  });

  it("doesn't stack calls while a reading is still on its way", async () => {
    vi.useFakeTimers();
    const backend = mockBackend({ get_game_perf: () => new Promise(() => {}) });
    render(<PerfStrip />);
    await flush();
    await act(async () => { vi.advanceTimersByTime(3000); });
    expect(backend.count("get_game_perf")).toBe(1);
  });
});
