import { describe, expect, it } from "bun:test";
import { isArtifact, linkCommand, parseLinks } from "./links";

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

describe("linkCommand", () => {
  const art = "https://claude.ai/artifact/12TkeJthWeLVRx5GMFHJwn";
  it("sends artifacts to Corral's window for a Claude chat, else to the browser", () => {
    expect(linkCommand(art, "p1")).toEqual(["artifact_open", { url: art, profileId: "p1" }]);
    expect(linkCommand(art)[0]).toBe("open_external");
    expect(linkCommand("http://localhost:5173/x", "p1")).toEqual(["open_external", { url: "http://localhost:5173/x" }]);
    expect(linkCommand("http://0.0.0.0:3000/")[1].url).toBe("http://localhost:3000/");
    expect(linkCommand("https://example.com", "p1")[0]).toBe("open_external");
  });
  it("only accepts Claude's own site", () => {
    expect(isArtifact("https://claude.ai/code/artifact/11111111-2222")).toBe(true);
    expect(isArtifact("https://claude.ai/public/artifacts/abc")).toBe(true);
    for (const u of ["https://claude.ai.evil.com/artifact/abc", "http://claude.ai/artifact/abc", "https://claude.ai@evil.com/artifact/abc", "https://claude.ai/chat/abc"]) expect(isArtifact(u)).toBe(false);
  });
});
