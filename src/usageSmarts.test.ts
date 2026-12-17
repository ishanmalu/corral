import { describe, expect, it } from "bun:test";
import { cacheWindowMs, forecastTray, soonest, turnDelta } from "./usageSmarts";
import type { Profile } from "./api";

const prof = (id: string, name: string, extra: Partial<Profile> = {}): Profile =>
  ({ id, name, group: "", agent: "claude", color: "", configDir: null, allowedFolders: [], createdAt: 0, provider: null, url: null, host: null, remoteCommand: null, order: 0, ...extra }) as Profile;
const t = (input: number, output: number) => ({ input, output, cacheWrite: 0, cacheRead: 0 });

describe("turnDelta", () => {
  it("needs a baseline", () => expect(turnDelta(undefined, [["opus", t(1, 1)]])).toBeNull());
  it("is the growth since the last reading, per model", () => {
    const d = turnDelta([["opus", t(100, 50)]], [["opus", t(150, 80)], ["haiku", t(10, 0)]]);
    expect(d).toEqual([["opus", t(50, 30)], ["haiku", t(10, 0)]]);
  });
  it("is null when nothing changed", () => expect(turnDelta([["opus", t(1, 1)]], [["opus", t(1, 1)]])).toBeNull());
});

describe("forecasts in the menu bar", () => {
  const now = Date.now();
  const ps = [prof("a", "Work"), prof("b", "Home")];
  const f = { a: { session: null, weekly: null, first: now + 2 * 3600_000, switchTo: null }, b: { session: null, weekly: null, first: now + 3600_000, switchTo: null } };
  it("picks the account that runs out first", () => expect(soonest(ps, f, now)?.p.name).toBe("Home"));
  it("ignores far-off run-outs", () => expect(soonest(ps, { a: { ...f.a, first: now + 9 * 3600_000 } }, now)).toBeNull());
  it("adds a note to the title", () => {
    expect(forecastTray("42%", ps, f)).toMatch(/^42% ↓\d/);
    expect(forecastTray("42%", ps, f, false)).toBe("42%");
    expect(forecastTray("42%", ps, {})).toBe("42%");
  });
});

it("cache window: an hour on Claude subscriptions, 5 minutes otherwise", () => {
  expect(cacheWindowMs(prof("a", "x"))).toBe(3600_000);
  expect(cacheWindowMs(prof("a", "x", { agent: "codex" } as Partial<Profile>))).toBe(300_000);
});
