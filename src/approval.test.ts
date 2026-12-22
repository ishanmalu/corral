import { expect, test } from "bun:test";
import { askText, blank } from "./approval";

test("blank details are never something to allow", () => {
  for (const x of ["", "  ", "\n", "null", " NULL ", "undefined", "{}", "[ ]", null, undefined, 3]) expect(blank(x)).toBe(true);
  for (const x of ["ls", "null.txt", "rm null"]) expect(blank(x)).toBe(false);
  for (const x of [null, undefined, {}, { command: "" }, { command: " ", file_path: null }, { command: "null" }]) expect(askText(x)).toBe("");
});

test("says what a tool call does", () => {
  expect(askText({ command: "ls" })).toBe("ls");
  expect(askText({}, "Opens a page")).toBe("Opens a page");
  expect(askText({ server: "x", n: 2 })).toBe('{"server":"x","n":2}');
});
