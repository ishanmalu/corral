import { Action, ActionPanel, Color, Icon, List, showToast, Toast } from "@raycast/api";
import { useEffect, useState } from "react";
import { call, rel } from "./corral";

interface Approval { chatId: string; title: string; account: string; folder: string; tool: string; detail: string; message: string; since: number }

/** What the agent wants to do. Blank means it can't be allowed from here. */
const words = (a: Approval) => (a.detail || a.message || "").trim();

export default function Approvals() {
  const [items, setItems] = useState<Approval[] | null>(null);
  const load = () => call("approvals").then((r) => setItems(r.approvals), (e) => { setItems([]); showToast(Toast.Style.Failure, "Corral", e.message); });
  useEffect(() => { load(); }, []);
  const answer = async (a: Approval, allow: boolean) => {
    // `since` pins the answer to the request shown here; a newer one is refused.
    try { await call("approve", { chat: a.chatId, allow, since: a.since }); showToast(Toast.Style.Success, allow ? "Allowed" : "Denied"); }
    catch (e) { showToast(Toast.Style.Failure, (e as Error).message); }
    load();
  };
  return (
    <List isLoading={items === null} isShowingDetail={!!items?.length}>
      <List.EmptyView title="Nothing waiting on you" icon={Icon.CheckCircle} />
      {(items || []).map((a) => (
        <List.Item
          key={a.chatId + a.since}
          title={a.title}
          subtitle={a.tool}
          accessories={[{ tag: { value: rel(a.since), color: Color.Yellow } }]}
          detail={<List.Item.Detail markdown={"```\n" + (words(a) || "No details came with this request. Look at it in Corral before you allow it.").replace(/```/g, "ˋˋˋ") + "\n```"} metadata={
            <List.Item.Detail.Metadata>
              <List.Item.Detail.Metadata.Label title="Account" text={a.account} />
              <List.Item.Detail.Metadata.Label title="Folder" text={a.folder} />
            </List.Item.Detail.Metadata>
          } />}
          actions={
            <ActionPanel>
              {!!words(a) && <Action title="Allow" icon={Icon.Check} onAction={() => answer(a, true)} />}
              <Action title="Deny" icon={Icon.XMarkCircle} style={Action.Style.Destructive} shortcut={{ modifiers: ["cmd"], key: "d" }} onAction={() => answer(a, false)} />
              <Action title="Refresh" icon={Icon.ArrowClockwise} shortcut={{ modifiers: ["cmd"], key: "r" }} onAction={load} />
            </ActionPanel>
          }
        />
      ))}
    </List>
  );
}
