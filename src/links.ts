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

/** A Claude artifact link: opens in Corral, signed in as the chat's account. */
export const isArtifact = (url: string) =>
  /^https:\/\/(?:www\.)?claude\.ai\/(?:artifact|artifacts|code\/artifacts?|public\/artifacts)\/[\w-]+/.test(url) || /^https:\/\/claude\.site\/(?:public\/)?artifacts\/[\w-]+/.test(url);
export const isLocal = (url: string) => /^https?:\/\/(localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1\])(:\d+)?(\/|$)/.test(url);
/** Whose site an artifact link is on. ChatGPT's shared canvases and answers open as a Codex account. */
export const artifactAgent = (url: string): "claude" | "codex" | null =>
  isArtifact(url) ? "claude" : /^https:\/\/chatgpt\.com\/(?:canvas\/shared|share|s|codex)\/[\w-]+/.test(url) ? "codex" : null;
/** A page or picture file an agent made. It opens in its own window; with a line number it's code, for your editor. */
export const isPage = (path: string, line?: number) => !line && /\.(html?|svg)$/i.test(path);
/** Which command opens a link from a chat: your default browser, localhost too. Artifacts open as the chat's account; without one that fits they go to the browser. */
export function linkCommand(url: string, account?: { id: string; agent: string }, chatId?: string): [string, Record<string, string>] {
  if (account && artifactAgent(url) === account.agent) return ["artifact_open", { url, profileId: account.id, ...(chatId ? { chatId } : {}) }];
  // Dev servers often print 0.0.0.0, which not every browser opens.
  return ["open_external", { url: isLocal(url) ? url.replace("//0.0.0.0", "//localhost") : url }];
}
