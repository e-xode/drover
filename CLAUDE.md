# CLAUDE.md — Drover

> Tauri 2 client (Linux, Windows, Android) for coding agents running on remote machines or on this
> computer, in Drover's own session engine or in tmux. Vue 3 interface, Rust core. Public
> repository, MIT licence.

## Stack

Node.js 24, Vue 3.5, Vite 8, vue-i18n, xterm.js; Rust (stable), Tauri 2, russh. `package.json`,
`Cargo.toml` and the lockfiles are authoritative for versions.

## Commands

| Task | Command |
| --- | --- |
| Install | `npm ci` |
| Interface with preview data | `npm run dev` |
| Lint, unit tests, front-end build | `npm run validate` |
| Everything CI checks | `./scripts/check.sh` |
| Builds | `docs/building.md` |

## Code rules

**English only** — code, markdown, commits, pull requests. Interface texts go through `vue-i18n`
(`src/i18n/en.json`, `fr.json`, same keys in both); no hardcoded string in a template.

**No confidential information** — no real host name, address, user, key, fingerprint or token in
code, tests, docs or commits. Examples use `*.example.test`.

**No secret in clear, ever** — the device key exists unencrypted only in memory and in the system
keychain. Nothing writes it, a passphrase or a password to a file, a log, an event or an error
message. The interface never receives the private key.

**The host key is checked before anything is sent** — no connection path skips
`ssh::Connection::open`'s comparison, and no code accepts a new or changed host key without the
user's explicit action.

**Everything sent to a machine is built in `drover-core`** — commands come from `tmux.rs`,
`engine_cli.rs`, `ask.rs` and `windows_cli.rs` with names validated by `names.rs` and paths quoted
by `quote_directory`. The
interface sends names and choices, never shell text.

**The session engine runs on the user's machine** — `crates/drover-engine` is installed only after
the user's click for that machine and an installed engine is never overwritten. Where the engine
exists (Linux x86_64; Windows x86_64 from the Windows application only, not tried on a real
machine yet), no new session or tab is started without it; elsewhere tmux keeps the sessions.
This computer (`local.rs`; a desktop whose application carries the engine of its system) is a
machine without a connection: the core writes the engine file and talks to it directly, and
nothing of it goes through SSH or the network. Sessions already in tmux stay listed and usable everywhere, and a session that may still
run is never shown as gone. A tab starts the
user's login shell (PowerShell on Windows) and, for an agent, types into it one word from a closed list, chosen by the
tab's kind. The typed word is one of four constants (`claude`, `opencode`, `claude.cmd`,
`opencode.cmd`); on Windows, `PATH`, `PATHEXT`, the files they lead to and the files of the opened folder
only choose between the two of the tab's kind (`windows_text::word_past_scripts`), and nothing of them is typed. That choice
is made from the engine's own environment: an alias, a function, or another `claude` that a
PowerShell profile puts first on `PATH` is bypassed when the `.cmd` word is typed. The shell of
a Windows tab may be given session aliases: when the engine's own `PATH` leads `claude`,
`opencode` or `opencode2` to a script with its `.cmd` and `node.exe` beside it
(`windows_text::words_behind_scripts`), PowerShell is started with one fixed text
(`windows_text::session_aliases`) that holds those words and nothing else of the machine. That
text aliases a word to its `.cmd`, for the session only, when the shell itself, after the user's
profile, still reaches that script, the policy in force refuses it and `node.exe` is beside it;
it never replaces an alias, a function or a program the user put first, sets or bypasses no
execution policy and writes no file. The engine writes no terminal content to disk or logs; of a status report (OSC 7501)
it keeps the state, its kind and its identifier, never its text. It adds nothing to the live
stream of a program; on attach it sends a reset, the history it holds and a redraw. Two
exceptions, and no other:

- a program that asks whether status reports are understood gets the protocol's fixed reply on its
  input (`status::QUERY_REPLY`), in one attempt that never waits, never where the terminal would
  echo it as a new query, and once per foreground program until something is typed;
- the user's click for a machine replaces its engine when that engine is older than the core needs
  (`engine_cli::NEEDED`; `engine_cli::CONVERSING` for this computer) and of the same contract: the new file is checked on the machine before
  it takes the place of the old one, and nothing replaces an engine by an older one or by one of
  another contract.

**Core without Tauri** — `crates/drover-core` must build and be tested without Tauri or a display.
`src-tauri` only adapts it to commands and events.

**The interface talks through `src/backend/`** — components never import `@tauri-apps/api`. Every
backend function exists in `tauri.js` and in `mock.js`.

**Panes are replaceable** — `src/panes/index.js` maps a tab kind to a component with the props
`machineId`, `tab`, `active`. A new presentation of an agent is a new pane, not a change to
`SessionPane`.

**No code comments** in `.vue`, `.js`, `.scss`, `.rs`. Use names and small functions. A `catch`
always reports: `console.error(err)` in the interface, a `CoreError` in Rust.

**SCSS externalized** — each component with styles has its own `.scss`, referenced with
`<style lang="scss" scoped src="./Name.scss"></style>`; colours, spacings and sizes come from
`src/styles/variables.scss`.

**Composition API only**, `<script setup>`.

**Regression = audit, not patch** — find the cause before changing anything.

**No over-engineering** — YAGNI.
