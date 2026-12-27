# Drover

**Many machines, many agents, one quiet window.**

Drover is for people who run coding agents on several machines, with several sessions on each. It
keeps them all in one list: every machine, every session, one click from the terminal where the
agent is working.

![Drover: machines and their sessions on the left, the tabs and terminal of the selected session on the right](docs/images/overview.png)

## Finding your way

- **On the left, everything.** Your machines, and under each one its sessions, with the number of
  tabs they hold. A coloured dot tells you whether the machine answers; a green dot on a session
  means something moved in it during the last minute.
- **On the right, one session.** Its tabs are real terminals running Claude Code, OpenCode or a
  shell. **+** adds one; start in it whatever you need.
- **Nothing to fill in.** **+** on a machine opens a shell. Go to your project and start your agent:
  the session takes the folder's name, and the tab says what runs in it.
- **Names that suit you.** Double-click a machine, a session or a tab to rename it.
- **Your order.** Drag machines and sessions up or down; on a touch screen, use the grip.
- **Your focus.** Fold the machines you are not working on.

Nothing stops when you leave. Sessions live in `tmux` on the machine, so you can close Drover, lose
the network or change device: the agents keep working, and you find the same sessions when you come
back. Each device keeps its own list of machines.

## Restful by design

You may look at this window all day, so there is little in it: one list, one row of tabs, one
terminal, in a dark and muted palette. Colour is kept for what has a meaning.

Press **F11** and even that goes away: focus mode shows the terminal alone, in full screen. On a
narrow screen, the list and the terminal take turns; on a touch screen, a small bar adds Ctrl, Esc,
Tab and the arrows.

Small things are taken care of too. Paste an image and it is copied to the machine, with its path
typed for you. Ctrl+Backspace erases a word and Ctrl+Shift+C copies the selection. The interface speaks
English and French.

## What your machines need

An SSH server, `tmux`, and the agents you want to run. There is no Drover service to install or keep
up to date on them. Agents start from your login shell, with the setup you already have.

To add a machine, give its address and user. Drover shows one command to run on the machine: paste
the line it prints and Drover compares it for you. It then tries the key, and only if the machine
refuses it, shows the command that authorises it. Nothing is saved until the connection works. The
pencil next to a machine edits or removes it.

A machine that refuses the key is left alone until you act, and after three refusals Drover pauses
for ten minutes, so that the machine does not block your device.

### A Windows PC

Windows has no `tmux`: Drover warns, before sending a key, that sessions work on a Windows SSH server
only if it opens a WSL shell. A Linux installed in that PC with WSL can be added instead: give it an SSH server
and `tmux`, on a port of its own such as 2222, then add it in Drover with that port. This path has
not been tried yet.

## Security

- **Your private key is never sent**: it is kept in the system keychain (which a Windows domain
  account may carry to its other computers), or encrypted with a passphrase where there is none.
  Drover never writes it in clear.
- **Create a key or use one you have.** On Linux and Windows, Drover imports Ed25519, ECDSA and RSA
  keys; with a system keychain, a machine can also have a key of its own.
- **Host keys are checked at every connection.** If one changes, Drover stops before signing
  in and lets you decide.

## Platforms

| | Package | State |
| --- | --- | --- |
| Windows | installer | Tried. Released installers are code-signed. |
| Linux | `.deb`, `.AppImage` | Built; little tried so far. |
| Android | `.apk` (arm64) | An early version was built; not yet tried on a phone. Uses a single key, created in the application. |

There is no macOS version. No release is published yet: you can
[build the installers](docs/building.md) yourself.

## Configuration

Everything is in one file you can edit by hand, `~/.drover/config.json`
(`C:\Users\<name>\.drover\config.json` on Windows; the application's own storage on Android).
Close Drover, edit, start it again.

```json
{
  "settings": {
    "language": "auto",
    "terminal": {
      "fontFamily": "'Cascadia Mono', Consolas, monospace",
      "fontSize": 13,
      "scrollback": 5000
    }
  },
  "machines": [
    { "label": "Dev", "host": "dev.example.test", "port": 22, "user": "dev" },
    { "label": "Build", "host": "build.example.test", "port": 22, "user": "dev" }
  ]
}
```

- `language` is `auto`, `en` or `fr`.
- Two optional keys under `terminal`, absent until you add them: `"cursorBlink": true` makes the
  cursor blink (it keeps the processor awake while nothing happens), and `"renderer": "dom"` stops
  the graphics card from drawing the visible terminal, if it shows wrong on your machine. A version
  before 0.7.0 refuses a file that has them: remove them before going back.
- A machine needs `host` and `user`; Drover fills in its `id`. Without a `hostKey`, it asks you to
  check the machine first. A `hostKey` you write yourself is trusted as it is.
- Drover maintains `keys`, the names of imported keys. A machine uses one of them with
  `"key": "<name>"`, and the default key otherwise.
- An invalid file is reported and never overwritten. No private key or passphrase is stored in it.

## Under the hood

A Vue 3 interface with xterm.js, in a Tauri 2 shell, around a Rust core that handles SSH, keys and
`tmux`. Each tab is a `tmux` session named `drv_<session>_<kind>_<n>`, which you can also attach to
from any terminal; Drover leaves your other `tmux` sessions out of its list.

To look around without a machine, run the interface with preview data (Node.js 24):

```bash
npm ci
npm run dev
```

Then open <http://localhost:1420>.

| Task | Command |
| --- | --- |
| Application in development | `npm run tauri dev` |
| Lint, unit tests, front-end build | `npm run validate` |
| Everything CI checks | `./scripts/check.sh` |
| Linux, Android packages | `./scripts/build-linux.sh`, `./scripts/build-android.sh` |
| Windows installer | GitHub Actions, workflow `installers` |

More in [architecture](docs/architecture.md), [building](docs/building.md) and the
[changelog](CHANGELOG.md).

## Contributing and licence

Contributions are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md). Drover is released under the
[MIT licence](LICENSE).
