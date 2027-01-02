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
| Every check but the browser one | `./scripts/check.sh` |
| The phone's bottom bar, in a browser | `npm run test:browser` |
| Builds | `docs/building.md` |

## Code rules

**English only** — code, markdown, commits, pull requests. Interface texts go through `vue-i18n`
(`src/i18n/en.json`, `fr.json`, same keys in both); no hardcoded string in a template.

**No confidential information** — no real host name, address, user, key, fingerprint or token in
code, tests, docs or commits. Examples use `*.example.test`.

**No secret in clear, ever** — the device key and the password of a machine exist unencrypted only
in memory and in the system keychain (on Android, the store under the screen lock). Nothing writes
them, a passphrase or a password to a file, a log, an event, a command line or an error message. The
interface never receives the private key, and never gets a saved password back. A password a machine
refuses is erased and never sent again by itself. The keys of the user's transcription and speech
services follow the same rule: typed once, handed to the core, never shown again.

**The host key is checked before anything is sent** — no connection path skips
`ssh::Connection::open`'s comparison, and no code accepts a new or changed host key without the
user's explicit action.

**Everything sent to a machine is built in `drover-core`** — commands come from `tmux.rs`,
`engine_cli.rs`, `ask.rs` and `windows_cli.rs` with names validated by `names.rs` and paths quoted
by `quote_directory`. The
interface sends names and choices, never shell text.

**Machine names and order are shared through the machines** (`crates/drover-core/src/shared.rs`) —
Drover writes two small files of the account, its name and its place: for a Linux or macOS machine,
and for this computer, with or without an engine, in `.local/share/drover/machine/` of its home
folder, or, for a Windows computer, in `%LOCALAPPDATA%\drover-engine`; for a Windows machine over
SSH, in that last folder, and only through its engine, 0.34.0 or later. It is a basic function, by
itself, with no click, setting or element on screen (owner, 2027-01-02); the one exception he chose
is the engine update button of a Windows machine over SSH whose engine is older. A machine read
holding neither, or only one of the two, is given what the device has for the other (never the
default name of this computer, nor a name with refused characters); a rename or a move is written;
what the device had read there is put back. A write never replaces a value the device has neither
seen nor sent itself, except when two devices write in the same instant. A value read from a machine
is not trusted: bounded in size, refused with control or invisible characters, never the name of
another machine or of this computer; a name received replaces the local one without a notice.

**Read `docs/session-engine.md`, § How it works inside, before changing the session engine** —
`crates/drover-engine`, `crates/drover-winsys`, `engine_bundle.rs`, `engine_cli.rs`,
`windows_cli.rs`, `local.rs`, `ask.rs`, `hooks.rs`, the engine's installation in `manager.rs`,
`scripts/fetch-conpty.ps1`. It holds the mechanism and the reasons of the three rules that follow.

**The session engine runs on the user's machine**

- `crates/drover-engine` is installed only after the user's click for that machine, and an
  installed engine is never overwritten, except as the second exception below says.
- Where the engine exists (Linux x86_64; Windows x86_64 from every application that carries the
  Windows engine), no new session or tab is started without it; elsewhere tmux keeps the sessions.
  Sessions already in tmux stay listed and usable everywhere, and a session that may still run is
  never shown as gone.
- This computer (`local.rs`; a desktop whose application carries the engine of its system) is a
  machine without a connection: the core writes the engine file and talks to it directly, and
  nothing of it goes through SSH or the network.
- A tab starts the user's login shell (PowerShell on Windows) and, for an agent, types into it one
  word among `claude`, `opencode`, `claude.cmd`, `opencode.cmd`. When the engine restores a tab,
  that word may be followed by `--continue`, `--resume`, or `--resume` and a conversation
  identifier that is a strict UUID. Nothing else is ever typed. On Windows, `PATH`, `PATHEXT`, the files they lead to, the text of the `.cmd`
  file beside the agent's script (read, never changed) and the files of the opened folder only
  choose between the two words of the kind; nothing of them is typed or put on a command line.
- PowerShell may be started with one fixed text (`windows_text::session_aliases`) that holds words
  among `claude`, `opencode` and `opencode2` and nothing else of the machine. It aliases a word to
  the `.cmd` beside its script, for the session only, and only when the shell itself, after the
  user's profile, still reaches that script, the policy in force refuses it, and that `.cmd` has
  `node.exe` beside it or is read as running one existing `.exe` under its own folder. Nothing
  read from the `.cmd` is put on a command line. The text never replaces an alias, a function or a
  program the user put first, sets or bypasses no execution policy and writes no file.
- The engine writes one file of its own, the list of its tabs: name, order, title, folder, agent
  word, conversation identifier; on Windows it also writes the two files of the machine's name and
  place, when Drover asks. It never writes terminal content, a command line or an environment
  to disk or logs; of a status report (OSC 7501) it keeps the state, its kind and its identifier,
  never its text. The last reply of Claude Code is kept in memory only, at most 16 KiB, only for a
  tab the interface armed, until it is taken, disarmed or left by its last window; it is never
  written to disk or logged.
- A tab leaves that list only when the user closes or deletes it or ends its shell, with the last
  tab of its session when that one is closed, when a new tab or a rename takes its name, or on
  `stop`. A tab ended by a shutdown, a logout or a crash is restored when the engine next starts,
  which any request but `stop`, `report` and `said` does: its agent starts again without a click at the
  first such request, a plain listing included. After three short lives in a row, `list` and `has`
  no longer do.
- To know a conversation, the engine runs the Claude Code already in the tab with `agents --json`,
  bounded in time and size, and keeps only the process number, the identifier and the folder. It
  runs only a program of this account recognised as `claude` by its name: on Linux the first word
  of its command line, or the script that `node`, `bun`, a shell or Python runs, is named `claude`,
  its user identifiers and its mount, process and user namespaces being the engine's; on Windows
  its image is named `claude`, with the same account and the same or a higher integrity level. The
  running engine asks only after a Claude Code tab wrote something, at most every 30 seconds;
  taking over the tabs of an older engine asks too when the list does not hold one of its Claude
  Code tabs, or one wrote and the list is 30 seconds old.
- On Windows, to know the folder of a tab, the engine reads the current directory, and nothing
  else (no environment, no command line), from the memory of the recognised agent, or else of a
  program the tab's shell started directly, only one of this account with the same or a higher
  integrity level. The value passes `protocol::directory` and only serves as the folder a tab is
  listed with and started in; it is never typed.
- It adds nothing to the live stream of a program; on attach it sends a reset, the history it
  holds and a redraw.
- On a Windows account where Windows separates administrator rights, an engine started elevated
  restarts itself at the medium level with the same input and output before it asks, attaches,
  serves or writes a hook; on any failure it answers an error and never goes on elevated. It writes
  the machine's name or place only at that level, never elevated; where Windows does not separate
  them (built-in Administrator, UAC off), an elevated engine writes them. It never
  starts an elevated daemon; an elevated engine already running is still used until it ends. A
  medium daemon takes over the elevated list, through the same validators, only when no elevated
  engine runs.

Two exceptions, and no other:

- a program that asks whether status reports are understood gets the protocol's fixed reply on its
  input (`status::QUERY_REPLY`), in one attempt that never waits, never where the terminal would
  echo it as a new query, and once per foreground program until something is typed. On Windows,
  only in the console host of the package below, and never when the tab's own shell is the only
  program in the tab. Nothing else is answered;
- the user's click for a machine replaces its engine when that engine is older than the core needs,
  than it recommends (for the update offered with the hooks) or, for a Windows machine over SSH,
  than the first that shares its name and place, and of the same contract: the new
  file is checked on the machine before it takes the place of the old one, and nothing replaces an
  engine by an older one or by one of another contract.

**A hook in an agent's configuration only on the user's click** — the engine writes one into a
user-level file of an agent (`crates/drover-engine/src/hooks.rs`) after the click for that machine
and that agent, never at a listing, an install or an update. It never touches a file that does not
parse, leaves the user's entries as they are, removes only its own, and nothing read from that file
leaves the machine or reaches a message. The written command cannot exit with an error, except
Claude Code's on Windows, which starts the engine directly. It runs `drover-engine report <state>`, which sets
the state of the tab named by `DROVER_TAB` (a program's own OSC 7501 reports win over it), or, for
Claude Code, `drover-engine said`, which reads the end-of-turn event on its input and hands only
`last_assistant_message` to the engine for that tab, and nothing when `CLAUDE_CODE_ENTRYPOINT`
starts with `sdk` or the message has no letter or digit. Neither does anything else. Claude Code's
entry is a file of Drover's own under `~/.claude/skills/drover/`; its settings are not edited.

**The Windows engine brings Microsoft's console host, pinned**

- `conpty.dll` and `OpenConsole.exe` are fetched at build time by `scripts/fetch-conpty.ps1` (one
  version, SHA-256 of the package and of both files, Microsoft's signature), never committed and
  never signed by us. The same two SHA-256 are in `engine_bundle::CONSOLE_FILES` and
  `windows_text::CONSOLE_FILES`. A release is never built without the Windows engine and both files.
- The core places them beside the engine, checked before they take their name. A file already there
  is kept; only the click that replaces an older engine replaces one that differs, and, on this
  computer, an install asked again for the engine version already there puts back a file that is
  missing or differs.
- The engine uses them only when both have the pinned SHA-256, and loads the library by an absolute
  path with its imports from `System32`; otherwise the tab runs in the console of the system,
  without states. Unsafe code stays in `drover-winsys`.
- A file goes to a Windows machine over SSH through that machine's own `scp.exe`, started by the
  script of `windows_cli.rs` that then checks and places it; where there is none, as lines to
  PowerShell.

**Voice goes to the device's speech service or to the user's server, nowhere else**
(`crates/drover-voice`, `src-tauri/android`)

- With « Online », Drover sends the sound over HTTPS to the address the user saved, and nowhere
  else; no redirection is followed and the key goes to that address only. While free listening is
  on, the connection to that address, and to the speech address, may stay open between two calls,
  unused for one minute at most; it closes when free listening ends. With « This phone »
  (Android, the default there), the phone's own speech service listens and Drover gets its text.
  Drover itself opens the microphone only to notice a voice, on the device, while a reply is read
  aloud or the speakers are checked, or to send the sound to the user's server: for one dictation
  or, in free listening, for as long as the user leaves it on, where every sentence heard is sent.
  The sound is never logged or written to disk. Words are never logged; the final texts of the last
  24 hours are kept on the device that dictated, in the interface's local storage
  (`src/shared/transcripts.js`, bounded in number and size), and go nowhere else. The user can erase
  them at any time.
- A dictated text is pasted once, without Enter. Only the user sends it, except in free listening,
  turned on for one tab, after a confirmation the first time on a device: each sentence is then sent
  after the silence chosen on that device, 1, 1.5 (usual), 2 or 3 seconds, but never into a tab known to be waiting, never when the states could
  not be read, and never words that start with `!` or `/`. An agent that reports no state is not
  known to wait.
- Spoken replies, off by default and only in free listening: the last reply of the Claude Code tab
  on screen, cleaned and cut, is spoken by the device's own voice, or sent over HTTPS to the speech
  address the user saved, with the same rules (no redirection, key handed once and never shown). The microphone is closed meanwhile,
  unless the user turned on stopping the voice by speaking: it then listens during the reading, on
  the device only, and at most the last 1.5 seconds are held in memory. Nothing is sent before a
  voice is confirmed; with « Online » the held 1.5 seconds are then sent with what follows, as a
  sentence of free listening, and with the phone's speech service they are dropped. On speakers
  this needs the system's echo cancellation or, on Linux, Drover's own, and a check passed on that
  device. For its own, Drover reads what the computer plays, other applications included, only
  while it listens during a reading or that check, in memory only: that recording is never sent,
  logged or written to disk. The check of the speakers listens too, on the device, and sends nothing
  of what it hears. Neither the reply nor its sound is logged or written to disk. The durations of
  the last exchange are kept in memory until free listening ends, never a word or a sound.
- With voice to text off, there is no microphone anywhere.

**Core without Tauri** — `crates/drover-core` and `crates/drover-voice` must build and be tested
without Tauri or a display.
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
`src/styles/variables.scss`; the value of a colour is written only in `themes/`.

**Composition API only**, `<script setup>`.

**Regression = audit, not patch** — find the cause before changing anything.

**No over-engineering** — YAGNI.
