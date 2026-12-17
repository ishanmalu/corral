// Settings → Phone → Slack / Discord alerts. The URLs stay in webhooks.json on this
// Mac (never in settings export/import); the UI only ever sees a redacted hint.
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";

type Kind = "slack" | "discord";
interface Status { slack: string | null; discord: string | null }

const LABEL: Record<Kind, string> = { slack: "Slack", discord: "Discord" };
const HINT: Record<Kind, string> = { slack: "https://hooks.slack.com/services/…", discord: "https://discord.com/api/webhooks/…" };

export function WebhookSettings({ onError }: { onError: (m: string) => void }) {
  const [s, setS] = useState<Status | null>(null);
  const [draft, setDraft] = useState<Record<Kind, string>>({ slack: "", discord: "" });
  const [busy, setBusy] = useState<Kind | null>(null);

  useEffect(() => {
    invoke<Status>("webhooks_status").then(setS, (e) => onError(String(e)));
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const save = async (k: Kind, url: string) => {
    try {
      setS(await invoke<Status>("webhooks_set", { kind: k, url }));
      setDraft((d) => ({ ...d, [k]: "" }));
      onError(url ? `${LABEL[k]} webhook saved` : `${LABEL[k]} webhook removed`);
    } catch (e) { onError(String(e)); }
  };
  const test = async (k: Kind) => {
    setBusy(k);
    try { await invoke("webhooks_test", { kind: k }); onError(`Test sent to ${LABEL[k]}`); }
    catch (e) { onError(String(e)); }
    setBusy(null);
  };

  if (!s) return null;
  return (
    <div className="card">
      <div className="card-h"><span>Slack and Discord alerts</span><span className="dim small">instead of, or with, ntfy</span></div>
      <p className="dim small">
        Get the same alerts (run finished, needs approval, limit hit, continued after a reset) in a channel. Paste an incoming-webhook
        URL. It stays on this Mac and is never included in settings export or import.
      </p>
      <div className="form" style={{ border: 0, padding: 0 }}>
        {(["slack", "discord"] as Kind[]).map((k) => (
          <div key={k} className="lbl">
            <span>{LABEL[k]}</span>
            {s[k] ? (
              <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                <code className="small clip">{s[k]}</code>
                <button className="btn" disabled={busy === k} onClick={() => test(k)}>{busy === k ? "Sending…" : "Send test"}</button>
                <button className="btn" onClick={() => save(k, "")}>Remove</button>
              </div>
            ) : (
              <div style={{ display: "flex", gap: 8 }}>
                <input type="password" autoComplete="off" spellCheck={false} placeholder={HINT[k]} value={draft[k]}
                  onChange={(e) => setDraft((d) => ({ ...d, [k]: e.target.value }))} />
                <button className="btn" disabled={!draft[k].trim()} onClick={() => save(k, draft[k])}>Save</button>
              </div>
            )}
          </div>
        ))}
      </div>
    </div>
  );
}
