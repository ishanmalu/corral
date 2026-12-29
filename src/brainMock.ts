// Demo data for the Brain in the browser preview (devmock only, never in a build).
const pick = <T,>(a: T[], i: number) => a[i % a.length];

export function brainMock(cmd: string, a: Record<string, unknown>): unknown {
  if (cmd === "brain_file") return `# ${String(a.path).split("/").pop()}\n\nNotes the agents read on every turn.\n\n- Keep the API stable\n- Run \`bun test\` before committing\n- See [[corral-accounts]] and [[release]]\n`;
  if (cmd === "brain_reveal") return null;
  if (cmd === "brain_activity") {
    const t = Date.now(), s = 1000, on = Math.floor(t / 8000) % 3;
    const ferry = "/Users/me/code/ferry", f = ["src/checkout.ts", "src/cart.ts"][on % 2];
    const files = [{ path: "src/checkout.ts", status: "M", added: 42, deleted: 6, at: t - 9 * s }, { path: "src/cart.ts", status: "A", added: 22, deleted: 0, at: t - 70 * s }, { path: "docs/Käyttö ohje.md", status: "??", added: 0, deleted: 0, at: t - 300 * s }];
    const act = (x: any) => ({ project: ferry, cwd: ferry, state: "working", since: t - 90 * s, tool: "", action: "", file: null, toolAt: 0, reports: true, recent: [], changed: files, ...x });
    return [
      act({ chatId: "c1", title: "ferry", tool: on < 2 ? "Edit" : "Bash", action: on < 2 ? `${ferry}/${f}` : "bun test --watch=false", file: on < 2 ? `${ferry}/${f}` : null, toolAt: t - (t % 8000), recent: [{ path: `${ferry}/${f}`, edited: true, at: t - (t % 8000), now: true }, { path: `${ferry}/docs/Käyttö ohje.md`, edited: false, at: t - 60 * s, now: true }, { path: "/Users/me/.claude/CLAUDE.md", edited: false, at: 0, now: false }] }),
      act({ chatId: "c2", title: "meadow", state: "idle", project: "/Users/me/code/meadow", cwd: "/Users/me/code/meadow", changed: [] }),
      act({ chatId: "c3", title: "api", state: "waiting", project: "/Users/me/work/api", cwd: "/Users/me/work/api", since: t - 40 * s, tool: "Bash", action: "git push origin chat/api", toolAt: t - 41 * s, changed: [{ path: "src/a/very/long/folder/name/that/goes/on/and/on/for/a/while/until/it/has/to/be/cut/server.ts", status: "M", added: 3, deleted: 1, at: t - 50 * s }] }),
    ];
  }
  if (cmd !== "brain_graph") return undefined;
  const nodes: any[] = [], edges: any[] = [];
  const n = (id: string, kind: string, label: string, extra: any = {}) => nodes.push({ id, kind, label, active: false, at: 1_798_000_000_000 - (id.length * 7919) % 9e8, ...extra });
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
