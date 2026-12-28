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
exists (Linux x86_64; Windows x86_64 from every application that carries the Windows engine, not
tried on a real machine yet), no new session or tab is started without it; elsewhere tmux keeps the sessions.
This computer (`local.rs`; a desktop whose application carries the engine of its system) is a
machine without a connection: the core writes the engine file and talks to it directly, and
nothing of it goes through SSH or the network. Sessions already in tmux stay listed and usable everywhere, and a session that may still
run is never shown as gone. A tab starts the
user's login shell (PowerShell on Windows) and, for an agent, types into it one word from a closed list, chosen by the
tab's kind. The typed word is one of four constants (`claude`, `opencode`, `claude.cmd`,
`opencode.cmd`); on Windows, `PATH`, `PATHEXT`, the files they lead to, the text of the `.cmd` file
beside the agent's script (`windows_text::single_program_of`, read and never changed) and the files of the opened folder
only choose between the two of the tab's kind (`windows_text::word_past_scripts`), and nothing of them is typed
or put on a command line. That choice
is made from the engine's own environment: an alias, a function, or another `claude` that a
PowerShell profile puts first on `PATH` is bypassed when the `.cmd` word is typed. The shell of
a Windows tab may be given session aliases: when the engine's own `PATH` leads `claude`,
`opencode` or `opencode2` to a script with its `.cmd` beside it, and either `node.exe` there too or a
`.cmd` read as running one existing `.exe` under its own folder (`windows_text::single_program_of`)
(`windows_text::words_behind_scripts`), PowerShell is started with one fixed text
(`windows_text::session_aliases`) that holds those words and nothing else of the machine. That
text aliases a word to its `.cmd`, for the session only, when the shell itself, after the user's
profile, still reaches that script, the policy in force refuses it and the same holds for the `.cmd`
(PowerShell reads the file itself, and nothing read from it is put on a command line);
it never replaces an alias, a function or a program the user put first, sets or bypasses no
execution policy and writes no file. The engine writes no terminal content to disk or logs; of a status report (OSC 7501)
it keeps the state, its kind and its identifier, never its text. It adds nothing to the live
stream of a program; on attach it sends a reset, the history it holds and a redraw. Two
exceptions, and no other:

- a program that asks whether status reports are understood gets the protocol's fixed reply on its
  input (`status::QUERY_REPLY`), in one attempt that never waits, never where the terminal would
  echo it as a new query, and once per foreground program until something is typed. On Windows
  the reply is written only in the console host of the package below, and never when the tab's
  own shell is the only program in the tab: the engine cannot read whether a Windows console
  echoes, so a program other than the shell that asks without reading is not guarded. Nothing
  else is answered: the device attributes request of that console host was measured not to
  wait for an answer, and its cursor position request waits half a second at most for the
  window's;
- the user's click for a machine replaces its engine when that engine is older than the core needs
  (`engine_cli::NEEDED`; `windows_cli::NEEDED` on Windows; `engine_cli::CONVERSING` for this
  Linux computer; `engine_cli::REPORTING` when the click is the update offered with the hooks,
  `engine_update`) and of the same contract: the new file is checked on the machine before
  it takes the place of the old one, and nothing replaces an engine by an older one or by one of
  another contract.

**A hook in an agent's configuration only on the user's click** — the engine writes one into a
user-level file of an agent (`crates/drover-engine/src/hooks.rs`) after the click for that machine
and that agent, never at a listing, an install or an update. It never touches a file that does not
parse, leaves the user's entries as they are, removes only its own, and nothing read from that file
leaves the machine or reaches a message. The written command cannot exit with an error. It runs
`drover-engine report <state>`, which sets the state of the tab named by `DROVER_TAB` and does
nothing else; a program's own OSC 7501 reports win over it.

**The Windows engine brings Microsoft's console host, pinned** — `conpty.dll` and
`OpenConsole.exe` of Microsoft.Windows.Console.ConPTY are fetched at build time by
`scripts/fetch-conpty.ps1` (one version, SHA-256 of the package and of both files, Microsoft's
signature), never committed and never signed by us. The same two SHA-256 are in
`engine_bundle::CONSOLE_FILES` and `windows_text::CONSOLE_FILES`. The core places the files beside
the engine, checked before they take their name; a file already there is kept, and only the click
that replaces an older engine replaces one that differs (on this computer, also an install asked
again for the engine version already there, which puts back a file that is missing or differs). The engine uses them only when both have
the pinned SHA-256, loads the library by an absolute path with its imports from `System32`
(`drover_winsys::Host`; unsafe code stays in `drover-winsys`), and otherwise runs the tab in the console of the
system, without states. A file goes to a Windows machine over SSH through that machine's own
`scp.exe` (`%SystemRoot%\System32\OpenSSH` first, then `PATH`), started by the script of
`windows_cli.rs` that then checks and places it; where there is none, as lines to PowerShell.
`scripts/check.sh` and a Linux build that does not carry the Windows engine need none of these
files; a Linux or Android build that carries it takes the engine and both files from
`DROVER_WINDOWS_ENGINE_DIR` (`scripts/lib.sh`), and a release is never built without them.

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
