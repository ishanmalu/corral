import { expect, test } from "bun:test";
import { wrapTab } from "./usePage";

test("Tab stays inside a page", () => {
  expect(wrapTab(3, 2, false)).toBe(0);
  expect(wrapTab(3, 0, true)).toBe(2);
  expect(wrapTab(3, 1, false)).toBeUndefined();
  expect(wrapTab(3, -1, false)).toBe(0);
  expect(wrapTab(0, -1, false)).toBeUndefined();
});
