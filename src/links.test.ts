import { describe, expect, it } from "bun:test";
import { parseLinks } from "./links";

describe("parseLinks", () => {
  it("finds paths with lines, columns and web links", () => {
    const l = parseLinks("Edited src/App.tsx:42:7 and ./lib/x.rs, see https://example.com/a.");
    expect(l.map((x) => x.path ?? x.url)).toEqual(["src/App.tsx", "./lib/x.rs", "https://example.com/a"]);
    expect(l[0]).toMatchObject({ line: 42, col: 7 });
  });
  it("leaves plain words and version numbers alone", () => {
    expect(parseLinks("Updated to version 1.2.3 in package.json today")).toEqual([]);
  });
  it("accepts a bare file name only with a line number", () => {
    expect(parseLinks("main.rs:10").map((x) => x.path)).toEqual(["main.rs"]);
  });
});
