import { describe, expect, test } from "bun:test";
import { byProject, doing, short, since, type Activity } from "./brainLive";

const now = 1_000_000_000;
const act = (x: Partial<Activity>): Activity => ({ chatId: "c", title: "t", project: "/u/me/shop", cwd: "/u/me/shop", state: "working", since: now - 1000, tool: "Edit", action: "/u/me/shop/src/cart.ts", file: "/u/me/shop/src/cart.ts", toolAt: now - 1500, reports: true, recent: [], changed: [], ...x });

describe("what a chat is doing", () => {
  test("names the file from its project", () => {
    expect(doing(act({}), now)).toMatchObject({ verb: "Editing", what: "src/cart.ts", file: "/u/me/shop/src/cart.ts" });
    expect(short("/u/me/shopping/a.ts", act({}), "/u/me")).toBe("~/shopping/a.ts");
  });
  test("a running command, and nothing once it's done", () => {
    // Allowed by you long after it was asked for: it still runs.
    expect(doing(act({ tool: "Bash", action: "bun test", file: null, toolAt: now - 90_000, since: now - 2000 }), now)).toMatchObject({ verb: "Running", what: "bun test", at: now - 90_000 });
    expect(doing(act({ tool: "", action: "", file: null }), now)).toMatchObject({ verb: "Thinking", what: "", at: 0 });
    expect(doing(act({ state: "idle", tool: "" }), now)).toMatchObject({ verb: "Idle", what: "", on: false });
    expect(doing(act({ state: "waiting", tool: "Bash", action: "git push", file: null }), now)).toMatchObject({ verb: "Needs you:", what: "git push" });
    expect(doing(act({ state: "waiting", tool: "", action: "", file: null }), now).verb).toBe("Needs you");
  });
  test("agents that don't report tools: only what git knows", () => {
    const a = act({ tool: "", action: "", file: null, toolAt: 0, reports: false, changed: [{ path: "a.rs", status: "M", added: 1, deleted: 0, at: now - 3000 }] });
    expect(doing(a, now)).toMatchObject({ verb: "Working · last saved in this folder:", what: "a.rs" });
    expect(doing(a, now + 60_000)).toMatchObject({ verb: "Working", what: "" });
  });
  test("projects: the one that needs you first", () => {
    const l = byProject([act({ project: "/a/", state: "idle" }), act({ project: "/b" }), act({ project: "/a", chatId: "d", state: "waiting" }), act({ project: "~" })]);
    expect(l.map((p) => p.name)).toEqual(["a", "~", "b"]);
    expect(l[0].acts.map((a) => a.state)).toEqual(["waiting", "idle"]);
    expect(since(now - 125_000, now)).toBe("2m");
  });
});
