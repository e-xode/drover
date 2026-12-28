# Drover

**Many machines, many agents, one quiet window.**

Drover is for people who run coding agents on several machines, with several sessions on each. It
keeps them all in one list: every machine, every session, one click from the terminal where the
agent is working.

![Drover: three machines and their sessions on the left, each marked as working, waiting or done; on the right, the Claude Code, OpenCode and Bash tabs of the selected session, with Claude Code at work in the terminal](docs/images/overview.png)

## Finding your way

- **On the left, everything.** Your machines, and under each one its sessions, with the number of
  tabs they hold. A dot tells you whether the machine answers, and each session shows what its
  agent is doing: working, waiting for you, finished or failed.
- **On the right, one session.** Its tabs are real terminals running Claude Code, OpenCode or a
  shell. **+** adds one; start in it whatever you need.
- **Nothing to fill in.** **+** on a machine opens a shell. Go to your project and start your agent:
  the session takes the folder's name, and the tab says what runs in it.
- **Names that suit you.** Double-click a machine, a session or a tab to rename it.
- **Your order.** Drag machines and sessions up or down; on a touch screen, use the grip.
- **Your focus.** Fold the machines you are not working on.

Nothing stops when you leave. Sessions live on the machine, in Drover's own session engine or in
`tmux`, so you can close Drover, lose the network or change device: the agents keep working, and
you find the same sessions when you come back. Each device keeps its own list of machines.

When the connection to a machine is lost, its terminals keep their last screen under a veil that
says so, with **Retry**; nothing you type there is sent. Drover also tries again by itself, and the
terminals come back when the machine does. The sessions of your other machines are not touched.

The computer you sit at can be in the list too, with no SSH server: see
[This computer](#this-computer).

## Restful by design

You may look at this window all day, so there is little in it: one list, one row of tabs, one
terminal, in a dark and muted palette. Colour is kept for what has a meaning.

Press **F11** and the whole of Drover takes the screen, on a computer. On a narrow screen, the list
and the terminal take turns; on a touch screen, a small bar adds Ctrl, Esc, Tab and the arrows.

Small things are taken care of too. Paste an image and it is copied to the machine, with its path
typed for you. Ctrl+Backspace erases a word. What you select is copied when you release the
button, and what Claude Code or OpenCode copies arrives in the clipboard of your computer (hold
Shift to select by yourself while a program uses the mouse); a machine can write to your
clipboard from the tab you are looking at, never read it. The interface speaks English and
French.

## What your machines need

An SSH server and the agents you want to run. Agents start from your login shell, with the setup
you already have. What keeps the sessions alive depends on the machine:

| Machine | Sessions are kept by |
| --- | --- |
| This computer (Linux x86_64 desktop; Windows x86_64 with Drover for Windows) | Drover's own session engine, with no SSH server and no network |
| Linux x86_64 server | Drover's own session engine, which Drover offers to install |
| Linux on ARM, macOS | `tmux`, which you install yourself |
| Windows x86_64 PC with its OpenSSH server | Drover's own session engine, which Drover offers to install, from Windows, Linux and Android |

### The Drover session engine

On a Linux x86_64 server the engine is required: without it, Drover opens no new session or tab
there, even if the machine has `tmux`. Nothing is installed until you click **Install the Drover
engine** for that machine: never in the background, never while reconnecting or listing sessions.
The file goes into your home folder: when several machines share that folder (a network home), one
click installs the engine for all of them, and each of them that is an x86_64 Linux server will use
it.

- **What is installed**: one file, `~/.local/share/drover/engine/drover-engine`, readable by your
  account only. No root, no service, no change to your shell profile or `PATH`. The file comes from
  inside the Drover application you installed: nothing is downloaded. The machine checks its
  SHA-256 against the one built with the application, and a copy that differs is deleted.
- **What runs**: while tabs are open, one `drover-engine` process holds them and listens on a
  socket only your account can reach, under `/tmp/drover-<uid>/`. It never listens on the network,
  writes no terminal content to disk, and exits when its last tab is closed. Sessions are lost when
  the machine restarts, as with `tmux`.
- **Scrolling** in an engine tab is the terminal's own while a program writes line after line, as
  a shell or Claude Code do: the wheel does not make a round trip to the machine. A program that
  draws the whole screen and takes the wheel (OpenCode, Claude Code in full-screen rendering)
  scrolls by itself: each notch goes to the machine and comes back.
- **Sessions already in `tmux`** stay listed and usable, before and after the engine is installed.
  New sessions and tabs open in the engine.
- **Updates**: Drover never replaces or stops an engine by itself, so that an update of the
  application cannot end your sessions. When the engine of a machine is older than Drover needs,
  Drover says so and your click replaces the file, for that machine; everything keeps working
  until then. Tabs already open stay open, kept by the engine that started them, in a second
  `drover-engine` process that ends with the last of them. With a home folder shared by several
  machines this holds only for the machine you update from: close the tabs of the others first,
  because replacing the file may stop their engine.
- **What a tab says about its program**: Claude Code, and OpenCode 2.1.0 or later, report whether
  they are working, waiting for you, finished or in error (Program Status Protocol, OSC 7501).
  OpenCode reports a failed run as failed only from 2.6.0 and with
  `"experimental": {"terminal-results": true}` in its `cli.json`, and only for a session you were
  not looking at; otherwise a failed run shows as finished, as does a cancelled one. The engine
  keeps that state, never the text that comes with it, and lists it with the tab. It is what the
  program wrote, not something Drover checked. A new tab shows no state until the first prompt you
  send to its program. **A tab on Windows shows a state with the engine of 0.10.3**, which
  brings the console host of Microsoft that lets the question `ESC ] 7501 ; ?` of Claude Code and
  its reply through (see [A Windows PC](#a-windows-pc)); in the console of Windows itself a tab
  shows none.
- **A Claude Code tab kept by `tmux`** reports nothing to Drover, so Drover asks Claude Code
  itself: while it lists the sessions of a machine that has such a tab, at most every 15 seconds,
  it runs `claude agents --json` there and keeps, of the answer, the process number, the status
  and the kind of a wait. Folders, session names and session identifiers never leave the machine.
  What this gives, and what it does not:
  - the state can be **up to about 20 seconds late**, and a short turn between two questions is
    not seen at all;
  - **done is shown only if Drover saw the work**: a turn that started and ended while Drover was
    closed, or before it was opened, shows nothing;
  - **a session that wakes up on a schedule looks finished** in between, because Claude Code
    calls it idle while it waits;
  - **nothing for OpenCode** in a tmux tab, which has no such command;
  - nothing either without `timeout` on the machine (macOS has none by default) or without
    `claude` on the `PATH` or in `~/.local/bin`;
  - Claude Code gets 3 seconds to answer and is then stopped; the listing that asked is held
    about 5 seconds at most. A question left without an answer keeps the state already shown,
    which can then be stale. After three questions that brought nothing, Drover asks only every
    10 minutes.

  Renaming, ordering or opening a session or a tab never waits for that question.

  A tab kept by the engine is never asked this way: it shows what its program reports.
- **If the file is gone while the engine still runs**, Drover says so and offers to install it
  again, which brings its sessions back.
- **If Drover says the engine refuses its folder in `/tmp`**: `ls -ld /tmp/drover-$(id -u)` shows
  its owner and rights. If it is yours, `chmod 700 /tmp/drover-$(id -u)` corrects it; if it belongs
  to another account, ask the machine's administrator to remove it.
- **To remove it**, on the machine (this ends the sessions it holds). Remove first the hooks
  you asked for, from the window of the machine or by deleting `~/.copilot/hooks/drover.json`
  and `~/.grok/hooks/drover.json`: a hook left behind keeps calling an engine that is gone,
  which does nothing and reports no error.

  ```bash
  ~/.local/share/drover/engine/drover-engine stop &&
    rm -rf ~/.local/share/drover /tmp/drover-$(id -u)
  ```

  Nothing is removed if the engine could not be stopped. With a shared home folder, stop it on each
  machine before removing the file. If the file is already gone while an engine still runs, install
  it again from Drover, then remove it as above.

The engine needs `sha256sum` and a home folder where a file may be executed. Where one of them is
missing, no new session can be opened on an x86_64 Linux server; those already in `tmux` stay
usable.

### Coding agents in a tab

A new tab starts Claude Code, OpenCode or a shell. Any other agent is typed in a shell tab; the
tab then carries its name for as long as it runs in front, recognised by its command word and by
nothing else. Three labels, and no other: **proven** is what a throw-away GitHub runner showed
with the real agent of the version named, installed from its official source and talking to a
local stand-in for the model, in a tab of the engine; **built, not proven** is written and
unit-tested but was never seen with the real agent; **not supported** is not there.

| Agent | Typed | Name on the tab | States in an engine tab | Label |
| --- | --- | --- | --- | --- |
| Claude Code | `claude` | yes | its own reports | proven, Linux (2.1.358) and Windows |
| OpenCode 2 | `opencode`, `opencode2` | yes | its own reports, from 2.1.0 | proven, Linux (2.6.7) and Windows |
| Codex | `codex` | yes | its own reports | proven, Linux (0.180.0): working, waiting for a permission, done |
| Qwen Code | `qwen` | yes | its own reports (npm install) | proven, Linux (0.33.1): working, waiting for a permission, done |
| GitHub Copilot CLI | `copilot` | yes | its own reports; a hook for a version that reports nothing | proven, Linux (1.0.129): its own reports, and the hook run by the real agent told working, waiting for a permission and done to a second tab |
| Grok Build | `grok` | yes | a hook: working, done, failed | built, not proven; waiting is not supported |
| Kimi Code | `kimi` | yes | none | name built, not proven; states not supported |
| Pi | `pi` | yes | its own reports, if it writes them here | built, not proven |
| oh-my-pi | `omp` | yes | its own reports, if it writes them here | built, not proven |
| Hermes Agent | `hermes` | yes | its own reports, if it writes them here | built, not proven |
| Mastra Code | `mastracode` | yes | none | name built, not proven; states not supported |
| Kilo Code | `kilo`, `kilocode` | yes | none | name built, not proven; states not supported |
| Qoder | `qodercli`, `qoder` | yes | none | name built, not proven; states not supported |
| Factory Droid | `droid` | yes | none | name built, not proven; states not supported |
| Devin | `devin` | yes | none | name built, not proven; states not supported |
| Cursor Agent | `cursor-agent` | yes | none | name built, not proven; states not supported |
| Antigravity | `agy` | yes | none | name built, not proven; states not supported |

Not supported for all of them but Claude Code: a state in a tab kept by `tmux`. Not supported
either: OpenCode 1.x states, and on Windows the session alias that lets a word reach its npm
script under a refusing execution policy, for the new names (type `codex.cmd`, `copilot.cmd`
and so on there). On Windows only Claude Code and OpenCode were tried; the names of the others
are built, not proven there.

**The hook of Copilot and Grok.** These agents can run a command of yours when a turn
starts, ends or waits. In the window of a machine, « States of Copilot and Grok » lists
them and writes that command only on your click, per agent:

- Copilot: the file `~/.copilot/hooks/drover.json`, on Linux and Windows;
- Grok: the file `~/.grok/hooks/drover.json`, on Linux.

`$COPILOT_HOME` is not read: a Copilot folder moved elsewhere is not found. Kimi has hooks too,
but which of its versions accept an entry without refusing their whole settings file was not
established, so Drover writes none.

The command is the engine itself, `drover-engine report <state>`, written so that it cannot
fail even if the engine is older or gone (`… >/dev/null 2>&1 || :` for `sh`, a `try` that ends
with `exit 0` for PowerShell): it reads nothing the agent gives it, prints nothing, and does
nothing outside a Drover tab. It is never
put on a tool about to run or on a permission to answer; where an agent lets a hook answer
the start or the end of a turn, printing nothing is no answer. A file that is
already there and is not Drover's is left as it is and the install is refused.
« Remove » deletes the file only if every command in it is still Drover's reporter, also when
another version of Drover wrote it, and the `hooks` folder with it when nothing else is in
it; you can also delete the file by hand, nothing else refers to it. The end of a turn also
fires in a sub-agent of these agents: a tab can say done while the main agent still works. The hook is
in the account's own settings: it applies to every tab of that account on the machine, and a
home folder shared between machines shares it. A state told by a hook is dropped as soon as the
agent reports by itself. It needs the engine of 0.13.0 on the machine: the same window offers
the update. **After that update, close every tab of the machine and open new ones**: while one
tab opened before it is left, the old engine keeps them all, without hooks and without the
new names.

### This computer

On an x86_64 Linux desktop, the dialog that adds a machine starts with a choice: **Remote machine**
or **This computer**. This computer needs a name only: no address, no key, no host key, and nothing
goes through SSH or the network. Its sessions are kept by the same engine, in the same file of your
home folder, installed by the same click; `tmux` is not used. It can be added once. It needs the engine of version 0.10.0 or later: if an older one is already there,
Drover says so and your click updates it. Machines you reach over SSH are not asked to update for
this. Drover for Windows offers the same choice, with the Windows engine it carries (see
[A Windows PC](#a-windows-pc)): there the engine file goes into your local application data and
a tab runs PowerShell. On Windows it needs the engine of version 0.10.4 or later, updated by the
same click. The Android application does not offer this choice.

What to know before you add it:

- **No confirmation from the system.** Adding this computer and opening its tabs ask for nothing
  outside Drover's own window: no key, no host key, no system prompt. Whatever drives the
  interface of Drover can therefore open a terminal on this computer, under your account.
- **The SSH agent depends on how the engine was started.** On Linux a tab gets the
  `SSH_AUTH_SOCK` that the running engine had when it started, and none if that engine was started
  from an SSH session. Opening Drover from the desktop does not change an engine that is already
  running: its tabs have the agent of your desktop session only once that engine has ended and
  the desktop has started the next one. On Windows a tab never keeps it.
- **The clipboard reaches this computer.** A program on any machine can write to your clipboard
  from the tab you are looking at. What you then paste into a tab of this computer runs on this
  computer: look at what you paste.
- **On Windows, only the nearest job is looked at.** Before it starts its background process, the
  engine reads the limits of the job object it is directly in, and refuses to start where that
  job would end the sessions with the program that started them. A job further out is not
  inspected: sessions can still end with it.

To add a remote machine, give its address and user. Drover shows one command to run on the machine: paste
the line it prints and Drover compares it for you. It then tries the key, and only if the machine
refuses it, shows the command that authorises it. Nothing is saved until the connection works. The
pencil next to a machine edits or removes it.

A machine that refuses the key is left alone until you act, and after three refusals Drover pauses
for ten minutes, so that the machine does not block your device.

### A Windows PC

Drover for Windows carries the session engine for Windows. It offers **This computer**, and it
accepts a Windows PC reached through its SSH server; in both cases nothing is installed until you
click **Install the Drover engine**. The engine file is signed by E-XODE, like the installer. A
Windows PC reached over SSH has not been tried on a real PC yet.

- **A tab is PowerShell**, the newer one (`pwsh`) where it is installed in `Program Files`, else
  Windows PowerShell. Drover labels it PowerShell. In a tab the execution policy of the PC is
  never changed or bypassed. Installing the engine on a Windows PC over SSH is another matter: its
  one script is given to PowerShell with `-ExecutionPolicy Bypass`, for that command only.
- **Typing `claude` or `opencode` in a tab.** `npm` installs an agent as `claude.ps1` beside
  `claude.cmd`. PowerShell prefers the script, and the default execution policy of Windows
  PowerShell refuses it: "running scripts is disabled on this system". Since 0.10.2 the engine
  starts the PowerShell of a tab with a few lines that, for `claude`, `opencode` and `opencode2`,
  make the word an alias of the `.cmd` file, in that tab only. What works: the word you type
  starts the agent, with its arguments, in any folder you move to. The alias is made only when
  all of this holds, checked by PowerShell itself after your profile has run:
  - the word would reach a `.ps1` file, and no alias, function or program of yours comes first;
  - the policy in force is `Restricted`, or `AllSigned` with a script that carries no valid
    signature;
  - the `.cmd` file is in the folder of that script, and either `node.exe` is there too, or
    (since 0.10.4) the `.cmd` file is exactly what `npm` writes for a package that ships a
    program: its eight fixed lines, then one line `"%dp0%\…\name.exe" %*` that names an
    existing `.exe` anywhere under that folder (for `npm`, in `node_modules`), each name of its
    path made of letters, digits, `.`, `_`, `-` and `@` and not starting with a dot, with no
    `..` and nothing after `%*`. This is the case of `@anthropic-ai/claude-code`,
    `@opencode/cli` and `opencode-ai`, whose `.cmd` files never start `node`. The file is
    read, 4096 bytes at most, and nothing of it is put on a command line.

  What does not work, and is left as it is:
  - **a `.cmd` file that starts `node` by name, without `node.exe` beside it** (an agent whose
    package ships a script and not a program, installed where the global folder of `npm` is not
    the one of `node.exe`): `cmd` looks in the current folder first, so a file named `node` in
    a project you move to would run. There the script is still refused. Type `claude.cmd`
    yourself where you trust the folder, or install the agent as a program (`claude.exe`);
  - a `.cmd` file of any other shape (another line, a second command, a redirection, `&`, a
    program named without its path), one whose `.exe` is missing, and a folder whose name holds
    `&`, `|`, `<`, `>`, `^`, `%` or `!`, unless `node.exe` is beside the file;
  - an agent whose folder only your profile adds to `PATH`: Drover decides from the `PATH` it
    was started with;
  - a `PATH` with a relative folder or a network share before the agent's folder, and a path
    that holds `[`, `]`, `*`, `?` or a backtick;
  - a tab that was already open, and a PowerShell you start inside the tab (`powershell`,
    `pwsh`): the alias lives in the first shell only;
  - a script refused for another reason (a downloaded file under `RemoteSigned`).

  The `AllSigned` case is written but not tested.

  The execution policy is neither changed nor bypassed, for the tab or for anything else: scripts
  stay refused, your profile and your files are not touched, and `Get-Alias claude` shows the
  alias with the description `Drover`. `Remove-Item Alias:claude` removes it. Through the `.cmd`
  file the arguments pass through `cmd`: quote `&`, `|`, `^` and `%` as you would there, and an
  interrupted agent may leave the question "Terminate batch job (Y/N)?". Where the policy lets
  scripts run (PowerShell 7 by default) nothing is aliased. The PowerShell of such a tab is
  started with `-NoExit -Command`; a tab on a PC with no such install is started as before.
- **A Claude or OpenCode tab made by the engine.** The interface opens PowerShell tabs only; for
  a tab of the other kinds, the engine types `claude` or `opencode` into the tab. Where
  PowerShell would reach a script for that word (the `claude.ps1` that `npm` installs), which the
  default execution policy refuses, and a `claude.cmd` sits beside it, the engine types
  `claude.cmd` instead; likewise `opencode.cmd`. That file starts `node` by name unless
  `node.exe` sits beside it, and `cmd` looks in the current folder first: so it is typed only
  when `node.exe` is beside it, when (since 0.10.4) the file is exactly what `npm` writes for a
  package that ships a program, its eight fixed lines then one line that starts an existing
  `.exe` under its folder and never `node`, or when the folder the tab opens in holds no file
  named `node`.
  The engine decides from the `PATH` and `PATHEXT` it was started with, and falls back to the
  plain word when a folder of `PATH` before the program is relative or on a network share. What
  your profile does is not followed when `claude.cmd` is typed: an alias or a function named
  `claude`, or another `claude` it puts first on `PATH`.
- **The state of a tab, and the console host of Microsoft.** With the engine come two files of
  Microsoft, `conpty.dll` and `OpenConsole.exe` (package Microsoft.Windows.Console.ConPTY
  1.25.261218001, MIT licence), placed beside `drover-engine.exe` in
  `%LOCALAPPDATA%\drover-engine`. They are the console host that Windows Terminal uses; the one
  inside Windows does not let a program and the engine exchange the question and the reply of
  the status protocol. The files are as Microsoft signed them. The engine uses them only when
  the SHA-256 of both is the one it was built with, and loads the library by its whole path.
  Where a file is missing or different, nothing is replaced: tabs run in the console of
  Windows, and show no state. To get the files back, remove what is in the way and the engine
  file, then install the engine again. A file already there is replaced only by your click on
  the update of an older engine.
  - A program gets the reply once, until you type something, and only in this console host. The
    shell of the tab is never answered: PowerShell would show the reply as typed text. A shell
    you start inside the tab is not recognised as one.
  - With no window on the tab, a program that asks the terminal what it is gets no answer, as
    on Linux.
  - After each change of the size of a tab, this console host asks the window where its cursor
    is and waits for the answer, half a second at most. Drover's window answers; over a slow
    connection the first output after a resize can be late by up to that half second.
  - Not tried on a Windows 10 or 11 desktop: the tests run on Windows Server 2022 and 2025
    with test programs that speak the protocol. On those servers, Claude Code 2.1.358 and
    OpenCode 2.x showed working, waiting for you and done, with a local stand-in for the
    model; OpenCode 1.x reports nothing and its tab shows no state.
- **This needs the engine of 0.10.3.** An older engine is shown as to update, on this computer
  and on a Windows PC over SSH, and your click replaces it and adds the two files. An engine
  that is running keeps what it was started as: close the tabs of that PC so that the new one
  takes over.

**From Linux and Android too, since 0.15.0.** Drover for Linux and for Android carry the same
Windows engine and the same two console files as Drover for Windows, and open sessions on a
Windows PC over SSH in the same way: the engine is installed at your click, in
`%LOCALAPPDATA%\drover-engine` of the account you sign in with. What differs from sitting at
that PC:

- **Where the key goes.** OpenSSH for Windows reads the keys of an administrator account in
  `C:\ProgramData\ssh\administrators_authorized_keys`, and those of a standard account in
  `%USERPROFILE%\.ssh\authorized_keys`. Drover shows both.
- **An administrator account has two lists of sessions.** Over SSH an administrator gets its
  full rights, while a program started at the PC runs with fewer. The engine keeps the two
  apart, as it refuses any program of another level: sessions opened at the PC in Drover for
  Windows are not listed over SSH, and those opened over SSH are not listed at the PC. A
  standard account has one list.
- **An image cannot be pasted** into a tab of a Windows machine yet.
- **The first install sends about 1.8 MB**, the larger file 1.1 MB in one piece that must
  arrive within 90 seconds: a connection slower than about 100 kbit/s upwards cannot install
  the engine. The files go to the PC's own `scp.exe`; where there is none, they go as text to
  PowerShell, a third larger, and that copy was seen to stop at times.
- **A console file that is damaged later is not put back** over SSH while the engine is
  current: its tabs work, without states.
- **A server that opens a WSL shell** is a Linux machine for Drover, as before.

What was tried is the core of the application, as a real Linux program beside a Windows Server
2022 (WSL 1) and as a Windows program on Windows Server 2025, against the system's OpenSSH server
and Win32-OpenSSH 10.4, with cmd, Windows PowerShell and Git Bash as default shell, for an
administrator and for a standard account: the list of what this covers is in
`docs/architecture.md`. Not tried: a Windows 10 or 11 desktop, an antivirus, a real phone, a
real network, Windows on ARM, a PC without `scp.exe`; the Android package was only checked to
carry the files.
A build of Drover that does not carry the Windows engine says so and refuses a Windows machine.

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
| Windows | installer | Tried, except what 0.10.0 adds there: this computer and a Windows PC over SSH. Released installers are code-signed. |
| Linux | `.deb`, `.AppImage`, `.rpm` | Built; little tried so far. |
| Android | `.apk` (arm64) | An early version was built; not yet tried on a phone. Uses a single key, created in the application. |

There is no macOS version.

## Download

Each version, from 0.10.1 on, is published on the
[releases page](https://github.com/e-xode/drover/releases) with these files:

| File | For |
| --- | --- |
| `Drover_<version>_x64-setup.exe` | Windows x86_64, installer signed by E-XODE |
| `Drover_<version>_amd64.deb` | Debian, Ubuntu and their relatives, x86_64, not signed |
| `Drover-<version>-1.x86_64.rpm` | Fedora and its relatives, x86_64, not signed |
| `Drover_<version>_amd64.AppImage` | other x86_64 Linux systems, not signed |
| `SHA256SUMS-windows`, `SHA256SUMS-linux` | the SHA-256 of the files above |

- **AppImage**: make the file executable before starting it,
  `chmod +x Drover_<version>_amd64.AppImage`.
- **rpm**: `sudo dnf install ./Drover-<version>-1.x86_64.rpm`.
- **Android** is not in the releases: [build the package](docs/building.md) yourself.
- **To check a download**, put the checksum file in the same folder. On Linux, a line ending in
  `OK` for the file you took:

  ```bash
  sha256sum --check --ignore-missing SHA256SUMS-linux
  ```

  On Windows, in PowerShell, the value shown must be the one of `SHA256SUMS-windows`, whatever
  the case of its letters:

  ```powershell
  (Get-FileHash .\Drover_<version>_x64-setup.exe -Algorithm SHA256).Hash
  Get-Content .\SHA256SUMS-windows
  ```

  The checksums come from the same page as the files: they tell a damaged download, not a
  replaced release. The signature of the Windows installer names its publisher, E-XODE. The
  `.deb`, the `.rpm` and the AppImage carry no signature: their checksum is all there is to check.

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

- `language` is `auto`, `en` or `fr`. With the theme, it is what the application writes itself,
  from its settings window, while it runs.
- `theme` is `night` (when the key is absent), `day`, `modernDark`, `modernLight`,
  `solarizedLight` or `custom`; an unknown word means Night. `customTheme` holds the colours of
  the custom theme: `base`, one of the five names above, then `ui` (15 colours) and `terminal`
  (21 colours, the names xterm.js uses), written in full by the settings window the first time
  « Custom » is chosen. A colour is `#rrggbb`, and `#rrggbbaa` for `overlay` only. One that is
  missing or badly written takes the value of `base`, and the settings window lists it; such a
  value, or an unknown theme word, is dropped at the next change Drover writes to the file. A
  version before this one refuses a file that has `theme` or `customTheme`: choose Night and
  remove `customTheme` before going back.
- Two optional keys under `terminal`, absent until you add them: `"cursorBlink": true` makes the
  cursor blink (it keeps the processor awake while nothing happens), and `"renderer": "dom"` stops
  the graphics card from drawing the visible terminal, if it shows wrong on your machine. A version
  before 0.7.0 refuses a file that has them: remove them before going back.
- This computer is written `{ "label": "This computer", "local": true }`, without `host`, `user`
  or `hostKey`, and only once. A version before 0.10.0 refuses a file that has it: remove this
  computer from the list before going back.
- A machine needs `host` and `user`; Drover fills in its `id`. Without a `hostKey`, it asks you to
  check the machine first. A `hostKey` you write yourself is trusted as it is.
- Drover maintains `keys`, the names of imported keys. A machine uses one of them with
  `"key": "<name>"`, and the default key otherwise.
- An invalid file is reported and never overwritten. No private key or passphrase is stored in it.

## Under the hood

A Vue 3 interface with xterm.js, in a Tauri 2 shell, around a Rust core that handles SSH, keys and
the session engine or `tmux` (`crates/drover-engine`, a static Linux binary carried inside the
application). A tab kept by `tmux` is a `tmux` session named `drv_<session>_<kind>_<n>`, which you
can also attach to from any terminal; Drover leaves your other `tmux` sessions out of its list.
So that a program can copy from such a tab, Drover turns `allow-passthrough` on for that tab when
it opens it. The option stays on that `tmux` window after you detach, and replaces an `off` you
had set on it; nothing else in your `tmux` changes: a program that writes a bare OSC 52 there,
without the `tmux` wrapper or `tmux load-buffer -w`, copies only if your own configuration has
`set-clipboard on`.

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
| Released installers (Windows, Linux) | GitHub Actions, workflow `installers`, on a version tag |

More in [architecture](docs/architecture.md), [building](docs/building.md), the
[privacy policy](docs/privacy.md) and the [changelog](CHANGELOG.md).

## Contributing and licence

Contributions are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md). Drover is released under the
[MIT licence](LICENSE).
