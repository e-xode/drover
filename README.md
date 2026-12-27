# Drover

A desktop and mobile client to run coding agents on your own machines. Register a machine, open a
session on it, and start Claude Code, OpenCode or a shell in tabs. Sessions live in `tmux` on the
machine: closing the application, losing the network or switching device does not stop them.

Private repository. Targets: Linux, Windows, Android.

## How it works

- **Machines** are reached over SSH with a key generated on the device or imported from an
  existing file (Linux, Windows): one default key, or a key of its own. A private key is kept in the system keychain, or encrypted with
  a passphrase where no keychain is available (Android). Drover never writes it in clear.
- **Host keys** are shown for comparison when a machine is added, stored, and checked at every
  connection. A changed host key stops the connection before anything is sent.
- **Sessions** are groups of tabs. Each tab is a `tmux` session on the machine, named
  `drv_<session>_<kind>_<n>`; the application lists them, attaches a terminal and detaches on
  close. `tmux` must be installed on the machine; `claude` and `opencode` are started from the
  user's login shell.

The machine needs nothing from Drover: an SSH server, `tmux`, and the agents you want to run.

## Configuration

Everything that can be configured is in one JSON file, read when the application starts:
`~/.drover/config.json` (`C:\Users\<name>\.drover\config.json` on Windows; inside the
application's own storage on Android). Close Drover, edit, start it again.

```json
{
  "settings": {
    "language": "auto",
    "terminal": {
      "fontFamily": "ui-monospace, 'Cascadia Mono', Consolas, monospace",
      "fontSize": 13,
      "scrollback": 5000
    }
  },
  "machines": [{ "label": "Dev", "host": "dev.example.test", "port": 22, "user": "dev" }]
}
```

- `language`: `auto` (the system's), `en` or `fr`.
- A machine may name an imported key with `"key": "<name>"`; without it, the default key is used.
- A machine needs `host` and `user`. Drover adds its `id`. Without a `hostKey` it asks you to check
  the machine's host key before connecting; a `hostKey` you write yourself is trusted as it is.
- An invalid file is reported with its line, and never overwritten.
- No private key and no passphrase is ever stored in it.

## Layout

| Path | Content |
| --- | --- |
| `src/` | Vue 3 interface (no terminal logic beyond xterm.js) |
| `src/backend/` | the interface's only door to the outside: Tauri commands, or preview data in a browser |
| `src/panes/` | what a tab displays; today a terminal for every kind |
| `crates/drover-core/` | SSH, device key, host keys, tmux commands; no dependency on Tauri |
| `src-tauri/` | the Tauri 2 shell: commands and events around `drover-core` |
| `scripts/` | checks and builds, the same on a workstation, the development server and CI |
| `docs/` | [architecture](docs/architecture.md), [building](docs/building.md) |

## Commands

| Task | Command |
| --- | --- |
| Install | `npm ci` |
| Interface with preview data (port 1420) | `npm run dev` |
| Application in development | `npm run tauri dev` |
| Lint, unit tests, front-end build | `npm run validate` |
| Everything CI checks | `./scripts/check.sh` |
| Linux packages | `./scripts/build-linux.sh` |
| Android package | `./scripts/build-android.sh` |
| Windows installer | GitHub Actions, workflow `installers` |

See [docs/building.md](docs/building.md) for prerequisites and disk usage.
