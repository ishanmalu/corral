import { Action, ActionPanel, Form, popToRoot, showToast, Toast } from "@raycast/api";
import { useEffect, useState } from "react";
import { call } from "./corral";

interface Chat { id: string; title: string; account?: string; running: boolean }
interface Account { id: string; name: string; agent: string }

const NEW = "__new__";

export default function NewPrompt() {
  const [chats, setChats] = useState<Chat[] | null>(null);
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [target, setTarget] = useState<string>(NEW);
  useEffect(() => {
    Promise.all([call("list"), call("accounts")]).then(
      ([l, a]) => { setChats(l.chats); setAccounts(a.accounts.filter((x: Account) => x.agent !== "web")); },
      (e) => { setChats([]); showToast(Toast.Style.Failure, "Corral", e.message); },
    );
  }, []);

  const submit = async (v: { target: string; account?: string; folder?: string; text: string; queue?: boolean }) => {
    const text = v.text.trim();
    if (!text) { await showToast(Toast.Style.Failure, "Write a prompt"); return; }
    try {
      if (v.target === NEW) await call("new", { account: v.account, folder: v.folder || "~", prompt: text }, 60000);
      else await call(v.queue ? "queue" : "send", { chat: v.target, text }, 30000);
      await showToast(Toast.Style.Success, v.target === NEW ? "Chat started" : v.queue ? "Queued" : "Sent");
      popToRoot();
    } catch (e) {
      showToast(Toast.Style.Failure, (e as Error).message);
    }
  };

  return (
    <Form isLoading={chats === null} actions={<ActionPanel><Action.SubmitForm title="Send" onSubmit={submit} /></ActionPanel>}>
      <Form.Dropdown id="target" title="Chat" value={target} onChange={setTarget}>
        <Form.Dropdown.Item value={NEW} title="New chat…" />
        {(chats || []).map((c) => (
          <Form.Dropdown.Item key={c.id} value={c.id} title={`${c.title}${c.account ? ` · ${c.account}` : ""}${c.running ? " ●" : ""}`} />
        ))}
      </Form.Dropdown>
      {target === NEW ? (
        <>
          <Form.Dropdown id="account" title="Account">
            {accounts.map((a) => <Form.Dropdown.Item key={a.id} value={a.id} title={`${a.name} (${a.agent})`} />)}
          </Form.Dropdown>
          <Form.TextField id="folder" title="Folder" placeholder="~/code/project" />
        </>
      ) : (
        <Form.Checkbox id="queue" label="Queue it (send after the current turn)" />
      )}
      <Form.TextArea id="text" title="Prompt" enableMarkdown={false} />
    </Form>
  );
}
