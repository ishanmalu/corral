import { useEffect, useMemo, useRef, useState } from "react";
import { api, shortPath } from "./api";
import { byProject, included, isOld, sizeText, toClear, total, type StorageItem } from "./storage";
import { ago } from "./usage";
import { useArm } from "./useArm";

const base = (p: string) => p.split("/").filter(Boolean).pop() ?? p;

/** Settings, Storage: build folders and git worktrees you can delete to free space. */
export function StorageSettings({ home, onError }: { home: string; onError: (m: string) => void }) {
  const [items, setItems] = useState<StorageItem[] | null>(null);
  const [folders, setFolders] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<"scan" | "clear" | "folder" | null>("scan");
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [result, setResult] = useState<{ text: string; failed: { path: string; reason: string }[] } | null>(null);
  // A new round (the selection changed, or the button lost focus) disarms the button.
  const [round, setRound] = useState(0);
  const [armedKey, arm] = useArm(8000);
  const addButton = useRef<HTMLButtonElement>(null);
  const resultBox = useRef<HTMLDivElement>(null);

  const disarm = () => setRound((n) => n + 1);
  const pick = (next: Set<string>) => { setPicked(next); disarm(); };
  const scan = async () => {
    setBusy("scan");
    setError(null);
    pick(new Set());
    try {
      setFolders(await api.storageFolders());
      setItems(await api.storageScan());
    } catch (e) {
      setItems(null);
      setError(String(e));
    } finally {
      setBusy(null);
    }
  };
  useEffect(() => { void scan(); }, []);
  // The button you pressed is off now, so the keyboard and VoiceOver go to the result.
  useEffect(() => { if (result) resultBox.current?.focus(); }, [result]);

  const groups = useMemo(() => byProject(items ?? []), [items]);
  const going = toClear(items ?? [], picked);
  const amount = sizeText(total(going));
  const builds = (items ?? []).filter((i) => i.kind === "build" && !i.locked);
  const allBuilds = builds.length > 0 && builds.every((i) => picked.has(i.path) || included(i, picked));
  const old = builds.filter((i) => isOld(i));
  const onlyOld = builds.every((i) => picked.has(i.path) === old.includes(i));
  const armed = armedKey === String(round) && going.length > 0;

  const toggle = (path: string) => {
    const next = new Set(picked);
    if (!next.delete(path)) next.add(path);
    pick(next);
  };
  const toggleBuilds = () => {
    const next = new Set(picked);
    for (const i of builds) allBuilds ? next.delete(i.path) : next.add(i.path);
    pick(next);
  };
  /** Worktrees you picked stay picked. */
  const toggleOld = () => {
    const next = new Set(picked);
    for (const i of builds) !onlyOld && old.includes(i) ? next.add(i.path) : next.delete(i.path);
    pick(next);
  };
  const clear = async (clicks: number) => {
    // A double-click is one decision, not two.
    if (clicks > 1 && armed) return;
    if (!arm(String(round))) return;
    setBusy("clear");
    setResult(null);
    try {
      const { freed, failed } = await api.storageClear(going.map((i) => i.path));
      const text = failed.length >= going.length ? "Nothing was deleted." : `Freed ${sizeText(freed)}.`;
      onError([text, ...failed.map((f) => `Kept ${shortPath(f.path, home)}: ${f.reason}`)].join("\n"));
      setResult({ text, failed });
    } catch (e) {
      onError(String(e));
      setResult({ text: String(e), failed: [] });
    }
    await scan();
  };
  const addFolder = async () => {
    setBusy("folder");
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const dir = await open({ directory: true, multiple: false, defaultPath: home, title: "Add a folder to Storage" });
      if (typeof dir !== "string") return setBusy(null);
      await api.storageAddFolder(dir);
    } catch (e) {
      setBusy(null);
      return onError(String(e));
    }
    await scan();
  };
  const removeFolder = async (path: string) => {
    setBusy("folder");
    try {
      await api.storageRemoveFolder(path);
    } catch (e) {
      setBusy(null);
      return onError(String(e));
    }
    addButton.current?.focus();
    await scan();
  };

  return (
    <div className="s-sec">
      <h2>Storage</h2>
      <p className="dim">
        Build folders and git worktrees in the projects you have chats for, and in the folders you add. Build files come back with the next build or install.
        When you delete a worktree, its branch stays.
      </p>
      {result && (
        <div className="card" ref={resultBox} tabIndex={-1} role="status">
          <span>{result.text}</span>
          {result.failed.length > 0 && (
            <ul className="sto-failed small">
              {result.failed.map((f) => <li key={f.path}>Kept {shortPath(f.path, home)}: {f.reason}</li>)}
            </ul>
          )}
        </div>
      )}
      <div className="card">
        <div className="card-h"><span>Total</span><span className="dim">{items ? sizeText(total(items)) : error ? "Unknown" : "…"}</span></div>
        <p className="dim small" role="status">
          {busy === "scan" ? "Looking for build folders and worktrees…"
            : busy === "clear" ? "Deleting…"
            : armed ? "Click again to delete. You can't undo this."
            : going.length ? `${going.length} selected, ${amount}`
            : items?.length ? "Select what you want to delete." : ""}
        </p>
        {error && <p className="small" role="alert">Could not check your storage: {error}</p>}
        <div className="sto-acts">
          {builds.length > 0 && (
            <button className="btn" disabled={!!busy} onClick={toggleBuilds}>{allBuilds ? "Unselect build folders" : "Select all build folders"}</button>
          )}
          {old.length > 0 && old.length < builds.length && (
            <button className="btn" disabled={!!busy} onClick={toggleOld}>{onlyOld ? "Unselect old build folders" : "Select only those older than 30 days"}</button>
          )}
          {!!items?.length && (
            <button className={"btn" + (armed ? " danger-b" : "")} disabled={!!busy || !going.length} onBlur={disarm} onClick={(e) => clear(e.detail)}
              // Holding Enter down is one decision too.
              onKeyDown={(e) => e.repeat && e.key === "Enter" && e.preventDefault()}>
              {busy === "clear" ? "Deleting…" : armed ? `Delete ${amount} for good?` : going.length ? `Delete ${amount}` : "Delete"}
            </button>
          )}
          <button className="btn" disabled={!!busy} onClick={() => void scan()}>{error ? "Try again" : "Check again"}</button>
        </div>
      </div>
      <div className="card">
        <div className="card-h"><span>Added folders</span></div>
        <p className="dim small">Add a project that has no chat in Corral, or a folder with projects in it.</p>
        {folders.map((f) => (
          <div className="sto-row off sto-folder" key={f}>
            <span className="sto-name" title={f}>{shortPath(f, home)}</span>
            <button className="btn" disabled={!!busy} aria-label={`Remove ${shortPath(f, home)} from this list`} title="Takes it off this list. Its files stay." onClick={() => void removeFolder(f)}>Remove</button>
          </div>
        ))}
        {/* Stays on while it scans, so the keyboard keeps its place. */}
        <div className="sto-acts"><button className="btn" ref={addButton} aria-disabled={!!busy} onClick={() => { if (!busy) void addFolder(); }}>Add folder…</button></div>
      </div>
      {items?.length === 0 && !busy && <div className="card"><span className="dim">Nothing to delete. No build folders or worktrees found.</span></div>}
      {groups.map((g) => (
        <div className="card" key={g.project} role="group" aria-label={base(g.project)}>
          <div className="card-h"><span title={g.project}>{base(g.project)}</span><span className="dim">{sizeText(g.bytes)}</span></div>
          <div className="dim small sto-path">{shortPath(g.project, home)}</div>
          {g.items.map((i) => {
            const inc = included(i, picked);
            return (
              <label key={i.path} className={"sto-row" + (i.locked ? " off" : "")} title={i.path}>
                <input type="checkbox" checked={!i.locked && (inc || picked.has(i.path))} disabled={!!i.locked || inc || !!busy} onChange={() => toggle(i.path)} />
                <span className="sto-name">
                  <span>{i.name}</span>
                  <span className="dim small">
                    {i.kind === "worktree" ? "Worktree" : i.inside ? `Build folder in worktree ${base(i.inside)}` : "Build folder"}
                    {i.lastUsed > 0 && `, changed ${ago(i.lastUsed * 1000)}`}
                    {inc && ". Included with the worktree"}
                  </span>
                  {i.locked && <span className="small">Can't delete: {i.locked}</span>}
                </span>
                <span className="sto-size">{sizeText(i.bytes)}</span>
              </label>
            );
          })}
        </div>
      ))}
    </div>
  );
}
