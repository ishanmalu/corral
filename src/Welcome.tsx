import { useEffect, useRef, useState } from "react";
import { api, type Profile, type Snapshot } from "./api";
import { logoFor, PixelLogo } from "./Logo";
import { usePage } from "./usePage";
import { keyLabel } from "./keys";

const KEY = "corral.welcomed";

export function shouldWelcome(): boolean {
  try {
    return localStorage.getItem(KEY) !== "1";
  } catch {
    return false;
  }
}

export function markWelcomed() {
  try {
    localStorage.setItem(KEY, "1");
  } catch {
    /* fine */
  }
}

interface Props {
  snap: Snapshot;
  profiles: Profile[];
  onInstall: (command: string) => void;
  onSignIn: (p: Profile) => void;
  onAddAccount: () => void;
  onRefresh: () => Promise<unknown>;
  onDone: () => void;
}

// First run: get Claude Code installed, sign in, learn three keys.
export function Welcome({ snap, profiles, onInstall, onSignIn, onAddAccount, onRefresh, onDone }: Props) {
  const [checking, setChecking] = useState(false);
  const page = useRef<HTMLDivElement>(null);
  usePage(page);
  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === "Escape" && !e.defaultPrevented) onDone(); };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  });
  const claude = snap.agents.find((a) => a.id === "claude");
  const installed = snap.agentsFound?.claude === true;
  const accounts = profiles.filter((p) => p.agent === "claude");

  const check = async () => {
    setChecking(true);
    try {
      await api.rescanAgents();
      await onRefresh();
    } finally {
      setChecking(false);
    }
  };

  return (
    <div className="overlay welcome-scrim">
      <div className="welcome" ref={page} role="dialog" aria-modal="true" aria-label="Welcome to Corral">
        <div className="w-head">
          <PixelLogo id="claude" size={22} />
          <div>
            <div className="w-title">Welcome to Corral</div>
            <div className="w-sub">All your Claude Code accounts, side by side, with usage always in view.</div>
          </div>
        </div>

        <div className="w-step">
          <span className={`w-num ${installed ? "ok" : ""}`}>{installed ? "✓" : "1"}</span>
          <div className="w-body">
            <div className="w-label">Claude Code</div>
            {installed ? (
              <div className="w-text">Installed. Corral runs the official <code>claude</code> command.</div>
            ) : (
              <>
                <div className="w-text">Corral runs Anthropic's official Claude Code. It isn't on this Mac yet.</div>
                <code className="w-cmd">{claude?.install || "curl -fsSL https://claude.ai/install.sh | bash"}</code>
                <div className="w-row">
                  <button className="btn primary" onClick={() => onInstall(claude?.install || "curl -fsSL https://claude.ai/install.sh | bash")}>
                    Install in a Terminal chat
                  </button>
                  <button className="btn" onClick={check} disabled={checking}>{checking ? "Checking…" : "Check again"}</button>
                </div>
              </>
            )}
          </div>
        </div>

        <div className={`w-step ${installed ? "" : "off"}`}>
          {(() => {
            const signedIn = accounts.some((p) => snap.identities?.[p.id]?.email);
            return <span className={`w-num ${signedIn ? "ok" : ""}`}>{signedIn ? "✓" : "2"}</span>;
          })()}
          <div className="w-body">
            <div className="w-label">Sign in</div>
            <div className="w-text">
              Each account keeps its own login. <b>This Mac</b> uses your normal Claude login; add more accounts for work or a second plan.
            </div>
            {installed && (
              <div className="w-accts">
                {accounts.map((p) => {
                  const email = snap.identities?.[p.id]?.email;
                  return (
                    <div key={p.id} className="w-acct">
                      <PixelLogo id={logoFor(p)} color={p.color || undefined} size={12} />
                      <span className="w-name">{p.group} · {p.name}</span>
                      {email ? (
                        <span className="w-email">{email}</span>
                      ) : (
                        <button className="btn" onClick={() => onSignIn(p)}>Sign in</button>
                      )}
                    </div>
                  );
                })}
                <button className="btn w-add" onClick={onAddAccount}>+ Add another Claude account</button>
              </div>
            )}
          </div>
        </div>

        <div className="w-step">
          <span className="w-num">3</span>
          <div className="w-body">
            <div className="w-label">Get around</div>
            <div className="w-keys">
              {keyLabel("new") && <span><kbd>{keyLabel("new")}</kbd> new chat</span>}
              {keyLabel("jump") && <span><kbd>{keyLabel("jump")}</kbd> everything else</span>}
              {keyLabel("settings") && <span><kbd>{keyLabel("settings")}</kbd> settings</span>}
            </div>
            <div className="w-text">The menu bar icon shows each account's 5-hour and weekly limits.</div>
          </div>
        </div>

        <div className="w-foot">
          <button className="btn primary" onClick={onDone}>Start using Corral</button>
        </div>
      </div>
    </div>
  );
}
