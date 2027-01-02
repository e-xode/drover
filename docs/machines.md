# Machines

## What your machines need

An SSH server and the agents you want to run. Agents start from your login shell, with the setup
you already have. What keeps the sessions alive depends on the machine:

| Machine | Sessions are kept by |
| --- | --- |
| This computer (Linux x86_64 desktop; Windows x86_64 with Drover for Windows) | Drover's own session engine, with no SSH server and no network |
| Linux x86_64 server | Drover's own session engine, which Drover offers to install |
| Linux on ARM, macOS | `tmux`, which you install yourself |
| Windows x86_64 PC with its OpenSSH server | Drover's own session engine, which Drover offers to install, from Windows, Linux and Android |

The engine itself: [session-engine.md](session-engine.md).

## A remote machine

To add a remote machine, give its address and user. Drover shows one command to run on the machine: paste
the line it prints and Drover compares it for you. It then signs in with the key or the password
you chose; if the machine refuses the key, it shows the command that authorises it. Nothing is
saved until the connection works. The pencil next to a machine edits or removes it.

A machine that refuses the key is left alone until you act: Drover does not try it again until it
is started anew.
Your own attempts are not limited, so a server that bans repeated failures may block your address
if you keep trying with a key it refuses.

## Signing in with a password

In the window of a machine, **Sign in with** also offers **A password**, in place of a key. Nothing
is installed on the machine for it, and the password is sent only after the host key has been
checked.

- **Where it is kept.** In the system keychain on a computer; on Android (11 or later, with a screen
  lock) under that lock, opened once per opening of Drover with the keys, and erased by Android if
  the lock is removed; on iPhone (test version, not tried on a device) in the keychain under the
  passcode, Face ID or Touch ID, and erased if the passcode is removed. Where the device cannot
  keep it safely (a computer without a keychain, a phone without a screen lock, Android before 11),
  it stays in memory and Drover asks for it at each opening. It is never shown again and never
  written in the configuration file.
- **A refused password** is erased and never sent again by itself. The column and the terminal
  offer **Type the password**.
- **It is also erased** when you accept a changed host key, when you switch the machine to a key
  and when you remove the machine.
- **A new address, port or user** asks for the password again.
- **No answer.** If the machine twice in a row does not answer once the password was sent, Drover
  stops until you click **Retry**. The password is kept.
- **Two-step sign-in is not supported**: where the machine asks for a code, or for a key as well as
  the password, Drover says so and stops. Use a key there.
- **An expired password** is not changed by Drover: change it on the machine, then type the new one.

Not tried on a real phone, iPhone, Windows or macOS machine.

## Keys and host keys

- **Your private key is never sent.** It is kept in the system keychain, or encrypted with a
  passphrase where there is none. On an Android phone (11 or later, with a screen lock) keys are
  encrypted by the phone's Keystore and open with your fingerprint or the phone's code, once per
  opening of the application; removing the screen lock erases them (built, not tried on a phone
  yet). A Windows domain account may carry its keychain to its other
  computers. Drover never writes the key in clear.
- **Each device keeps its own list of machines.** Nothing is synchronised between your computers
  and your phone: a machine is added, with its key or password, on each device that uses it.
- **Create a key or use one you have.** Drover imports Ed25519, ECDSA and RSA keys; with a system
  keychain, a machine can also have a key of its own. On Android the file is chosen in the phone's
  file picker, for a phone with a screen lock; without one, or before Android 11, the phone uses a
  single key, created in the application under a passphrase.
- **Host keys are checked at every connection.** If one changes, Drover stops before signing in and
  lets you decide.
- **The clipboard.** A machine can write to your clipboard from the tab you are looking at, never
  read it.

## Everyday gestures

- **F11** gives Drover the whole screen, on a computer.
- **Drag a finger on a terminal** to scroll it, and flick to keep it going, on a touch screen.
- **Paste an image** and it is copied to the machine, with its path typed for you (not yet on a
  Windows machine).
- **Ctrl+Backspace** erases a word.
- **What you select is copied** when you release the button; hold **Shift** to select while a program
  uses the mouse.
- **A lost connection** keeps the last screen, says it is resynchronising and reconnects by itself,
  also when you come back to Drover. What you type while the link is down is not sent; once the
  terminal is attached again it is, even before its screen is redrawn. If it still fails after about
  20 seconds, or at once if the machine refuses, a red message offers **Retry** (**Type the
  password** where a password is refused or missing).

## Names and order on your other devices

The names you give your machines, and their order, are the same on all your devices, with nothing
to press and nothing shown about it. Nothing goes through a server of Drover's: each machine keeps
its own name and place in two small files of your account, and every device that reaches it reads
them.

- A machine that holds no name or no place is given them by the first device that reads it. The
  first device you update therefore gives its names and order to the machines it reaches, and the
  others take them.
- A rename or a move is written to the machine. Your other devices show it the next time they list
  that machine, without a notice.
- Everyone who uses the same account of a machine shares them: renaming it changes what all of them
  see.
- The first change to reach a machine wins: Drover does not write over a name or a place that the
  device has not read, except when two devices write in the very same instant. A change made while
  a machine is off is sent when Drover reaches it again, unless another device has written it
  meanwhile; the other one is then taken.
- A move of a machine that the device has never read is not kept for later: once read, the machine
  goes where the place it holds puts it, and where it holds none it takes the place it has on that
  device. A name you typed for it is kept, and is written only if the machine holds none.
- The address, the port, the user and the host key of a machine are never taken from it.
- A name is not taken if another of your machines already has it (capitals and spacing aside), if
  it is « This computer » for a machine reached over SSH, or if it holds more than 64 characters or
  invisible ones. A name you type with such characters (some emoji are built with them) stays on
  this device. The name « This computer » itself is not written until you give the computer a name.
- A Windows machine reached over SSH is shared by its session engine, from version 0.34.0. With an
  older engine, **Update the engine** appears under the machine: until you click it, everything
  works as before and each device keeps its own name and place for it. On an administrator account
  where Windows separates the two levels of rights, while an engine that an earlier version started
  with administrator rights still runs, the name and the place are read over SSH but not written
  until that engine ends. Where Windows does not separate them (the built-in Administrator, User
  Account Control turned off), they are written with administrator rights.
- « This computer » is shared on Linux and on Windows.
- Every device needs a version of Drover that shares.

The files are `~/.local/share/drover/machine/` on Linux and macOS, and `machine.name` and
`machine.rank` in `%LOCALAPPDATA%\drover-engine` on Windows. If you remove them, a device that
still has the machine writes them again.

## This computer

On an x86_64 Linux desktop, the dialog that adds a machine starts with a choice: **Remote machine**
or **This computer**. This computer needs a name only: no address, no key, no host key, and nothing
goes through SSH or the network. Its sessions are kept by the same engine, in the same file of your
home folder, installed by the same click; `tmux` is not used. It can be added once. It needs the
engine of version 0.29.0 or later: if an older one is already there, Drover says so and your click
updates it. Drover for Windows offers the same choice, with the Windows engine it carries (see
[A Windows PC](#a-windows-pc)): there the engine file goes into your local application data and
a tab runs PowerShell. On Windows it needs the engine of version 0.29.0 or later, updated by the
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

## A Windows PC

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
- **An administrator account has one list of sessions, without administrator rights**, since
  0.26.0 ([below](#an-administrator-account)).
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
[architecture.md](architecture.md). Not tried: a Windows 10 or 11 desktop, an antivirus, a real phone, a
real network, Windows on ARM, a PC without `scp.exe`; the Android package was only checked to
carry the files.
A build of Drover that does not carry the Windows engine says so and refuses a Windows machine.

### An administrator account

Windows gives an administrator two levels of rights: all of them over SSH, fewer for a program
started at the PC. The engine refuses any program of another level, so until 0.25 sessions opened
at the PC were not listed over SSH, and the reverse. Since 0.26.0 an engine started with all the
rights steps down: it starts itself again with the rights of a program opened at the PC, and waits
for it.

- Sessions opened at the PC and over SSH are one list.
- **A tab opened from another device has no administrator rights**, and neither has one opened
  from Drover for Windows run as administrator. A command that needs them is refused there.
- **Do not type an administrator password into a Drover tab.** A malicious program already running
  under your account, without administrator rights, could read or alter what you do from your
  phone, as it already can with the sessions of the PC.
- Where the rights cannot be lowered, the request fails: nothing is run with all of them instead.
- A session belongs to the side that started the engine. Where that was a connection over SSH, a
  window opened from a tab may not appear on the screen of the PC, and a network share may refuse
  it.
- **After you update the engine, restart the PC once.** Until the PC restarts, an earlier engine
  that still runs keeps being used over SSH, apart and with all the rights: **new tabs opened over
  SSH keep full administrator rights**, you see and create tabs in that engine only, and no hook
  can be read or changed. At the first connection after the restart, the two kept lists become one:
  a tab whose number is taken gets the next free one.
- Also until that restart, the earlier engine ends when its last tab is closed, and a list shown
  from it can outlive it: closing, renaming or moving a tab or a session from a list not yet
  refreshed, over SSH, can then reach the tab of the PC that has the same name. Look at a fresh
  list first.
- This applies where Windows separates the two levels: User Account Control on. A standard account
  always had one list. The account named Administrator that Windows creates is left as it was.

Not tried on a Windows 10 or 11 PC.
