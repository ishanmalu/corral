import { expect, test } from "bun:test";
import { draftAfter } from "./termDraft";

test("knows when a terminal has unsent words", () => {
  const after = (...k: string[]) => k.reduce(draftAfter, false);
  expect(after("h", "i")).toBe(true);
  expect(after("h", "i", "\r")).toBe(false);
  expect(after("h", "\x03")).toBe(false);
  expect(after("\x1b[A")).toBe(true);
  expect(after("\x1b[I", "\x1b[C", "\x1b[?1;2c")).toBe(false);
  expect(after("a", "\x1b[D")).toBe(true);
  expect(after("\x1b[200~two\rlines\x1b[201~")).toBe(true);
});
