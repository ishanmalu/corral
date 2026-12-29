// Settings → Phone (phone companion server) and Settings → Data → Share settings.
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { useArm } from "./useArm";
import { WebhookSettings } from "./WebhookSettings";

export interface PhoneDevice {
  id: string;
  name: string;
  pairedAt: number;
  lastSeen: number;
}
export interface PhoneStatus {
  enabled: boolean;
  bind: string;
  port: number;
  running: boolean;
  error: string | null;
  url: string;
  qr: string;
  devices: PhoneDevice[];
  tailscale: string | null;
}
export interface ImportPreview {
  addAccounts: string[];
  changeAccounts: string[];
  addMcp: string[];
  changeMcp: string[];
  changePrefs: string[];
  commands?: string[];
  applied: boolean;
}

export const phoneApi = {
  status: () => invoke<PhoneStatus>("remote_status"),
  configure: (enabled: boolean, bind: string, port: number) => invoke<void>("remote_configure", { enabled, bind, port }),
  regenerate: () => invoke<void>("remote_regenerate"),
  revoke: (id: string) => invoke<void>("remote_revoke", { id }),
  exportSettings: (path: string) => invoke<void>("export_settings", { path }),
  importSettings: (path: string, preview: boolean) => invoke<ImportPreview>("import_settings", { path, preview }),
};

const ago = (ms: number) => {
  const m = Math.round((Date.now() - ms) / 60000);
  return m < 1 ? "just now" : m < 60 ? `${m}m ago` : m < 1440 ? `${Math.round(m / 60)}h ago` : `${Math.round(m / 1440)}d ago`;
};

export function PhoneSettings({ onError }: { onError: (m: string) => void }) {
  const [armed, arm] = useArm();
  const [s, setS] = useState<PhoneStatus | null>(null);
  const [err, setErr] = useState("");
  const [bind, setBind] = useState("");
  const [port, setPort] = useState("");
  const [show, setShow] = useState(false);
  const load = () =>
    phoneApi
      .status()
      .then((x) => {
        setS(x);
        setErr("");
        setBind((b) => b || x.bind);
        setPort((p) => p || String(x.port));
      })
      .catch((e) => setErr(String(e))); // asked every 5 s: say it on the page, not in a new message each time
  useEffect(() => {
    load();
    const t = setInterval(() => !document.hidden && load(), 5000);
    return () => clearInterval(t);
  }, []);
  const apply = async (enabled: boolean, b = bind, p = port) => {
    try {
      await phoneApi.configure(enabled, b, Number(p) || 7428);
    } catch (e) {
      onError(String(e));
    }
    load();
  };
  const act = async (f: () => Promise<unknown>, done?: string) => {
    try {
      await f();
      if (done) onError(done);
    } catch (e) {
      onError(String(e));
    }
    load();
  };
  if (!s) return <div className="s-sec"><h2>Phone</h2><p className="dim" role="status">{err ? `Couldn't read the phone link: ${err}. Trying again…` : "Checking the phone link…"}</p></div>;
  const local = ["127.0.0.1", "::1"].includes(s.bind);
  return (
    <div className="s-sec">
      <h2>Phone</h2>
      {err && <p className="warn-t" role="alert">Couldn't read the phone link: {err}</p>}
      <p className="dim">
        Check chats, answer approvals and send prompts from your phone's browser. Off by default. Corral serves a small page on the
        address you pick; pair a phone once with the code below. Use your Tailscale address to reach it away from this Mac.
      </p>
      <div className="card">
        <div className="card-h">
          <span>Phone companion</span>
          <span className={"small " + (s.running ? "ok-t" : "dim")}>{s.running ? "on" : "off"}</span>
        </div>
        <div className="form" style={{ border: 0, padding: 0 }}>
          <div className="lbl">
            <span>Server</span>
            <div className="seg">
              <button className={s.enabled ? "on" : ""} aria-pressed={!!(s.enabled)} onClick={() => apply(true)}>On</button>
              <button className={!s.enabled ? "on" : ""} aria-pressed={!!(!s.enabled)} onClick={() => apply(false)}>Off</button>
            </div>
          </div>
          <label className="lbl">
            <span>Address</span>
            <input value={bind} onChange={(e) => setBind(e.target.value)} placeholder="127.0.0.1" spellCheck={false} />
          </label>
          <label className="lbl">
            <span>Port</span>
            <input value={port} onChange={(e) => setPort(e.target.value.replace(/\D/g, ""))} inputMode="numeric" style={{ maxWidth: 100 }} />
          </label>
          <div style={{ gap: 8, display: "flex", flexWrap: "wrap" }}>
            <button className="btn" disabled={bind === s.bind && port === String(s.port)} onClick={() => apply(s.enabled)}>Save address</button>
            {s.tailscale && s.tailscale !== bind && (
              <button className="btn" onClick={() => { setBind(s.tailscale!); apply(s.enabled, s.tailscale!); }}>Use Tailscale ({s.tailscale})</button>
            )}
          </div>
        </div>
        {s.error && <p className="small" style={{ color: "var(--red)" }}>{s.error}</p>}
        {local && s.enabled && <p className="dim small">127.0.0.1 is only reachable from this Mac. Pick your Tailscale address to use it from your phone.</p>}
        {!s.tailscale && <p className="dim small">Tailscale not found. Install it on this Mac and your phone for a private link that works anywhere.</p>}
      </div>
      <div className="card">
        <div className="card-h"><span>Pair a phone</span><span className="dim small">works once, for 10 minutes</span></div>
        {show ? (
          <>
            <div className="phone-qr" dangerouslySetInnerHTML={{ __html: s.qr }} />
            <code className="small clip phone-url">{s.url}</code>
            <p className="dim small">Scan with your phone's camera, or open the link on it. Anyone with this code can pair, so keep it to yourself.</p>
          </>
        ) : (
          <p className="dim small">Shows a QR code and link that pairs one phone, then expires.</p>
        )}
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          <button className="btn primary" onClick={() => setShow(!show)}>{show ? "Hide code" : "Show pairing code"}</button>
          {show && <button className="btn" onClick={() => navigator.clipboard?.writeText(s.url).then(() => onError("Link copied"))}>Copy link</button>}
          <button className="btn" onClick={() => act(phoneApi.regenerate, "New pairing code")}>New code</button>
        </div>
      </div>
      <div className="card">
        <div className="card-h"><span>Connected devices</span><span className="dim">{s.devices.length}</span></div>
        {s.devices.length === 0 && <p className="dim small">No phones paired yet.</p>}
        {s.devices.map((d) => (
          <div key={d.id} className="arch-row">
            <span className="arch-t">{d.name}</span>
            <span className="dim small arch-p">paired {ago(d.pairedAt)} · seen {ago(d.lastSeen)}</span>
            <button className={"btn" + (armed === d.id ? " danger" : "")} onClick={() => { if (arm(d.id)) act(() => phoneApi.revoke(d.id), `${d.name} unpaired`); }}>{armed === d.id ? "Unpair it?" : "Revoke"}</button>
          </div>
        ))}
      </div>
      <WebhookSettings onError={onError} />
    </div>
  );
}

/** Settings → Data card: export / import shared settings, with a preview. */
export function ShareSettings({ onChange, onError }: { onChange: () => Promise<unknown>; onError: (m: string) => void }) {
  const [pending, setPending] = useState<{ path: string; pv: ImportPreview } | null>(null);
  const doExport = async () => {
    try {
      const { save } = await import("@tauri-apps/plugin-dialog");
      const path = await save({ defaultPath: "corral-settings.json", filters: [{ name: "JSON", extensions: ["json"] }] });
      if (!path) return;
      await phoneApi.exportSettings(path);
      onError("Settings exported");
    } catch (e) {
      onError(String(e));
    }
  };
  const doPreview = async () => {
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const path = await open({ multiple: false, filters: [{ name: "JSON", extensions: ["json"] }] });
      if (!path || Array.isArray(path)) return;
      setPending({ path, pv: await phoneApi.importSettings(path, true) });
    } catch (e) {
      onError(String(e));
    }
  };
  const doImport = async () => {
    if (!pending) return;
    try {
      await phoneApi.importSettings(pending.path, false);
      setPending(null);
      onError("Settings imported");
      await onChange();
    } catch (e) {
      onError(String(e));
    }
  };
  const pv = pending?.pv;
  const empty = pv && ![pv.addAccounts, pv.changeAccounts, pv.addMcp, pv.changeMcp, pv.changePrefs].some((l) => l.length);
  const line = (label: string, l: string[]) => l.length > 0 && <li><b>{label}</b> {l.join(", ")}</li>;
  return (
    <div className="card">
      <div className="card-h"><span>Share settings</span></div>
      <p className="dim small">
        Accounts (names, groups, colours, folder rules), MCP servers, Claude and Autopilot settings as a JSON file. Never logins, keys,
        secret values or your ntfy topic. Importing adds and updates; it never removes anything.
      </p>
      {pv && (
        <div className="share-pv small">
          {empty ? (
            <p className="dim">Nothing to change: this Mac already matches that file.</p>
          ) : (
            <ul>
              {line("Add accounts:", pv.addAccounts)}
              {line("Update accounts:", pv.changeAccounts)}
              {line("Add MCP servers:", pv.addMcp)}
              {line("Update MCP servers:", pv.changeMcp)}
              {line("Change settings:", pv.changePrefs)}
              {!!pv.commands?.length && (
                <div className="share-cmds">
                  <b>Will run on this Mac, check these:</b>
                  <ul>{pv.commands.map((c) => <li key={c}><code>{c}</code></li>)}</ul>
                  <span className="dim small">New and changed MCP servers are switched off. Turn each on per account once you trust it, and add its keys again.</span>
                </div>
              )}
            </ul>
          )}
          {pv.addAccounts.length > 0 && <p className="dim">New accounts with their own login need signing in after import.</p>}
        </div>
      )}
      <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
        {pending ? (
          <>
            {!empty && <button className="btn primary" onClick={doImport}>Import</button>}
            <button className="btn" onClick={() => setPending(null)}>Cancel</button>
          </>
        ) : (
          <>
            <button className="btn" onClick={doExport}>Export…</button>
            <button className="btn" onClick={doPreview}>Import…</button>
          </>
        )}
      </div>
    </div>
  );
}
