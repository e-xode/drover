# Drover

A desktop and mobile client to run coding agents on your own machines. Register a machine, open a
session on it, and start Claude Code, OpenCode or a shell in tabs. Sessions live in `tmux` on the
machine: closing the application, losing the network or switching device does not stop them.

Private repository. Targets: Linux, Windows, Android.

## How it works

- **Machines** are reached over SSH with a key generated on the device. The private key is kept in
  the system keychain, or encrypted with a passphrase where no keychain is available (Android). It
  is never written in clear and never leaves the device.
- **Host keys** are shown for comparison when a machine is added, stored, and checked at every
  connection. A changed host key stops the connection before anything is sent.
- **Sessions** are groups of tabs. Each tab is a `tmux` session on the machine, named
  `drv_<session>_<kind>_<n>`; the application lists them, attaches a terminal and detaches on
  close. `tmux` must be installed on the machine; `claude` and `opencode` are started from the
  user's login shell.

The machine needs nothing from Drover: an SSH server, `tmux`, and the agents you want to run.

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
