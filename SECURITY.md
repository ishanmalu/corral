# Security

Please report vulnerabilities **privately**, not in public issues: use GitHub's
"Report a vulnerability" button (Security tab → Advisories) on this repository.
Include steps to reproduce and the Mac app's version (Corral › About Corral). You'll get a reply within a week.

Scope that matters most: leaking login tokens or API keys, agents escaping a
folder allow-list, the local API socket, and the web/sign-in windows reaching Corral's commands.

## What Corral does and doesn't protect against

- The local API is a Unix socket only your own macOS user can open. Any program already running
  as you can use it, the same as it could use your terminal.
- Folder allow-lists decide where Corral starts a chat. They aren't a sandbox: an agent you let
  run commands can reach whatever your user can.
- A project with its own `.claude` folder or `.mcp.json` can run commands through Claude Code.
  Corral leaves that trust question to you.
