import { expect, test } from "bun:test";
import { parseBudget, parseSlash, slashItems } from "./slash";

test("parses /cmd args", () => {
  expect(parseSlash("/queue run the tests")).toEqual({ name: "queue", args: "run the tests" });
  expect(parseSlash("  /Until fix it until: cargo test ")).toEqual({ name: "until", args: "fix it until: cargo test" });
  expect(parseSlash("/")).toEqual({ name: "", args: "" });
  expect(parseSlash("/move\nWork")).toEqual({ name: "move", args: "Work" });
  expect(parseSlash("queue x")).toBeNull();
  expect(parseSlash("/a/b")).toBeNull();
});

test("lists by prefix, runs with args", () => {
  const user = [{ id: "u", name: "tests", description: "run tests", prompt: "Run $ARGUMENTS", action: null }];
  const got: [string, string][] = [];
  const all = slashItems("/", user, true, (n, a) => got.push([n, a]))!;
  expect(all.some((i) => i.label === "/tests")).toBe(true);
  expect(slashItems("/re", user, true, () => {})!.map((i) => i.label)).toEqual(["/review", "/reviewall", "/report", "/replay"]);
  const one = slashItems("/tests unit only", user, true, (n, a) => got.push([n, a]))!;
  expect(one.length).toBe(1);
  one[0].run(false);
  expect(got.pop()).toEqual(["tests", "unit only"]);
  expect(slashItems("/compact", [], false, () => {})![0].disabled).toBe(true);
  expect(slashItems("hello", [], true, () => {})).toBeNull();
});

test("reads a budget", () => {
  expect(parseBudget("200k")).toEqual({ tokens: 200_000, pct: null });
  expect(parseBudget("1.5m")).toEqual({ tokens: 1_500_000, pct: null });
  expect(parseBudget(" 250,000 ")).toEqual({ tokens: 250_000, pct: null });
  expect(parseBudget("5%")).toEqual({ tokens: null, pct: 5 });
  for (const bad of ["", "0", "0%", "150%", "lots", "5x", "k", "-3k"]) expect(parseBudget(bad)).toBeNull();
});
