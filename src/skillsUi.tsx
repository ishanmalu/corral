// Settings › Extensions: skills and plugins, on or off for chats Corral starts.
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Ext = { kind: "skill" | "plugin"; name: string; description: string; foundIn: string[]; enabled: boolean };

export function SkillsPlugins({ onError }: { onError: (m: string) => void }) {
  const [list, setList] = useState<Ext[] | null>(null);
  const [q, setQ] = useState("");
  const load = () => invoke<Ext[]>("extensions_list").then(setList).catch((e) => onError(String(e)));
  useEffect(() => { load(); }, []);
  const toggle = async (e: Ext) => {
    setList((l) => l?.map((x) => (x === e ? { ...x, enabled: !x.enabled } : x)) ?? null);
    try { await invoke("extension_set", { kind: e.kind, name: e.name, on: !e.enabled }); } catch (x) { onError(String(x)); load(); }
  };
  if (!list) return null;
  const f = q.trim().toLowerCase();
  const shown = list.filter((e) => !f || (e.name + " " + e.description).toLowerCase().includes(f));
  const group = (kind: Ext["kind"], title: string, empty: string) => {
    const rows = shown.filter((e) => e.kind === kind);
    return (
      <>
        <h3 className="sp-h">{title} <span className="dim">{list.filter((e) => e.kind === kind && e.enabled).length} of {list.filter((e) => e.kind === kind).length} on</span></h3>
        {rows.length === 0 && <div className="card dim small">{f ? "No matches." : empty}</div>}
        <div className="sp-list">
          {rows.map((e) => (
            <label key={e.kind + e.name} className={"sp-row" + (e.enabled ? "" : " off")}>
              <span className="sp-txt">
                <span className="sp-name">{e.name}</span>
                {e.description && <span className="dim small sp-desc">{e.description}</span>}
                <span className="dim small">{e.foundIn.join(", ")}</span>
              </span>
              <span className={"xsw" + (e.enabled ? " on" : "")} role="switch" aria-checked={e.enabled} tabIndex={0}
                onClick={(ev) => { ev.preventDefault(); toggle(e); }}
                onKeyDown={(ev) => { if (ev.key === " " || ev.key === "Enter") { ev.preventDefault(); toggle(e); } }}><i /></span>
            </label>
          ))}
        </div>
      </>
    );
  };
  return (
    <div className="sp">
      <p className="dim small">
        Switch skills and plugins off for the Claude Code chats Corral starts, say to keep context small. Your own Claude
        settings aren't changed, and a change applies to chats started after it.
      </p>
      {list.length > 8 && <input className="sp-q" placeholder="Filter skills and plugins" value={q} onChange={(e) => setQ(e.target.value)} />}
      {group("skill", "Skills", "No skills installed. Add folders with a SKILL.md to ~/.claude/skills.")}
      {group("plugin", "Plugins", "No plugins installed. Add them with /plugin in Claude Code.")}
    </div>
  );
}
