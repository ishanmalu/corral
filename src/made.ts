import { invoke } from "@tauri-apps/api/core";
import { api, type Artifact } from "./api";
import { artifactAgent, isPage, linkCommand } from "./links";

const DESIGN = /\b(re)?(design(s|ed)?|mock ?ups?|wireframes?|prototypes?|landing|home ?page|ui|ux|logos?|icons?|themes?|layouts?|screens?|palettes?|typography|style ?guide)\b/i;
/** Pictures of something, and writing about a design, not a design itself. */
const NOT = /\b(design (docs?|documents?|specs?|notes|reviews?|decisions?)|diagrams?|charts?|graphs?|architecture|flow ?charts?|reports?)\b/i;

/** Is this page or artifact a design to work on? Then it belongs in Design studio, not just in a window. */
export function isDesign(title: string, path = ""): boolean {
  const words = (s: string) => s.replace(/([a-z])([A-Z])/g, "$1 $2").replace(/[-_./]+/g, " ");
  const name = path.split("/").pop() ?? "";
  const said = `${words(title)} ${words(name)}`;
  if (NOT.test(said)) return false;
  return /\.svg$/i.test(name) || /(^|\/)(designs?|mock-?ups?|wireframes?|prototypes?)\/[^/]*$/i.test(path) || DESIGN.test(said);
}

/** What Design studio can open of it: a page file, Corral's copy of an artifact, or the file it was published from. */
export const studioFile = (a: Artifact): string | null => (a.file ? a.url : a.kept ? `artifact:${a.kept}/` : a.source ?? null);
/** Does it open in the studio by itself? Artifacts do, unless they need claude.ai to work. Of loose files, only designs. */
export const inStudio = (a: Artifact): boolean => { const f = studioFile(a); return !!f && (a.kept && !a.file ? !a.live : isDesign(a.title, f)); };
/** The same artifact has several addresses: its id is the end of each. */
export const sameArtifact = (a: string, b: string) => { const id = (u: string) => u.split(/[?#]/)[0].replace(/\/+$/, "").split("/").pop(); return id(a) === id(b); };
/** `artifact:<key>/<path>` in two. No path is all its screens. */
export const keptAt = (t: string) => { const [, key = "", path = ""] = /^artifact:([\w-]+)\/?([^#]*)/.exec(t) ?? []; return { key, file: path.replace(/^project\//, "").replace(/^__all$/, "") }; };

/** Opens a page in Design studio, wherever you are in Corral. */
export const STUDIO = "corral-design";
let next: string | null = null;
export function openInStudio(path: string) { next = path; window.dispatchEvent(new Event(STUDIO)); }
export const takeNext = () => { const n = next; next = null; return n; };

/** Opens a page file a chat named: designs in the studio, the rest in a window. */
export async function openPageFile(chatId: string, path: string): Promise<void> {
  const p = await api.pageWhere(chatId, path);
  if (isDesign(p.title, p.path)) openInStudio(p.path); else await api.pageOpen(chatId, path);
}

/** Opens a link from a chat. An artifact opens in the studio when Corral has a copy of it. */
export async function openLink(url: string, account?: { id: string; agent: string }, chatId?: string): Promise<void> {
  if (artifactAgent(url)) {
    const a = (await api.artifacts().catch(() => [])).find((x) => sameArtifact(x.url, url));
    if (a && inStudio(a)) return openInStudio(studioFile(a)!);
    // Live pages open for the account that made them, whichever account this chat runs on.
    if (a) { account = { id: a.profileId, agent: artifactAgent(url)! }; chatId = a.chatId; }
  }
  const [cmd, args] = linkCommand(url, account, chatId);
  await invoke(cmd, args);
}
export { isPage };
