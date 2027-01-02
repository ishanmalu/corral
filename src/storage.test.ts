import { expect, test } from "bun:test";
import { byProject, included, isOld, sizeText, toClear, total, type StorageItem } from "./storage";

const item = (path: string, bytes: number, more: Partial<StorageItem> = {}): StorageItem =>
  ({ path, bytes, kind: "build", project: "/a", name: path, lastUsed: 0, locked: null, inside: null, ...more });
const tree = item("/w", 10e9, { kind: "worktree" });
const inTree = item("/w/target", 8e9, { inside: "/w" });
const main = item("/a/target", 3e9);
const locked = item("/b/target", 20e9, { project: "/b", locked: "In use" });
const all = [main, inTree, tree, locked];

test("a build folder counts once when its worktree counts too", () => {
  expect(total(all)).toBe(33e9);
  expect(total([inTree, main])).toBe(11e9);
  // A worktree in a worktree too, but not a neighbour whose name starts the same.
  expect(total([tree, item("/w/more", 1e9, { kind: "worktree" }), item("/w2", 2e9, { kind: "worktree" })])).toBe(12e9);
});

test("a picked worktree covers its build folders, and locked items never go", () => {
  const picked = new Set(all.map((i) => i.path));
  expect(included(inTree, picked)).toBe(true);
  expect(toClear(all, picked)).toEqual([main, tree]);
  expect(toClear(all, new Set(["/w/target"]))).toEqual([inTree]);
});

test("projects and their items come largest first", () => {
  expect(byProject(all).map((g) => [g.project, g.bytes, g.items.map((i) => i.path)])).toEqual([
    ["/b", 20e9, ["/b/target"]],
    ["/a", 13e9, ["/w", "/w/target", "/a/target"]],
  ]);
});

test("old means 30 days without a change, and a known age", () => {
  const now = 1_800_000_000_000;
  const old = (days: number) => isOld(item("/x", 1, { lastUsed: now / 1000 - days * 86400 }), now);
  expect([old(30), old(29.9), old(-1), isOld(item("/x", 1), now)]).toEqual([true, false, false, false]);
});

test("sizes read like Finder", () => {
  expect([15.5e9, 999.9e6, 420.4e6, 12, 0].map(sizeText)).toEqual(["15.5 GB", "1.0 GB", "420 MB", "under 1 MB", "0 MB"]);
});
