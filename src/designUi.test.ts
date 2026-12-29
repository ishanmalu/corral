import { describe, expect, it } from "bun:test";
import { chatMessage, cropBox, contextOf, frameDoc, oneLine, spread, type Picked, niceSkill, whereIs, fitIn, tallFor, partName } from "./designUi";

const p: Picked = { n: 1, selector: "#hero > button", tag: "button", text: "Buy\nnow", width: 80, height: 20, component: "Hero", source: "/x/Hero.tsx:12", styles: "color: red", inner: "", html: "<button>", issues: ["Small target"], backdrop: "rgb(1, 2, 3)", font: "Inter" };
const base = { request: "Make it calmer", items: [p], notes: { "#hero > button": "bigger" }, skills: [{ name: "taste", description: "", design: true, path: "/s/taste/SKILL.md" }], url: "http://localhost:3000/", design: null };

describe("design studio", () => {
  it("says what a part is, and where it's from", () => {
    expect(partName({ tag: "input", component: "Page › LoginForm" })).toEqual({ kind: "Field", from: "LoginForm" });
    expect(partName({ tag: "div", component: "" })).toEqual({ kind: "Section", from: "" });
  });
  it("never lets a page type keys into a terminal", () => {
    const m = chatMessage({ ...base, claude: true, items: [{ ...p, text: "hi\r\u0003\u001b[A rm", selector: "a\nb" }] });
    expect(/[\u0000-\u001f\u007f-\u009f]/.test(m)).toBe(false);
    expect(oneLine("a\r\n\tb")).toBe("a b");
  });
  it("drops characters you can't see, so the message is what it looks like", () => {
    expect(oneLine("safe\u202e\u200b\ufeff te\u00adxt\u{e0041}\ue000\u{10ffff}")).toBe("safe text");
    expect(oneLine("👩\u200d💻 café ❤️")).toBe("👩💻 café ❤️");
    expect(chatMessage({ ...base, claude: true, skills: [{ ...base.skills[0], name: "taste\u202e\r" }] })).toContain("Use the taste skill.");
  });
  it("names skills for Claude and points other agents at the file", () => {
    expect(chatMessage({ ...base, claude: true })).toContain("Use the taste skill.");
    expect(chatMessage({ ...base, claude: false })).toContain("/s/taste/SKILL.md");
  });
  it("says where the part is and what's wanted", () => {
    const m = chatMessage({ ...base, claude: true, design: "design/a.html" });
    for (const x of ["/x/Hero.tsx:12", "I want: bigger", "Small target", "design/a.html"]) expect(m).toContain(x);
    expect(contextOf([p], base.notes)).toContain("The user's note: bigger");
  });
  it("shares options out in turns", () => {
    const a = { provider: "a", model: "" }, b = { provider: "b", model: "" };
    expect(spread([a, b], 3)).toEqual([a, b, a]);
    expect(spread([], 3)).toEqual([]);
  });
  it("boxes a part of a picture in either direction", () => {
    expect(cropBox({ x: 0.75, y: 0.5 }, { x: 0.25, y: -1 })).toEqual({ x: 0.25, y: 0, w: 0.5, h: 0.5 });
    expect(cropBox({ x: 0.5, y: 0.5 }, { x: 0.5, y: 0.5 })).toBeNull();
  });
  it("keeps page values from breaking out of the frame", () => {
    expect(frameDoc("<b>x</b>", { ...p, backdrop: 'red"><script>' })).not.toContain("<script>");
    expect(frameDoc("<html><p>x", p)).toBe("<html><p>x");
  });
  it("fits a whole screen on the canvas with room around it", () => {
    for (const [W, H, w] of [[950, 640, 1280], [950, 640, 390], [430, 360, 768], [2200, 1400, 390]]) {
      const h = tallFor(w), f = fitIn(W, H, w, h);
      expect(f.k).toBeLessThanOrEqual(1);
      expect(f.x).toBeGreaterThan(0); expect(f.x + f.w).toBeLessThan(W);
      expect(f.y).toBeGreaterThanOrEqual(26); expect(f.y + f.h).toBeLessThan(H);
      expect(Math.abs(f.w / f.h - w / h)).toBeLessThan(0.001);
    }
  });
  it("says addresses and skills in plain words", () => {
    expect(whereIs("http://localhost:3000/")).toBe("localhost:3000");
    expect(whereIs("/Users/x/site/index.html")).toBe("site/index.html");
    expect(niceSkill("ecc:frontend-a11y")).toBe("Frontend accessibility");
    expect(niceSkill("ui-ux")).toBe("UI UX");
  });
});
