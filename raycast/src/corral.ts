// Talks to Corral over its local API socket: a Unix socket in Corral's data folder
// that only your macOS user can open (mode 0600). No network port, no token.
import net from "node:net";
import os from "node:os";
import path from "node:path";

export const SOCKET = path.join(os.homedir(), "Library", "Application Support", "dev.ishanmalu.corral", "corral.sock");

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type Reply = { ok: boolean; error?: string } & Record<string, any>;

/** Sends one command (one JSON line) and resolves with Corral's reply. */
export function call(cmd: string, args: Record<string, unknown> = {}, timeoutMs = 15000): Promise<Reply> {
  return new Promise((resolve, reject) => {
    const sock = net.createConnection(SOCKET);
    let buf = "";
    const done = (f: () => void) => { clearTimeout(t); sock.destroy(); f(); };
    const t = setTimeout(() => done(() => reject(new Error("Corral didn't answer in time."))), timeoutMs);
    sock.on("connect", () => sock.write(JSON.stringify({ cmd, ...args }) + "\n"));
    sock.on("data", (d) => {
      buf += d.toString("utf8");
      const nl = buf.indexOf("\n");
      if (nl < 0) return;
      try {
        const r = JSON.parse(buf.slice(0, nl)) as Reply;
        done(() => (r.ok ? resolve(r) : reject(new Error(r.error || "Corral said no."))));
      } catch {
        done(() => reject(new Error("Corral sent something unexpected.")));
      }
    });
    sock.on("error", (e: NodeJS.ErrnoException) =>
      done(() => reject(new Error(e.code === "ENOENT" || e.code === "ECONNREFUSED" ? "Corral isn't running. Open it and try again." : e.message))),
    );
  });
}

export function rel(ms?: number | null): string {
  if (!ms) return "";
  const d = ms - Date.now(), m = Math.round(Math.abs(d) / 60000);
  const s = m < 60 ? `${m}m` : m < 1440 ? `${Math.round(m / 60)}h` : `${Math.round(m / 1440)}d`;
  return d > 0 ? `in ${s}` : `${s} ago`;
}
