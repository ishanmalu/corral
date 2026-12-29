import { useEffect, useState } from "react";
import { api, type Snapshot } from "./api";
import { logoFor, PixelLogo } from "./Logo";
import { sortProfiles } from "./App";
import { loadTray, saveTray, trayTitle, type TrayPrefs } from "./trayPrefs";
import type { Usage } from "./usage";

const HINT: Record<TrayPrefs["title"], string> = {
  icon: "Just the icon. Click it for the usage panel.",
  waiting: "A number appears only when chats are waiting for you.",
  busiest: "The account closest to its limit, as one number.",
  each: "One short number per account, by first letter.",
  runsout: "The time the first account runs out at its current pace, e.g. ↓5:44. Empty when nothing is close.",
  timeleft: "How long until the first account runs out at its current pace. Empty when nothing is close.",
};

const STYLES: [TrayPrefs["title"], string][] = [
  ["icon", "Icon only"],
  ["waiting", "Waiting"],
  ["busiest", "Busiest %"],
  ["each", "Each account"],
  ["runsout", "Runs out at"],
  ["timeleft", "Time left"],
];

// Settings → Menu bar: the text beside the icon, and what the usage panel shows.
export function MenuBarSettings({ snap, usage }: { snap: Snapshot; usage: Record<string, Usage> }) {
  const [p, setP] = useState<TrayPrefs>(loadTray);
  // Builds on the latest saved value, so quick successive changes don't drop each other.
  const set = (patch: Partial<TrayPrefs>) => {
    const next = { ...loadTray(), ...patch };
    saveTray(next);
    setP(next);
  };
  const seg = <K extends keyof TrayPrefs>(key: K, opts: [TrayPrefs[K], string][]) => (
    <div className="seg">
      {opts.map(([v, label]) => (
        <button key={String(v)} className={p[key] === v ? "on" : ""} aria-pressed={p[key] === v} onClick={() => set({ [key]: v } as Partial<TrayPrefs>)}>
          {label}
        </button>
      ))}
    </div>
  );
  const toggle = (key: "show5h" | "showWeek" | "showReset" | "showPace" | "compact" | "waitingBadge", label: string) => (
    <label className="mb-check">
      <input type="checkbox" checked={p[key]} onChange={(e) => set({ [key]: e.target.checked })} />
      <span>{label}</span>
    </label>
  );
  const [shown, setShown] = useState(true);
  useEffect(() => { api.trayGet().then(setShown).catch(() => {}); }, []);
  const accounts = sortProfiles(snap.profiles).filter((a) => a.agent === "claude" || a.agent === "codex");

  return (
    <div className="s-sec">
      <h2>Menu bar</h2>
      <p className="dim">What sits next to Corral's icon at the top of your screen, and what the usage panel lists when you click it.</p>
      <label className="mb-check mb-show">
        <input type="checkbox" checked={shown} onChange={(e) => { const on = e.target.checked; api.trayShow(on).then(() => setShown(on)).catch(() => {}); }} />
        <span>Show Corral in the menu bar</span>
      </label>

      <div className="mb-gallery" role="radiogroup" aria-label="Menu bar style">
        {STYLES.map(([v, label]) => {
          const t = trayTitle({ ...p, title: v }, snap.profiles, usage, 2, Date.now() + 2.2 * 3600_000);
          return (
            <button key={v} role="radio" aria-checked={p.title === v} className={"mb-style" + (p.title === v ? " on" : "")} onClick={() => set({ title: v })}>
              <span className="mb-fake">
                <span className="mb-apple"></span>
                <span className="mb-sp" />
                <span className="mb-glyph">◫</span>
                {t && <span className="mb-text">{t}</span>}
                <span className="mb-clock">9:41</span>
              </span>
              <span className="mb-name">{label}</span>
            </button>
          );
        })}
      </div>
      <p className="dim small mb-hint">{HINT[p.title]} Previews use 2 waiting chats and an example run-out time.</p>
      {p.title !== "runsout" && p.title !== "timeleft" && p.title !== "icon" && (
        <div className="mb-indent">
          <label className="mb-check">
            <input type="checkbox" checked={p.forecast} onChange={(e) => set({ forecast: e.target.checked })} />
            <span>Add the run-out time when an account is burning fast <span className="dim">(e.g. 42% ↓5:44)</span></span>
          </label>
        </div>
      )}

      <div className="form mb-form">
        {(p.title === "busiest" || p.title === "each") && (
          <>
            <div className="lbl">
              <span>Limit</span>
              {seg("window", [["tightest", "Fullest"], ["5h", "5h"], ["week", "Week"]])}
            </div>
            <div className="lbl">
              <span>Number</span>
              {seg("metric", [["used", "% used"], ["left", "% left"]])}
            </div>
            <div className="mb-indent">{toggle("waitingBadge", "Also show how many chats are waiting")}</div>
          </>
        )}
      </div>

      <h3 className="mb-h">Panel</h3>
      <div className="mb-grid">
        {toggle("show5h", "5-hour limit")}
        {toggle("showWeek", "Weekly limit")}
        {toggle("showReset", "Reset countdowns")}
        {toggle("showPace", "Even-pace marker")}
        {toggle("compact", "Compact rows")}
      </div>
      {p.title !== "busiest" && p.title !== "each" && (
        <div className="form mb-form">
          <div className="lbl">
            <span>Panel numbers</span>
            {seg("metric", [["used", "% used"], ["left", "% left"]])}
          </div>
        </div>
      )}

      <h3 className="mb-h">Accounts</h3>
      {accounts.length === 0 ? (
        <p className="dim small">No Claude accounts yet.</p>
      ) : (
        <div className="mb-accts">
          {accounts.map((a) => {
            const on = !p.hidden.includes(a.id);
            return (
              <label key={a.id} className="mb-check">
                <input
                  type="checkbox"
                  checked={on}
                  onChange={() => set({ hidden: on ? [...p.hidden, a.id] : p.hidden.filter((h) => h !== a.id) })}
                />
                <PixelLogo id={logoFor(a)} color={a.color || undefined} size={11} />
                <span>{a.group} · {a.name}</span>
              </label>
            );
          })}
        </div>
      )}
    </div>
  );
}
