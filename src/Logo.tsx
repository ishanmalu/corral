import type { Profile } from "./api";

// Original 9×9 pixel marks that nod to each brand's shape and colour.
// "#" = filled pixel. Rendered as crisp SVG squares at any size.
const GRIDS: Record<string, string[]> = {
  // Claude Code's little pixel character (the one on its welcome screen).
  claude: [
    "...........",
    "..#######..",
    "..#.###.#..",
    "###########",
    "###########",
    "..#######..",
    "..#.#.#.#..",
    "..#.#.#.#..",
    "...........",
  ],
  openai: ["..#####..", ".##...##.", "##..#..##", "#..###..#", "#.##.##.#", "#..###..#", "##..#..##", ".##...##.", "..#####.."],
  gemini: ["....#....", "....#....", "...###...", "..#####..", "#########", "..#####..", "...###...", "....#....", "....#...."],
  openrouter: [".........", ".#...#...", "..#...#..", "...#...#.", "....#...#", "...#...#.", "..#...#..", ".#...#...", "........."],
  ollama: ["..#...#..", "..#...#..", ".#######.", "##.###.##", "#########", "####.####", ".#######.", ".#######.", "..##.##.."],
  kimi: [".##...##.", ".##..##..", ".##.##...", ".####....", ".###.....", ".####....", ".##.##...", ".##..##..", ".##...##."],
  copilot: [".........", "..#####..", ".#######.", "##.###.##", "##.###.##", "#########", "#.#####.#", "#.......#", ".#######."],
  cursor: ["#........", "##.......", "###......", "####.....", "#####....", "######...", "###......", "#.##.....", "...##...."],
  grok: ["#.......#", ".#.....#.", "..#...#..", "...#.#...", "....#....", "...#.#...", "..#...#..", ".#.....#.", "#.......#"],
  opencode: ["#########", "#.......#", "#.#####.#", "#.#...#.#", "#.#...#.#", "#.#...#.#", "#.#####.#", "#.......#", "#########"],
  qwen: ["....#....", "...###...", "..##.##..", ".##...##.", "##.....##", ".##...##.", "..##.##..", "...###...", "....#...."],
  amp: [".....##..", "....##...", "...##....", "..######.", "....##...", "...##....", "..##.....", ".##......", ".#......."],
  droid: ["...#.#...", "..#####..", ".#######.", ".##.#.##.", ".#######.", ".#.###.#.", ".#######.", "..#...#..", "..#...#.."],
  goose: ["..#####..", ".##...##.", "##.......", "##.......", "##..####.", "##....##.", ".##...##.", "..#####..", "........."],
  crush: [".........", ".##...##.", "####.####", "#########", "#########", ".#######.", "..#####..", "...###...", "....#...."],
  aider: ["....#....", "...###...", "...#.#...", "..##.##..", "..#...#..", ".##...##.", ".#######.", "##.....##", "#.......#"],
  deepseek: [".........", ".........", ".......#.", ".#####.##", "#########", "#.#######", "#########", ".#######.", "...#.#..."],
  perplexity: ["#...#...#", ".#..#..#.", "..#####..", "###.#.###", "..#.#.#..", "..#####..", ".#..#..#.", "#...#...#", "........."],
  mistral: ["#.......#", "##.....##", "###...###", "#.##.##.#", "#..###..#", "#...#...#", "#.......#", "#.......#", "#.......#"],
  web: ["..#####..", ".#..#..#.", "#..###..#", "#########", "#..###..#", "#########", "#..###..#", ".#..#..#.", "..#####.."],
  anthropic: ["....#....", ".#..#..#.", "..#.#.#..", "...###...", "#########", "...###...", "..#.#.#..", ".#..#..#.", "....#...."],
  groq: ["..#####..", ".##...##.", "##.......", "##..####.", "##....##.", ".##...##.", "..######.", "......##.", "..#####.."],
  meta: [".........", ".........", ".##...##.", "#..#.#..#", "#...#...#", "#..#.#..#", ".##...##.", ".........", "........."],
  lmstudio: ["#######..", ".........", "..#######", ".........", "#####....", ".........", "...######", ".........", "######..."],
  shell: [".........", "#........", ".#.......", "..#......", ".#.......", "#........", ".........", "...#####.", "........."],
};

export const LOGO_COLOR: Record<string, string> = {
  claude: "#d97757",
  openai: "#10a37f",
  gemini: "#4f8df9",
  openrouter: "#7b7ff7",
  ollama: "#e7e7ea",
  kimi: "#9aa7ff",
  copilot: "#a371f7",
  cursor: "#e7e7ea",
  grok: "#e7e7ea",
  opencode: "#cfcfd4",
  qwen: "#7c5cff",
  amp: "#f2b56b",
  droid: "#f08a5d",
  goose: "#d9d36c",
  crush: "#e07a9a",
  aider: "#5fd4a0",
  deepseek: "#4d6bfe",
  perplexity: "#20b8cd",
  mistral: "#fa7a35",
  web: "#6cc7d9",
  shell: "#8a8a92",
  anthropic: "#d97757",
  groq: "#f55036",
  meta: "#0866ff",
  lmstudio: "#a78bfa",
};

/** Which mark an agent id / provider / site id uses. */
const ALIAS: Record<string, string> = { codex: "openai", chatgpt: "openai", chat: "openrouter", custom: "web", google: "gemini", llama: "meta" };

export const logoKey = (id: string) => {
  const k = ALIAS[id] ?? id;
  return GRIDS[k] ? k : "web";
};

/** The mark for an account: agent, or its provider/site for model and web chats. */
export function logoFor(p: Pick<Profile, "agent" | "provider">): string {
  if (p.agent === "chat") return logoKey(p.provider ?? "openrouter");
  if (p.agent === "web") return logoKey(p.provider ?? "web");
  return logoKey(p.agent);
}

export function PixelLogo({ id, size = 14, color, title }: { id: string; size?: number; color?: string; title?: string }) {
  const key = logoKey(id);
  const grid = GRIDS[key];
  const fill = color ?? LOGO_COLOR[key] ?? "#8a8a92";
  // Grids are usually 9×9; wider ones (the Claude character) are centred in a square.
  const w = Math.max(...grid.map((r) => r.length));
  const side = Math.max(w, grid.length);
  const ox = (side - w) / 2;
  const oy = (side - grid.length) / 2;
  const rects: JSX.Element[] = [];
  grid.forEach((row, y) =>
    [...row].forEach((ch, x) => {
      if (ch === "#") rects.push(<rect key={`${x}-${y}`} x={x + ox} y={y + oy} width={1.02} height={1.02} />);
    }),
  );
  return (
    <svg className="plogo" width={size} height={size} viewBox={`0 0 ${side} ${side}`} fill={fill} shapeRendering="crispEdges" role="img" aria-label={title ?? key}>
      {title && <title>{title}</title>}
      {rects}
    </svg>
  );
}
