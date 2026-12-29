/** Words and small sums for the Design studio, kept apart from the screen so they can be tested. */
export type Pick = { provider: string; model: string };
export type Picked = { n: number; selector: string; tag: string; text: string; width: number; height: number; component: string; source: string; styles: string; inner: string; html: string; issues: string[]; backdrop: string; font: string };
export type Issue = { what: string; selector: string; text: string };
export type Skill = { name: string; description: string; design: boolean; path: string };

/** Agents that can answer a design request on the login you already use. */
export const HEADLESS = ["claude", "codex", "copilot"];
export const ACCOUNT = "account:";

/** One line, no control or invisible characters: this gets typed into a terminal, and part of it comes from a web page.
 *  A joined emoji falls apart into its own emoji, which is harmless. */
export const oneLine = (s: string, max = 400) => {
  const t = s.replace(/[\p{Cf}\p{Co}\p{Cn}\p{Cs}]/gu, "").replace(/[\u0000-\u001f\u007f-\u009f\u2028\u2029]+/g, " ").replace(/\s+/g, " ").trim();
  return t.length > max ? t.slice(0, max) + "…" : t;
};

/** What the designer gets to see of the selection. */
export const contextOf = (items: Picked[], notes: Record<string, string>) =>
  items.map((p) => [`Part ${p.n}: ${p.selector} (${p.width}×${p.height}px)`, notes[p.selector] && `The user's note: ${notes[p.selector]}`, p.issues.length && `Problems found: ${p.issues.join("; ")}`, `Styles: ${p.styles}`, p.inner && `Inside:\n${p.inner}`, `HTML: ${p.html}`].filter(Boolean).join("\n")).join("\n\n");

/** The message a chat gets, ready to edit before it's sent. */
export function chatMessage(o: { request: string; items: Picked[]; notes: Record<string, string>; skills: Skill[]; claude: boolean; url: string; design: string | null }) {
  const parts: string[] = [];
  const ask = oneLine(o.request, 2000) || "Improve the design of these parts";
  parts.push(/[.!?…]$/.test(ask) ? ask : ask + ".");
  if (o.design) parts.push(`Build the design I picked, saved in ${oneLine(o.design)}: match its look and layout using this project's own components and styles, don't paste it in as is.`);
  if (o.url) parts.push(`Page: ${oneLine(o.url)}.`);
  for (const p of o.items) {
    const bits = [`(${p.n}) ${oneLine(p.selector, 200)}`, p.source && `in ${oneLine(p.source, 200)}`, p.component && `component ${oneLine(p.component, 120)}`, p.text && `text “${oneLine(p.text, 60)}”`, p.issues.length && `problems: ${oneLine(p.issues.join("; "), 200)}`, notes(o.notes[p.selector])];
    parts.push(bits.filter(Boolean).join(", ") + ".");
  }
  if (o.skills.length) parts.push(o.claude ? `Use the ${o.skills.map((s) => oneLine(s.name, 80)).join(", ")} skill${o.skills.length > 1 ? "s" : ""}.` : `Follow the guidance in ${o.skills.map((s) => oneLine(s.path)).join(" and ")}.`);
  return parts.join(" ");
}
const notes = (n?: string) => (n?.trim() ? `I want: ${oneLine(n, 300)}` : "");

/** Spreads `count` options over the picks, in turns: A B A for two picks and three options. */
export const spread = (picks: Pick[], count: number): Pick[] => (picks.length ? Array.from({ length: Math.min(count, 8) }, (_, i) => picks[i % picks.length]) : []);

/** Puts a part on the page's own background so it looks at home. */
export const frameDoc = (html: string, first?: Picked) =>
  /<html|<body/i.test(html) || !first ? html : `<!doctype html><meta charset="utf-8"><body style="margin:0;padding:24px;background:${first.backdrop.replace(/[^\w(),. ]/g, "") || "#fff"};font-family:${first.font.replace(/[^\w ,'-]/g, "")}">${html}`;

const KINDS: Record<string, string> = { a: "Link", button: "Button", input: "Field", textarea: "Field", select: "Menu", label: "Label", img: "Picture", svg: "Picture", video: "Video", form: "Form", nav: "Navigation", header: "Header", footer: "Footer", ul: "List", ol: "List", li: "List item", table: "Table", p: "Text", span: "Text", h1: "Heading", h2: "Heading", h3: "Heading", h4: "Heading", h5: "Heading", h6: "Heading" };
/** What a selected part is, the way you'd say it, and which component it's in. */
export const partName = (p: { tag: string; component: string }) => ({ kind: KINDS[p.tag] ?? "Section", from: p.component.split(" › ").pop()?.split("/").pop() ?? "" });

/** The box between two points of a picture (0 to 1), kept on it. Null while it's only a click. */
export const cropBox = (a: { x: number; y: number }, b: { x: number; y: number }) => {
  const c = (v: number) => Math.min(1, Math.max(0, v));
  const x = c(Math.min(a.x, b.x)), y = c(Math.min(a.y, b.y)), w = c(Math.max(a.x, b.x)) - x, h = c(Math.max(a.y, b.y)) - y;
  return w > 0.01 && h > 0.01 ? { x, y, w, h } : null;
};

/** How tall a screen of this width usually is. */
export const tallFor = (w: number) => (w >= 1000 ? 800 : w >= 600 ? 1024 : 844);

/** A design on the canvas: as big as it can be seen whole, never bigger than life, with room around it and for its name. */
export const fitIn = (roomW: number, roomH: number, w: number, h: number) => {
  const pad = Math.min(40, roomW * 0.05), name = 26, foot = 24;
  const k = Math.max(0.08, Math.min(1, (roomW - pad * 2) / w, (roomH - name - foot - 14) / h));
  return { k, w: w * k, h: h * k, x: Math.max(0, (roomW - w * k) / 2), y: name + Math.max(8, (roomH - name - h * k) / 2 - 4) };
};

/** A page's address the way you'd say it: no https://, and only the end of a file's path. */
export const whereIs = (url: string) => (url.startsWith("/") ? url.split("/").filter(Boolean).slice(-2).join("/") : url.replace(/^https?:\/\//, "").replace(/\/$/, ""));

/** "ecc:frontend-design-direction" reads as "Frontend design direction". */
export const niceSkill = (name: string) => {
  const t = (name.split(":").pop() ?? name).replace(/[-_]+/g, " ").trim().replace(/\b(ui|ux|css|html|a11y)\b/gi, (w) => (w.toLowerCase() === "a11y" ? "accessibility" : w.toUpperCase()));
  return t ? t[0].toUpperCase() + t.slice(1) : name;
};
