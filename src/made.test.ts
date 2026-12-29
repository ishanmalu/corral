import { describe, expect, it } from "bun:test";
import { inStudio, isDesign, keptAt, sameArtifact, studioFile } from "./made";

describe("isDesign", () => {
  it("knows a design by its name, folder or kind", () => {
    for (const [t, p] of [["Landing page options", ""], ["checkout-redesign", ""], ["Login", "/x/mockups/login.html"], ["a.html", "/x/design/a.html"], ["logo.svg", "/x/logo.svg"], ["Shop", "/x/HomePage.html"], ["UI kit", ""], ["login_screen", ""]]) expect(isDesign(t, p)).toBe(true);
  });
  it("leaves reports, plans and diagrams in a window", () => {
    for (const [t, p] of [["Sales report", "/x/docs/report.html"], ["Launch plan", ""], ["System design doc", ""], ["architecture", "/x/architecture.svg"], ["Building the quarterly guide", ""], ["a", "/x/designs/old/data/a.html"], ["Chart of icons", ""]]) expect(isDesign(t, p)).toBe(false);
  });
  it("opens files, and artifacts whose file is still here", () => {
    const a = { url: "https://claude.ai/artifact/12345678", title: "", chatId: "", profileId: "", chat: "" };
    expect(studioFile(a)).toBe(null);
    expect(studioFile({ ...a, kept: "K1234567", source: "/x/a.html" })).toBe("artifact:K1234567/");
    expect(inStudio({ ...a, title: "Sales report", kept: "K1234567" })).toBe(true);
    expect(inStudio({ ...a, title: "Landing page", kept: "K1234567", live: true })).toBe(false);
    expect(inStudio({ ...a, title: "Sales report", url: "/x/r.html", file: true })).toBe(false);
    expect(keptAt("artifact:K_1-x/project/Main.dc.html#x")).toEqual({ key: "K_1-x", file: "Main.dc.html" });
    expect(keptAt("artifact:K_1-x/project/__all")).toEqual({ key: "K_1-x", file: "" });
    expect(sameArtifact("https://claude.ai/code/artifact/ABC12345?x=1", "https://claude.ai/artifact/ABC12345/")).toBe(true);
    expect(sameArtifact("https://claude.ai/artifact/ABC12345", "https://claude.ai/artifact/ABC99999")).toBe(false);
    expect(studioFile({ ...a, source: "/x/a.html" })).toBe("/x/a.html");
    expect(studioFile({ ...a, url: "/x/b.html", file: true })).toBe("/x/b.html");
  });
});
