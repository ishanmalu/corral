// Claude Code's stream-json log as chat items, read as it arrives.

export type Ev = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
export interface Tool { id: string; name: string; input: Ev; result?: string; error?: boolean }
export type Ask = { k: "ask"; requestId: string; name: string; input: Ev; description?: string; suggestions?: unknown; answered?: boolean; allowed?: boolean };
export type Item =
  | { k: "you"; text: string }
  | { k: "text"; text: string }
  | { k: "tool"; tool: Tool }
  | Ask
  | { k: "done"; ms?: number; error?: boolean };

function textOf(content: unknown): string {
  if (typeof content === "string") return content;
  if (Array.isArray(content)) return content.map((c) => (typeof c === "string" ? c : c?.text ?? "")).join("\n");
  return "";
}

/** Keeps its place, so a new line costs the same in a long chat as in a short one. A changed item is a new object. */
export function reader() {
  const items: Item[] = [];
  const tools = new Map<string, number>();
  const asks = new Map<string, number>();
  let partial = "";
  const one = (line: string) => {
    let e: Ev;
    try {
      e = JSON.parse(line);
    } catch {
      return;
    }
    if (!e || typeof e !== "object") return;
    if (e.type === "stream_event") {
      const d = e.event?.delta;
      if (e.event?.type === "content_block_delta" && d?.type === "text_delta") partial += d.text ?? "";
      else if (e.event?.type === "message_start") partial = "";
    } else if (e.type === "corral_user") items.push({ k: "you", text: e.text });
    else if (e.type === "assistant") {
      partial = "";
      for (const b of e.message?.content ?? []) {
        if (b.type === "text" && b.text?.trim()) items.push({ k: "text", text: b.text });
        else if (b.type === "tool_use") tools.set(b.id, items.push({ k: "tool", tool: { id: b.id, name: b.name, input: b.input ?? {} } }) - 1);
      }
    } else if (e.type === "user" && Array.isArray(e.message?.content)) {
      for (const b of e.message.content) {
        const i = b.type === "tool_result" ? tools.get(b.tool_use_id) : undefined;
        if (i !== undefined) items[i] = { k: "tool", tool: { ...(items[i] as { tool: Tool }).tool, result: textOf(b.content), error: !!b.is_error } };
      }
    } else if (e.type === "control_request" && e.request?.subtype === "can_use_tool") {
      asks.set(e.request_id, items.push({ k: "ask", requestId: e.request_id, name: e.request.display_name ?? e.request.tool_name, input: e.request.input ?? {}, description: e.request.description, suggestions: e.request.permission_suggestions }) - 1);
    } else if (e.type === "corral_answer") {
      const i = asks.get(e.request_id);
      if (i !== undefined) items[i] = { ...(items[i] as Ask), answered: true, allowed: e.allow };
    } else if (e.type === "result") {
      partial = "";
      items.push({ k: "done", ms: e.duration_ms, error: e.is_error });
    }
  };
  return {
    add: (lines: string[]) => lines.forEach(one),
    /** Forget half-written words: the whole message is already there. */
    drop: () => { partial = ""; },
    items: (): Item[] => (partial.trim() ? [...items, { k: "text", text: partial }] : [...items]),
  };
}

/**
 * A line is saved before it's sent here, so a history read at the same moment may already have it.
 * Says true for each live line the history has; from the first new one on, everything is new.
 */
export function alreadyIn(history: string[]): (line: string) => boolean {
  let at = -1;
  let done = false;
  return (line) => {
    if (done) return false;
    const i = at < 0 ? history.lastIndexOf(line) : history[at + 1] === line ? at + 1 : -1;
    if (i < 0) { done = true; return false; }
    at = i;
    return true;
  };
}
/** Word-by-word pieces: sent live, never saved. */
export const isPiece = (line: string) => line.includes('"stream_event"');
