import { describe, expect, it } from "bun:test";
import { ACTIONS, clash, commandOf, keyFor, prettyShortcut, shortcutOf, type Keys } from "./keys";

const none: Keys = { keys: {}, off: [] };
const press = (key: string, code: string, mods = "m") => ({ key, code, metaKey: mods.includes("m"), ctrlKey: mods.includes("c"), altKey: mods.includes("a"), shiftKey: mods.includes("s") });

describe("shortcuts", () => {
  it("the standard ones don't clash with each other or with macOS", () => {
    for (const a of ACTIONS) expect([a.id, clash(a.id, a.key, none)]).toEqual([a.id, null]);
  });
  it("finds the command for a press, and only with exactly those keys", () => {
    expect(commandOf(press("n", "KeyN"), none)).toBe("new");
    expect(commandOf(press("3", "Digit3"), none)).toBe("go:3");
    expect(commandOf(press("0", "Digit0"), none)).toBe("home");
    expect(commandOf(press(",", "Comma", "ms"), none)).toBe("customize");
    expect(commandOf(press("W", "KeyW", "ms"), none)).toBe("close");
    expect(commandOf(press("N", "KeyN", "ms"), none)).toBeNull();
    expect(commandOf(press("n", "KeyN", ""), none)).toBeNull();
  });
  it("follows changes, cleared keys and pages turned off", () => {
    const k: Keys = { keys: { new: "Cmd+Alt+N", jump: "", go: "Cmd+Ctrl+1" }, off: ["brain"] };
    expect(commandOf(press("˜", "KeyN", "ma"), k)).toBe("new");
    expect(commandOf(press("n", "KeyN"), k)).toBeNull();
    expect(commandOf(press("k", "KeyK"), k)).toBeNull();
    expect(commandOf(press("4", "Digit4", "mc"), k)).toBe("go:4");
    expect(commandOf(press("b", "KeyB"), k)).toBeNull();
    expect(keyFor("brain", k)).toBe("");
  });
  it("refuses keys that are taken or would block typing", () => {
    expect(clash("new", "Cmd+C", none)).toContain("Copy");
    expect(clash("new", "Cmd+K", none)).toContain("Search and commands");
    expect(clash("new", "Cmd+5", none)).toContain("Open chat 1 to 9");
    expect(clash("new", "Alt+N", none)).toContain("⌘");
    expect(clash("new", "Cmd+Enter", none)).toContain("letter");
    expect(clash("new", "Cmd+Shift+Space", none, "Cmd+Shift+Space")).toContain("quick chat");
    expect(clash("quick", "Cmd+K", none)).toContain("Search and commands");
    expect(clash("quick", "Shift+K", none)).not.toBeNull();
    expect(clash("quick", "Ctrl+Alt+Space", none)).toBeNull();
  });
  it("reads letters by layout inside Corral and by position system-wide", () => {
    expect(shortcutOf(press("w", "KeyZ"), true)).toBe("Cmd+W");
    expect(shortcutOf(press("w", "KeyZ"))).toBe("Cmd+Z");
    expect(prettyShortcut("Cmd+Shift+Comma")).toBe("⌘⇧,");
  });
});
