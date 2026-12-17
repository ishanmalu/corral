// Finds file paths (src/App.tsx:42:7) and web links in chat output.
/** Paths need a slash or a :line so plain words never become links. */
export const LINK_RE = /(https?:\/\/[^\s"'<>()]+[^\s"'<>().,;:])|((?:~\/|\.{1,2}\/|\/)?[\w@.+-]+(?:\/[\w@.+-]+)*\.[A-Za-z0-9]{1,10}(?::(\d+)(?::(\d+))?)?|(?:~\/|\.{1,2}\/|\/)?[\w@.+-]+(?:\/[\w@.+-]+)+)/g;
export function parseLinks(text: string): { start: number; end: number; path?: string; line?: number; col?: number; url?: string }[] {
  const out: { start: number; end: number; path?: string; line?: number; col?: number; url?: string }[] = [];
  for (const m of text.matchAll(LINK_RE)) {
    const start = m.index ?? 0;
    if (m[1]) { out.push({ start, end: start + m[1].length, url: m[1] }); continue; }
    const whole = m[2];
    const path = whole.replace(/:\d+(?::\d+)?$/, "");
    if (!path.includes("/") && !m[3]) continue;
    if (/^\d+(\.\d+)+$/.test(path)) continue; // version numbers
    out.push({ start, end: start + whole.length, path, line: m[3] ? +m[3] : undefined, col: m[4] ? +m[4] : undefined });
  }
  return out;
}
