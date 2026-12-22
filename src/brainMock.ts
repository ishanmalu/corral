// Demo data for the Brain in the browser preview (devmock only, never in a build).
const pick = <T,>(a: T[], i: number) => a[i % a.length];

export function brainMock(cmd: string, a: Record<string, unknown>): unknown {
  if (cmd === "brain_file") return `# ${String(a.path).split("/").pop()}\n\nNotes the agents read on every turn.\n\n- Keep the API stable\n- Run \`bun test\` before committing\n- See [[corral-accounts]] and [[release]]\n`;
  if (cmd === "brain_reveal") return null;
  if (cmd === "brain_activity") return [{ chatId: "c1", title: "ferry", project: "ferry", cwd: "/Users/me/code/ferry", state: "working", since: Date.now() / 1000 - 90, tool: "Edit", action: "Edit · checkout.ts", file: "/Users/me/code/ferry/src/checkout.ts", changed: [{ path: "src/checkout.ts", status: "M", added: 42, deleted: 6 }, { path: "src/cart.ts", status: "A", added: 22, deleted: 0 }] }];
  if (cmd !== "brain_graph") return undefined;
  const nodes: any[] = [], edges: any[] = [];
  const now = Date.now();
  const n = (id: string, kind: string, label: string, extra: any = {}) => nodes.push({ id, kind, label, active: false, at: now - Math.random() * 9e8, ...extra });
  const e = (a: string, b: string, kind: string) => edges.push({ a, b, kind });
  const accts = [["p1", "Personal · This Mac", "claude"], ["p2", "Work · Acme", "claude"], ["p3", "Personal · Max", "claude"], ["p4", "Personal · Codex", "codex"]];
  for (const ag of ["claude", "codex"]) n(`agent:${ag}`, "agent", ag === "claude" ? "Claude Code" : "Codex");
  for (const [id, label, ag] of accts) { n(`acct:${id}`, "account", label, { path: `/Users/me/.corral/${id}` }); e(`agent:${ag}`, `acct:${id}`, "runs"); }
  const projects = ["ferry", "api", "meadow", "corral", "dash", "brew"];
  for (const p of projects) n(`proj:/Users/me/code/${p}`, "project", p, { path: `/Users/me/code/${p}` });
  const chats = [["c1", "ferry", "p1", "ferry"], ["c2", "api", "p2", "api"], ["c3", "meadow", "p3", "meadow"], ["c4", "ideas", "p1", "corral"], ["c5", "Fix flaky login", "p4", "api"], ["c6", "Release notes", "p1", "corral"], ["c7", "Dark mode", "p2", "dash"]];
  for (const [id, title, acct, proj] of chats) {
    n(`chat:${id}`, "chat", title, { chatId: id, path: `/Users/me/code/${proj}`, active: id === "c1" || id === "c5" });
    e(`acct:${acct}`, `chat:${id}`, "runs"); e(`chat:${id}`, `proj:/Users/me/code/${proj}`, "in");
  }
  const words = ["auth", "release", "testing", "style", "api-design", "deploy", "pricing", "onboarding", "routing", "cache", "limits", "review", "a11y", "perf", "db", "billing", "search", "sync", "voice", "phone"];
  let f = 0;
  const file = (owner: string, kind: string, label: string) => { const id = `file:/x/${f++}/${label}`; n(id, kind, label, { path: `/Users/me/code/${label}` }); e(owner, id, "has"); return id; };
  const all: string[] = [];
  for (const p of projects) {
    const pid = `proj:/Users/me/code/${p}`;
    all.push(file(pid, "rules", "CLAUDE.md"), file(pid, "doc", "README.md"));
    for (let i = 0; i < 6 + (p.length % 5) * 3; i++) all.push(file(pid, pick(["doc", "command", "subagent", "plan"], i + p.length), `${pick(words, i * 3 + p.length)}.md`));
  }
  for (const [id] of accts) {
    const aid = `acct:${id}`;
    all.push(file(aid, "rules", "CLAUDE.md"));
    for (let i = 0; i < 14; i++) all.push(file(aid, "skill", pick(words, i + id.length * 2)));
    for (let i = 0; i < 18; i++) { const m = file(aid, "memory", `${pick(words, i * 7 + id.length)}-notes.md`); all.push(m); e(`proj:/Users/me/code/${pick(projects, i)}`, m, "has"); }
    for (let i = 0; i < 6; i++) all.push(file(aid, "command", `${pick(words, i * 5)}.md`));
  }
  // wiki links between notes
  for (let i = 0; i < all.length * 1.4; i++) {
    const a = all[(i * 37) % all.length], b = all[(i * 101 + 7) % all.length];
    if (a !== b) e(a, b, "links");
  }
  return { nodes, edges, truncated: false };
}
