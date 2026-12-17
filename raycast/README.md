# Corral for Raycast

Four commands: **Corral: Limits**, **Corral: Continue All**, **Corral: Pending Approvals**, **Corral: New Prompt**.

```bash
cd raycast && npm install && npm run dev
```

Corral must be running.

## How it talks to Corral, and why

The extension uses Corral's existing local API: a Unix socket at
`~/Library/Application Support/dev.ishanmalu.corral/corral.sock` (the same one the
`corral` command uses), one JSON line each way. New commands added for Raycast:
`limits`, `approvals`, `approve` (with `since`, so only the request you saw is answered),
`tasks`, `start-tasks`.

We picked this over the two options in the brief:

- **`corral://` deep links** can be opened by any web page, email or app with a
  click (or without one, via a redirect). Actions like "continue all" or "send this
  prompt" would be one crafted link away, and a URL scheme has no way to return data
  (limits, approvals) to Raycast.
- **A localhost HTTP port with a token file** works, but any process and every
  browser tab can reach a TCP port, so it would need the full Host/Origin/CSRF/rate-limit
  treatment, plus token rotation, and the token file is readable by the same user anyway.
- **The Unix socket** has no network surface at all. The socket file is mode 0600, so
  the OS only lets your own macOS user connect. Browsers can't open Unix sockets, so
  DNS rebinding and CSRF are not possible. Anything able to connect could already read
  Corral's data folder, so a token would add nothing.
