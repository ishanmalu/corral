// Dev-only fake answers for awayUi.tsx (see devmock.ts). Never in a build.
const now = Date.now();
const M = 60_000;
let awake = { on: true, held: true, reason: "2 chats working" };
let safety: any = null;
const defaults = () => ({
  allow: ["Read", "Grep", "Glob", "Bash(git status*)", "Bash(git diff*)", "Bash(git log*)", "Bash(ls*)", "Bash(pwd)", "Bash(bun test*)", "Bash(cargo test*)", "Bash(npm test*)"],
  ask: ["Bash(rm *)", "Bash(git push*)", "Bash(git reset --hard*)", "Bash(sudo *)", "Bash(curl *)", "Bash(wget *)", "Bash(ssh *)", "Bash(scp *)", "WebFetch", "WebSearch"],
});
let chains: Record<string, any> = {};
let pinged = false;
const cks = (id: string) => [
  { ref: `refs/corral/checkpoints/${id}/${now - 4 * M}`, at: now - 4 * M, label: "Before turn", changed: ["src/App.tsx", "src/api.ts"] },
  { ref: `refs/corral/checkpoints/${id}/${now - 38 * M}`, at: now - 38 * M, label: "Before turn", changed: ["README.md", "src/lib.rs", "src/main.rs", "Cargo.toml"] },
  { ref: `refs/corral/checkpoints/${id}/${now - 90 * M}`, at: now - 90 * M, label: "Before turn", changed: [] },
];

/** undefined = not ours. */
export function awayMock(cmd: string, a: any): unknown {
  switch (cmd) {
    case "keep_awake_get": return awake;
    case "keep_awake_set": awake = { ...awake, on: a.on, held: a.on }; return awake;
    case "safety_get": return (safety ??= { enabled: false, global: defaults(), projects: { "/Users/me/code/kulku": { allow: ["Bash(make*)"], ask: [] } } });
    case "safety_set": safety = a.prefs; return safety;
    case "safety_defaults": return defaults();
    case "chat_checkpoints": return cks(a.id);
    case "chat_undo": return 2;
    case "task_chains": return chains;
    case "task_chain_set": if (a.next) chains = { ...chains, [a.task]: { next: a.next, profileId: a.profileId } }; else { chains = { ...chains }; delete chains[a.task]; } return chains;
    case "away_ping":
      if (pinged || new URLSearchParams(location.search).has("noaway")) return null;
      pinged = true;
      return {
        since: now - 7 * 60 * M,
        finished: [{ at: now - 2 * 60 * M, kind: "finished", chatId: "c1", title: "kulku", detail: "" }, { at: now - 3 * 60 * M, kind: "finished", chatId: "", title: "Add dark mode", detail: "task ready for review" }],
        failed: [{ at: now - 4 * 60 * M, kind: "failed", chatId: "c3", title: "api", detail: "task's check failed" }],
        needs: [{ at: now - 30 * M, kind: "needs", chatId: "c2", title: "seedscape", detail: "Bash: git push origin main" }],
      };
    case "away_summary": return { since: now, finished: [], failed: [], needs: [] };
  }
  return undefined;
}
