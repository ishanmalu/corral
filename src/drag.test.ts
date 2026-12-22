import { expect, test } from "bun:test";
import { moveTo } from "./drag";

test("a dragged row takes the place of the one it's dropped on", () => {
  expect(moveTo(["a", "b", "c"], "c", "a")).toEqual(["c", "a", "b"]);
  expect(moveTo(["a", "b", "c"], "a", "c")).toEqual(["b", "c", "a"]);
  expect(moveTo(["a", "b"], "a", "a")).toEqual(["a", "b"]);
  expect(moveTo(["a", "b"], "x", "a")).toEqual(["a", "b"]);
  expect(moveTo(["a", "b"], "a", "x")).toEqual(["a", "b"]);
});
