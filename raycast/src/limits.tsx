import { Action, ActionPanel, Color, Icon, List, showToast, Toast } from "@raycast/api";
import { useEffect, useState } from "react";
import { call, rel } from "./corral";

interface Win { used: number; resetsAt?: number | null }
interface Account { id: string; account: string; agent: string; session?: Win; weekly?: Win; modelWeekly?: Win; out: boolean; outUntil?: number; paused: { id: string; title: string; resumeAt?: number }[] }

const pct = (label: string, w?: Win) => (w ? `${label} ${w.used}%${w.resetsAt ? ` · resets ${rel(w.resetsAt)}` : ""}` : "");

export default function Limits() {
  const [accounts, setAccounts] = useState<Account[] | null>(null);
  const load = () =>
    call("limits").then((r) => setAccounts(r.limits.accounts), (e) => { setAccounts([]); showToast(Toast.Style.Failure, "Corral", e.message); });
  useEffect(() => { load(); }, []);
  const continueAll = async () => {
    const r = await call("continue-all", {}, 120000).catch((e) => { showToast(Toast.Style.Failure, "Corral", e.message); return null; });
    if (r) { showToast(Toast.Style.Success, `Continued ${r.continued} chat${r.continued === 1 ? "" : "s"}`); load(); }
  };
  return (
    <List isLoading={accounts === null}>
      {(accounts || []).map((a) => (
        <List.Item
          key={a.id}
          title={a.account}
          subtitle={[pct("5h", a.session), pct("week", a.weekly)].filter(Boolean).join("  ·  ") || "no usage seen yet"}
          icon={{ source: Icon.CircleFilled, tintColor: a.out ? Color.Red : (a.session?.used ?? 0) >= 80 ? Color.Yellow : Color.Green }}
          accessories={[
            ...(a.paused.length ? [{ text: `${a.paused.length} paused` }] : []),
            ...(a.out ? [{ tag: { value: a.outUntil ? `out · back ${rel(a.outUntil)}` : "out", color: Color.Red } }] : []),
          ]}
          actions={
            <ActionPanel>
              <Action title="Continue All Paused" icon={Icon.Play} onAction={continueAll} />
              <Action title="Refresh" icon={Icon.ArrowClockwise} shortcut={{ modifiers: ["cmd"], key: "r" }} onAction={load} />
            </ActionPanel>
          }
        />
      ))}
    </List>
  );
}
