import { expect, test } from "bun:test";
import { alreadyIn, isPiece, reader } from "./stream";

const j = (x: unknown) => JSON.stringify(x);
const delta = (text: string) => j({ type: "stream_event", event: { type: "content_block_delta", delta: { type: "text_delta", text } } });
const said = (text: string) => j({ type: "assistant", message: { content: [{ type: "text", text }] } });

test("reads line by line, the same as all at once", () => {
  const lines = [j({ type: "corral_user", text: "hi" }), delta("He"), delta("llo"), said("Hello"), j({ type: "assistant", message: { content: [{ type: "tool_use", id: "t", name: "Bash", input: { command: "ls" } }] } }),
    j({ type: "control_request", request_id: "r", request: { subtype: "can_use_tool", tool_name: "Bash", input: {} } }), j({ type: "corral_answer", request_id: "r", allow: true }),
    j({ type: "user", message: { content: [{ type: "tool_result", tool_use_id: "t", content: "a.txt" }] } }), "not json", j({ type: "result", duration_ms: 5 })];
  const a = reader(), b = reader();
  a.add(lines);
  for (const l of lines) b.add([l]);
  expect(a.items()).toEqual(b.items());
  expect(a.items().map((i) => i.k)).toEqual(["you", "text", "tool", "ask", "done"]);
  expect(a.items()[2]).toMatchObject({ tool: { result: "a.txt" } });
  expect(a.items()[3]).toMatchObject({ answered: true, allowed: true });
});

test("shows words as they come, and a changed tool is a new object", () => {
  const r = reader();
  r.add([delta("He"), delta("y")]);
  expect(r.items()).toEqual([{ k: "text", text: "Hey" }]);
  r.add([said("Hey you")]);
  expect(r.items()).toEqual([{ k: "text", text: "Hey you" }]);
  const same = r.items()[0];
  r.add([j({ type: "result" })]);
  expect(r.items()[0]).toBe(same);
});

test("nothing is shown twice or lost while the history loads", () => {
  const [a, b, c, d] = ["a", "b", "c", "d"].map(said);
  const fresh = (h: string[], live: string[]) => { const had = alreadyIn(h); return live.filter((l) => !had(l)); };
  expect(fresh([a, b, c], [b, c, d])).toEqual([d]);
  expect(fresh([a, b, c, d], [b, c])).toEqual([]); // d is still on its way
  expect(fresh([a], [b, c])).toEqual([b, c]);
  expect(fresh([], [a])).toEqual([a]);
  expect(fresh([a, b], [b, a])).toEqual([a]);
  expect(isPiece(delta("x"))).toBe(true);
  expect(isPiece(a)).toBe(false);
});
