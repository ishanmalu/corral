import { describe, expect, it, test } from "bun:test";
import { draftAfter, isFocusReport, isReport, optionSign, promptAt, promptText } from "./termDraft";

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

describe("isReport", () => {
  it("knows what the terminal sends by itself from what you type", () => {
    for (const r of ["\x1b[I", "\x1b[O", "\x1b[<35;10;4M", "\x1b[<0;10;4m", "\x1b[24;80R", "\x1b[?1;2c", "\x1b[0n", "\x1b]11;rgb:0000/0000/0000\x07", "\x1bP>|xterm\x1b\\"]) expect(isReport(r)).toBe(true);
    for (const k of ["a", "\r", "\x7f", "\x1b", "\x1b[A", "\x1b[1;5C", "\x1b[3~", "\x1b[Z", "\x1b[13;2u", "\x1b[200~pasted\x1b[201~", "y"]) expect(isReport(k)).toBe(false);
  });
});

describe("select all", () => {
  const line = "─".repeat(60), no = () => false;
  it("finds what you typed in Claude's box, over several rows", () => {
    const rows = ["● Done", "> not this", line, "❯ first words that are long enough to wrap around the edge", "  here", "  second line", line, "  auto mode on"];
    const p = promptAt(rows, no, 7)!;
    expect(p).toEqual({ row: 3, col: 2, last: 5, box: true });
    expect(promptText(rows, p, 60)).toBe("first words that are long enough to wrap around the edge here\nsecond line");
  });
  it("finds it in Codex and in a shell", () => {
    expect(promptAt(["› fix it", "  and test", "", "  model"], no, 0)).toEqual({ row: 0, col: 2, last: 1, box: true });
    const rows = ["me@mac app % echo one two thr", "ee", ""], p = promptAt(rows, (i) => i === 1, 1)!;
    expect(p).toEqual({ row: 0, col: 13, last: 1, box: false });
    expect(promptText(rows, p, 29)).toBe("echo one two three");
  });
  it("leaves a choice list and plain output alone", () => {
    expect(promptAt(["Proceed?", "❯ 1. Yes", "  2. No"], no, 2)).toBeNull();
    expect(promptAt(["Proceed?", "› 1. Yes", "  2. No"], no, 2)).toBeNull();
  });
});

test("⌥ types signs, and stays a command key for the rest", () => {
  const alt = (key: string, more = {}) => optionSign({ key, altKey: true, ctrlKey: false, metaKey: false, ...more });
  for (const k of ["@", "$", "[", "]", "{", "}", "|", "\\", "~", "#"]) expect(alt(k)).toBe(true);
  for (const k of ["b", "2", "™", "Dead", "Enter", "ArrowLeft", "\u00a0", " "]) expect(alt(k)).toBe(false);
  expect(alt("@", { ctrlKey: true })).toBe(false);
  expect(alt("@", { altKey: false })).toBe(false);
});

describe("isFocusReport", () => {
  it("holds back only the window's focus, never keys or other answers", () => {
    for (const r of ["\x1b[I", "\x1b[O"]) expect(isFocusReport(r)).toBe(true);
    for (const k of ["I", "O", "\x1b", "\x1b[A", "\x1b[24;80R", "\x1b[200~\x1b[I\x1b[201~"]) expect(isFocusReport(k)).toBe(false);
  });
});
