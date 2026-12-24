import { beforeEach, expect, test } from "bun:test";

const store = new Map<string, string>();
(globalThis as any).localStorage = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v), removeItem: (k: string) => void store.delete(k) };
(globalThis as any).window ??= globalThis;
(globalThis as any).self ??= globalThis;
const { loadPrefs, topSet, TOP_SETS, DEFAULT_PREFS } = await import("./prefs");
const save = (o: object) => store.set("corral.prefs", JSON.stringify(o));
beforeEach(() => store.clear());

test("a new install starts with the simple top bar", () => {
  expect(topSet(loadPrefs())).toBe("simple");
});

test("an older save moves to the simple bar and keeps what was hidden", () => {
  save({ v: 2, theme: "mocha", topHide: ["rings"] });
  const p = loadPrefs();
  expect(p.theme).toBe("mocha");
  expect(p.topHide).toContain("rings");
  expect(p.topHide).toContain("auto");
  expect(p.v).toBe(DEFAULT_PREFS.v);
});

test("choosing Everything is not undone on the next start", () => {
  save({ ...DEFAULT_PREFS, ...TOP_SETS.find((s) => s.id === "all")!.p });
  expect(topSet(loadPrefs())).toBe("all");
});

test("a broken save falls back instead of breaking the layout", () => {
  save({ v: 3, topHide: "x", homeHide: [1, "web"], sideTools: "huge", statusLine: "yes" });
  const p = loadPrefs();
  expect(topSet(p)).toBe("simple");
  expect(p.homeHide).toEqual(["web"]);
  expect(p.sideTools).toBe("list");
  expect(p.statusLine).toBe(false);
});
