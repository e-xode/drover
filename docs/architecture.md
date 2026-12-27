# Architecture

## Layers

```
Vue interface (src/)  →  src/backend/  →  Tauri commands (src-tauri/)  →  drover-core  →  SSH  →  tmux on the machine
```

`drover-core` owns every decision that touches a machine or a secret. `src-tauri` exposes its
functions one to one and turns terminal output into the events `terminal:data` (base64 bytes) and
`terminal:exit`.

## Device key

`keys.rs`. One Ed25519 key per installation, created in the application.

| Where | Storage | At start |
| --- | --- | --- |
| Linux, Windows with a keychain | system keychain (Secret Service, Windows Credential Manager) | ready |
| Android, or no keychain | OpenSSH private key file encrypted with the user's passphrase (bcrypt-pbkdf, AES-256-CTR), in the application's data directory | locked until the passphrase is typed |

The choice is made once, when the key is created: the keychain if it answers, the passphrase file
otherwise. It is recorded next to the application's data (`device_key.storage`) and never
revisited: a keychain that stops answering is an error shown to the user, never a reason to create
or look for another key. The interface only ever receives the public key.

## Host keys

Adding a machine starts with a handshake that authenticates nothing and returns the presented host
key. The user compares its SHA-256 fingerprint with the machine's own, and only then is the machine
saved with that key. Every later connection offers only that key's algorithm and refuses any other
key before authentication (`host_key_changed`). Trusting a new key is a separate, explicit action.

## Sessions and tabs

A tab is a tmux session named `drv_<session>_<kind>_<n>` (`kind`: `claude`, `opencode`, `bash`).
A session, in the interface, is the group of tabs that share `<session>`. Nothing about sessions is
stored on the device: the list is read from `tmux list-sessions` on the machine, so another device
sees the same sessions.

- Create: `tmux new-session -d`, in the chosen directory, then the agent's command is typed into
  the shell with `send-keys`, as a user would. Leaving the agent returns to the shell.
- Attach: one SSH channel with a pseudo-terminal running `tmux attach-session`.
- Close the application or lose the network: the channel ends, tmux keeps the session.
- Stop a tab: `tmux kill-session`, after confirmation.

One SSH connection per machine carries all its channels; it is reopened when needed.

## Panes

`src/panes/index.js` returns the component that displays a tab. Contract: props `machineId`, `tab`
(`tmuxName`, `kind`, `index`), `active`; optional exposed methods `sendKey(sequence)`, `armCtrl()`,
`ctrlArmed`, used by the touch key bar. `TerminalPane` shows the real program through xterm.js. A
future conversation view replaces the entry for a kind without touching the rest.

## Preview data

In a browser (`npm run dev`), `src/backend/mock.js` stands in for the machine. Query parameters:
`?key=missing`, `?key=locked`, `?storage=passphrase`, `?empty`. Visual checks use it.

## Tests

- `tests/unit/` (Vitest): names, bytes, store behaviour against the preview backend, translation
  keys.
- `crates/drover-core` unit tests: names and quoting, tmux commands and parsing, key storage.
- `crates/drover-core/tests/ssh_integration.rs`, run by `scripts/test-ssh.sh` against a throw-away
  SSH server in a container: key authorisation, host key check, session creation, output, detach,
  reattach from a fresh process, refusal of an unknown device key and of a wrong host key.
