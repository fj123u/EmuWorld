// "Perfs" strip at the top of the in-game overlay: CPU and RAM of the
// game's emulator and of the PC, and the session time, refreshed every second.
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "./i18n";
import { formatGb, formatSession, percentOf, perfLevel, type PerfSnapshot } from "./perfLevels";

const POLL_MS = 1000;

function valueClass(percent: number): string {
  const level = perfLevel(percent);
  return level === "ok" ? "perf-strip__value" : `perf-strip__value perf-strip__value--${level}`;
}

export default function PerfStrip() {
  const { t } = useTranslation();
  const [snapshot, setSnapshot] = useState<PerfSnapshot | null>(null);

  useEffect(() => {
    let alive = true;
    let pending = false; // a slow reading must not stack calls behind it
    const poll = () => {
      if (pending) return;
      pending = true;
      invoke<PerfSnapshot>("get_game_perf")
        .then((s) => { if (alive && s) setSnapshot(s); })
        .catch(() => {}) // keep the last reading
        .finally(() => { pending = false; });
    };
    poll();
    const id = window.setInterval(poll, POLL_MS);
    return () => { alive = false; window.clearInterval(id); };
  }, []);

  const running = !!snapshot?.running;
  const gameCpu = snapshot?.game_cpu ?? 0;
  const gameRam = snapshot?.game_ram_bytes ?? 0;
  const total = snapshot?.ram_total_bytes ?? 0;

  return (
    <div className="perf-strip">
      <span className="perf-strip__title">{t("perf.title")}</span>
      {running ? (
        <span className="perf-strip__group">
          <span className="perf-strip__label">{t("perf.emulator")}</span>
          <span data-perf="game-cpu" className={valueClass(gameCpu)}>{t("perf.cpu", { value: Math.round(gameCpu) })}</span>
          <span data-perf="game-ram" className={valueClass(percentOf(gameRam, total))}>{t("perf.ram", { value: formatGb(gameRam) })}</span>
        </span>
      ) : (
        <span className="perf-strip__none">{t("perf.noGame")}</span>
      )}
      {snapshot && total > 0 && (
        <span className="perf-strip__group">
          <span className="perf-strip__label">{t("perf.system")}</span>
          <span data-perf="system-cpu" className={valueClass(snapshot.system_cpu)}>{t("perf.cpu", { value: Math.round(snapshot.system_cpu) })}</span>
          <span data-perf="system-ram" className={valueClass(percentOf(snapshot.ram_used_bytes, total))}>
            {t("perf.ramOf", { used: formatGb(snapshot.ram_used_bytes), total: formatGb(total) })}
          </span>
        </span>
      )}
      {running && <span data-perf="session" className="perf-strip__session">{t("perf.session", { value: formatSession(snapshot!.session_secs) })}</span>}
    </div>
  );
}
