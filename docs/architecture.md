# Architecture

## Layers

```
Vue interface (src/)  →  src/backend/  →  Tauri commands (src-tauri/)  →  drover-core  →  SSH  →  the session engine or tmux on the machine
```

`drover-core` owns every decision that touches a machine or a secret. `src-tauri` exposes its
functions one to one and turns terminal output into the events `terminal:data` (base64 bytes) and
`terminal:exit`.

## Device key

`keys.rs`, `key_file.rs`. One key per installation: an Ed25519 key created in the application, or
an existing Ed25519, ECDSA or RSA key imported from a file.

| Where | Storage | At start |
| --- | --- | --- |
| Linux, Windows with a keychain | system keychain (Secret Service, Windows Credential Manager), binary OpenSSH form | ready |
| Android, or no keychain | OpenSSH private key file encrypted with the user's passphrase (bcrypt-pbkdf, AES-256-CTR), in the application's data directory | locked until the passphrase is typed |

The choice is made once, when the first key is saved: the keychain if it answers, the passphrase
file otherwise. It is recorded next to the application's data (`device_key.storage`) and never
revisited: a keychain that stops answering is an error shown to the user, never a reason to create
or look for another key. The interface only ever receives the public key.

Import: Rust lists the private keys of `~/.ssh` and reads the chosen file; the interface sends a
path and passphrases, never key material. The current key is replaced only on explicit request,
and restored if the new one does not read back. The binary form keeps an RSA 4096 key within the
2560 bytes Windows Credential Manager accepts. RSA keys sign with SHA-2 only.

Keys of their own: `shelf.rs`. A machine may use a key imported for it, kept in the keychain
under `machine-key/<name>`; `config.json` holds only the names (`keys`, and `key` on a machine).
Such a key is stored when the machine is saved, and deleted when the last machine using it is
removed or given another key in the application. A name already in the keychain or cited by a
machine is never written over. It needs a system keychain: without one,
and on Android, every machine uses the default key.

## Configuration file

`config.rs`, `settings.rs`: `~/.drover/config.json` (application data on Android) holds the
settings and the machines with their trusted host keys, and no secret. It is validated on every
read; an invalid file is an error and is left as it is. A machine without `hostKey` is refused
(`host_key_unknown`) until the user has checked the key. The `machines.json` of version 0.1.0 is
taken over at the first start and renamed `machines.json.bak`.

## Host keys

Adding a machine starts with a handshake that authenticates nothing and returns the presented host
key. The user compares its SHA-256 fingerprint with the machine's own, and only then is the machine
saved with that key. Every later connection offers only that key's algorithm and refuses any other
key before authentication (`host_key_changed`). Trusting a new key is a separate, explicit action.

## Adding and editing a machine

One dialog does both. The probe also returns the command that prints the fingerprint of the
presented key type, and whether the server announced itself as Windows (`OpenSSH_for_Windows`, read
from its first line before the handshake; a warning the user may pass, never a trust decision). A
connection that closes during authentication is `unreachable`, not a refused key, unless the
server said so: a server that ends the attempts by a disconnect message has refused it (OpenSSH with
`MaxAuthTries 1` sends reason 2, "Too many authentication failures"; others send reason 14, no more
authentication methods), while a network cut sends none and any other reason, such as too many
connections, stays `unreachable`. The user
may paste the output of the command: the interface compares it, and trusting stays a click.

`machine_test` then connects with the trusted host key and the chosen key, or a key file not yet
imported, checks that the machine has the session engine or `tmux`, and stores nothing. The machine is saved only when it passes. A change of
name alone is saved at once. `machine_update` keeps the id and the position: a new address or port
is written only together with its host key, and replacing the host key of an unchanged address
remains `machine_trust_host_key`.

## Refused connections

A server that bans repeated failures (fail2ban and the like) must not see them:

- after a refusal, the machine is latched: tabs and listings get the same error without touching
  the network, until Retry (`machine_reconnect`), an edit of its connection or a change of the
  device key;
- three refusals within ten minutes for one host and port, tests included, give `attempts_paused`
  without connecting. A success forgets them, and so does restarting Drover.

## Sessions and tabs

A tab is a tmux session named `drv_<session>_<kind>_<n>` (`kind`: `claude`, `opencode`, `bash`,
what the tab was created with).
A session, in the interface, is the group of tabs that share `<session>`. Nothing about sessions is
stored on the device: the list is read from `tmux list-sessions` on the machine, so another device
sees the same sessions.

The order of sessions is a tmux user option, `@drover_order`, written on every tab of each session
of the machine; sessions without it follow, by name, and a new tab takes its session's. A name
given to a tab is the option `@drover_title` of that tab (at most 64 characters, no control
character, no `|`). The order of machines is the order of the `machines` array of `config.json`.

- Create: `tmux new-session -d`, then, for an agent, its command is typed into the shell with
  `send-keys`, as a user would. Leaving the agent returns to the shell.
- New session: a shell in the home directory, under the reserved name `auto--<n>`. It is shown under
  the name of the folder of its first tab, read at every listing; the tmux session is not renamed
  until the user renames it.
- New tab: in the current directory of the tab being looked at.
- Shown kind: read at every listing from the program in the foreground of the tab, from tmux and
  from `ps` for a program whose process has another name. A tab under ten seconds old keeps the kind
  it was created with. A program behind `ssh`, `sudo` or a container shows as Bash.
- Attach: one SSH channel with a pseudo-terminal running `tmux attach-session`.
- Close the application or lose the network: the channel ends, tmux keeps the session.
- Stop a tab: `tmux kill-session`, as soon as its close button is used.

One SSH connection per machine carries all its channels; it is reopened when needed.

## The session engine on a machine

`crates/drover-engine` is a static Linux binary (x86_64, musl) carried inside the application
(`engine_bundle.rs`, feature `bundled-engine`). On a machine it lives in one file,
`~/.local/share/drover/engine/drover-engine`, and holds tabs in a daemon reached through a socket
in `/tmp/drover-<uid>/`. It relays the bytes of a program as they come and adds none to that live stream;
on attach it first sends a reset, the history it holds and a redraw. Scrolling belongs to xterm.js.

The core keeps no memory of which machine has it. Every script sent starts by looking for that
file and asking its version (`engine_cli::locate`), and `tmux.rs` composes "the engine if it is
there, tmux otherwise". Every script goes to the machine as one argument of `/bin/sh -c`
(`names::through_sh`, called in `manager.rs`), written so that bash, zsh, dash and fish read the
same words: the login shell only starts `sh`.

| Action | With the engine | Otherwise |
| --- | --- | --- |
| Guard | passes | passes with `tmux`; without either, `tmux_missing` |
| List | `drover-engine version`, `drover-engine list`, then the tmux list when tmux is there: one list, read by `parse_list` | the tmux list |
| New tab | `drover-engine new <tab> --cols --rows [--directory] [--order]` | `tmux new-session` |
| Title, stop, attach | the engine when `drover-engine has <tab>` says the tab is its own (`attach` gets `--history` from the scrollback setting) | tmux |
| Rename a session | every new name is checked in both; each tab is renamed where it lives | tmux |
| Order | `drover-engine order <n> <tabs>` and the tmux option | the tmux option |

So tabs already in tmux stay listed and usable, new tabs go to the engine, and names never collide
because they are chosen from the one list. An engine that answers another contract number than the
core's (`engine_cli::CONTRACT`) makes the listing fail with `engine_version`: it is neither driven
nor replaced. The states of an engine that cannot be driven are kept apart, on one rule: whenever
the engine may hold sessions, the listing fails instead of leaving them out.

- **It does not answer** (its code `unreachable`, or a failure of `list`): the listing fails with
  `engine_unreachable`, never an empty list. For one tab (`has` failing other than "unknown tab"),
  the script uses tmux only if tmux holds that very tab; otherwise it ends with a non-zero status.
  `attach` then writes nothing: a pane receives no byte that a program did not write, so its
  reconnection delays keep growing and stop after the last one.
  Renaming a session stops before the first rename. A live daemon with no engine to ask is this state
  too, whether the file is missing, not executable or prints no version: with or without tmux,
  every guarded script fails and `attach` falls back to tmux only for a tab tmux holds. A daemon
  counts as live only when `/tmp/drover-<uid>` and its `engine.sock` belong to the account
  (`[ -O ]`) and `/proc/net/unix` lists that path as listening now (`engine_cli::locate`, function
  `held`). A socket left by a killed daemon, one in a folder of another account, or a machine
  without `/proc` changes nothing: a machine with tmux that never had the engine is driven as if
  `/tmp` were empty.
- **The file cannot run there** (`version` prints nothing and there is no socket: a home shared
  with another architecture): no engine session can exist, so the machine is driven with tmux
  exactly as if the file were absent. Without tmux, every guarded script answers `engine_unusable`.
- **Its runtime directory is refused** (`unsafe_runtime`): the listing and every engine command
  fail with `engine_unsafe`, with or without tmux, since a daemon may still hold sessions there.
- **Another contract**: `engine_version`, as above; only `version` is ever asked of it.

Installing is `Drover::engine_install`, called by the command `engine_install(machineId)` and by
nothing else: no listing, test, reconnection or timer reaches it. It uses the machine's connection,
so the host key has been compared first. The click is for one machine but the file is written in
the account's home folder: where machines share that folder, the consent covers each of them, and
every x86_64 Linux machine among them finds and uses the file from then on.

1. `engine_cli::survey_command`: `uname -sm`, and whether the file exists. A system outside the
   closed list gives `engine_unsupported`. A file already there is never written over: an engine of
   the same contract counts as installed, whatever its version and its digest (each client carries
   its own build of the engine, so digests differ between clients), anything else gives
   `engine_version`.
2. `engine_cli::install_command`, with the binary on standard input: `umask 077`; refuse without
   `sha256sum`; create the directory with mode 700; write to a temporary file in it; compare its
   SHA-256 with the digest built with the application (64 hexadecimal characters, or the command is
   not built); mode 700; `ln` to the final name, which fails if a file appeared meanwhile (refusal `present`) or if the
   name cannot be given (`place`); compute
   the SHA-256 again on the file as placed; run `drover-engine version` and check the contract. Any failure removes the temporary file, the
   file if it was placed, and the directory if empty, and gives `engine_install_failed`.

Removing it is done by hand (`README.md`); the interface has no command for it yet.

## Pasted images

`images.rs`: a terminal pane that receives an image from the clipboard sends its bytes; the core
checks the format (PNG, JPEG, GIF, WebP) and the size (10 MB), names the file itself, writes it
through the standard input of a command to `~/.cache/drover/images` (readable by its owner only),
and the pane types the returned path into the terminal. Ctrl+V is left to the system, so it no
longer reaches the remote program as a control character.

## Panes

`src/panes/index.js` returns the component that displays a tab. Contract: props `machineId`, `tab`
(`tmuxName`, `kind`, `index`), `active`; optional exposed methods `sendKey(sequence)`, `armCtrl()`,
`ctrlArmed`, used by the touch key bar. `TerminalPane` shows the real program through xterm.js. A
future conversation view replaces the entry for a kind without touching the rest.

What `TerminalPane` does for fluidity and for the processor:

- Size. `src/panes/paneGrid.js`: the visible pane fits its frame and records the grid in
  `src/panes/frameSize.js`. A hidden pane cannot measure itself, so it takes that grid, attaches
  with it and follows it; a tab is never attached at 80×24 and resized when it is shown. A size
  goes to the machine only when it differs from the last one sent, and a change of the frame is
  applied after a pause of 100 ms. The WebGL renderer rounds a cell to whole device pixels, so the
  grid is fitted after it attaches and again if its context is lost, never before.
- Typing. Input goes through `src/shared/writeQueue.js`, one queue per terminal: the first key
  leaves at once; what is typed while a send is under way leaves together, in order, when it
  returns. Each `terminal_write` is a separate task on the Rust side, so two sent at once could
  otherwise swap. A large paste leaves in pieces of 32 KiB. A pane that goes away closes its terminal
  once the queue is empty, or once nothing has left for two seconds: a paste that is still leaving
  is not cut.
- Output. `terminal:data` is decoded with the engine's own base64 function when it has one.
- Drawing. `src/panes/gpuRenderer.js` loads the xterm.js WebGL renderer for the visible pane only
  and releases it when the pane is hidden. It is not used when the browser reports a slow context
  (`failIfMajorPerformanceCaveat`) or a software one by name; a lost context goes back to the
  DOM renderer, and a renderer that fails to start is not tried again. `terminal.renderer` (`auto`, `dom`) and `terminal.cursorBlink` in
  `config.json` are the manual switches.

At start, the interface is shown as soon as the machine list is read; each machine then reports its
sessions on its own, and the five-second poll starts at that moment.

## Preview data

In a browser (`npm run dev`), `src/backend/mock.js` stands in for the machine. Query parameters:
`?key=missing`, `?key=locked`, `?storage=passphrase`, `?empty`, `?refused` (adds a machine that
refuses the key), `?windows` (adds a Windows machine), `?notmux` (adds a machine without tmux, where
the engine can be installed), `?latency=<ms>`. A new machine whose host starts with `windows`,
`notmux` (`notmux-arm` refuses the engine), `refused` or `down` behaves accordingly. Visual checks use it.

## Tests

- `tests/unit/` (Vitest): names, bytes, fingerprint comparison, store behaviour against the
  preview backend, translation keys.
- `crates/drover-core` unit tests: names and quoting, tmux and engine commands with shell
  characters in every value, the digest and the list of systems of an installation, parsing, key storage, the
  authorisation command, editing a machine, the pauses after refusals.
- `crates/drover-core/tests/ssh_integration.rs`, run by `scripts/test-ssh.sh` against a throw-away
  SSH server in a container: key authorisation, host key check, session creation, output, detach,
  reattach from a fresh process, refusal of an unknown device key and of a wrong host key, a key
  tried without saving anything, missing `tmux`, a single authentication for a refused machine, and
  a server that hangs up at the first refused key. With the engine, on a user without `tmux`: a
  listing writes nothing, a wrong digest, a cut copy and another contract leave nothing behind, the
  rights of the installed file, sessions that come back with their history, title, order, renaming,
  a flood in one tab that is held back and does not delay another; on a user with `tmux`: tmux tabs
  stay usable beside new engine tabs. Both end by the removal the README gives.
