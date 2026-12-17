# Contributing to Corral

Corral is [MIT licensed](LICENSE). By sending a pull request you agree your
contribution is released under the same licence.

## Setup

Needs macOS, [Bun](https://bun.sh), Rust (`brew install rustup`) and the Xcode
command line tools (`xcode-select --install`; also used to compile the Swift voice helper).

```bash
bun install
bun run tauri dev      # the real app with hot reload
bun run dev            # UI only, in a browser, with fake data (src/devmock.ts)
```

## Checks (run before every PR)

```bash
cargo build --workspace
cargo clippy --workspace   # no warnings
cargo test --workspace
bun run build              # tsc + vite
```

## How the code is split

- `crates/corral-core/` holds all real logic in plain Rust with no Tauri dependency:
  accounts, PTY sessions, usage, hooks, storage. Test it with `cargo test`.
- `src-tauri/` is a thin Tauri shell: commands that call into the core, events,
  windows, the menu bar item, and small macOS helpers (`voice/main.swift`).
- `src/` is the React + TypeScript UI. It talks to Rust only through Tauri
  commands and events (`src/api.ts`). Terminals live in `src/terms.ts`.

## Code style

- Match what's around you: short functions, plain names, a one-line comment that
  says *why*. Rust is `rustfmt` default; TypeScript uses 2-space indents and double quotes.
- Keep the UI working in the browser mock: add fake responses to `src/devmock.ts`
  for new commands.
- Security first: owner-only files (`0600`/`0700`), no network ports, nothing sent
  off the machine without the user asking. See [SECURITY.md](SECURITY.md).

## Pull requests

One topic per PR, with a short description of what changed and how you checked it.
Screenshots help for UI changes. Be kind: see [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
