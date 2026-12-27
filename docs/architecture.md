# Architecture

## Layers

```
Vue interface (src/)  →  src/backend/  →  Tauri commands (src-tauri/)  →  drover-core  →  SSH  →  tmux on the machine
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
connection that closes during authentication is `unreachable`, not a refused key. The user
may paste the output of the command: the interface compares it, and trusting stays a click.

`machine_test` then connects with the trusted host key and the chosen key, or a key file not yet
imported, checks `tmux` and stores nothing. The machine is saved only when it passes. A change of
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

## Preview data

In a browser (`npm run dev`), `src/backend/mock.js` stands in for the machine. Query parameters:
`?key=missing`, `?key=locked`, `?storage=passphrase`, `?empty`, `?refused` (adds a machine that
refuses the key), `?latency=<ms>`. A new machine whose host starts with `windows`, `notmux`,
`refused` or `down` behaves accordingly. Visual checks use it.

## Tests

- `tests/unit/` (Vitest): names, bytes, fingerprint comparison, store behaviour against the
  preview backend, translation keys.
- `crates/drover-core` unit tests: names and quoting, tmux commands and parsing, key storage, the
  authorisation command, editing a machine, the pauses after refusals.
- `crates/drover-core/tests/ssh_integration.rs`, run by `scripts/test-ssh.sh` against a throw-away
  SSH server in a container: key authorisation, host key check, session creation, output, detach,
  reattach from a fresh process, refusal of an unknown device key and of a wrong host key, a key
  tried without saving anything, missing `tmux`, and a single authentication for a refused machine.
