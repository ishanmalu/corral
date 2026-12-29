import { describe, expect, it } from "bun:test";
import { artifactAgent, isArtifact, isPage, linkCommand, parseLinks } from "./links";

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
  const p1 = { id: "p1", agent: "claude" };
  it("sends artifacts to Corral's window for a Claude chat, else to the browser", () => {
    expect(linkCommand(art, p1)).toEqual(["artifact_open", { url: art, profileId: "p1" }]);
    expect(linkCommand(art, p1, "c1")[1].chatId).toBe("c1");
    expect(linkCommand(art, { id: "p2", agent: "codex" })[0]).toBe("open_external");
    expect(linkCommand(art)[0]).toBe("open_external");
    expect(linkCommand("http://localhost:5173/x", p1)).toEqual(["open_external", { url: "http://localhost:5173/x" }]);
    expect(linkCommand("http://0.0.0.0:3000/")[1].url).toBe("http://localhost:3000/");
    expect(linkCommand("https://example.com", p1)[0]).toBe("open_external");
  });
  it("opens shared ChatGPT pages as a Codex account", () => {
    const u = "https://chatgpt.com/canvas/shared/abc123";
    expect(linkCommand(u, { id: "p2", agent: "codex" }, "c2")).toEqual(["artifact_open", { url: u, profileId: "p2", chatId: "c2" }]);
    expect(linkCommand(u, p1)[0]).toBe("open_external");
    for (const x of ["https://chatgpt.com/", "https://chatgpt.com/c/1", "https://chatgpt.com.evil.com/share/1", "http://chatgpt.com/share/1"]) expect(artifactAgent(x)).toBe(null);
  });
  it("opens page files in a window, code lines in the editor", () => {
    expect(isPage("docs/report.html")).toBe(true);
    expect(isPage("logo.SVG")).toBe(true);
    expect(isPage("docs/report.html", 12)).toBe(false);
    expect(isPage("src/App.tsx")).toBe(false);
  });
  it("only accepts Claude's own site", () => {
    expect(isArtifact("https://claude.ai/code/artifact/11111111-2222")).toBe(true);
    expect(isArtifact("https://claude.ai/public/artifacts/abc")).toBe(true);
    for (const u of ["https://claude.ai.evil.com/artifact/abc", "http://claude.ai/artifact/abc", "https://claude.ai@evil.com/artifact/abc", "https://claude.ai/chat/abc"]) expect(isArtifact(u)).toBe(false);
  });
});
