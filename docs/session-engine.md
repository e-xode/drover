# The Drover session engine

What keeps your sessions alive on a machine, what installing it changes there, and how to remove
it. Which machine gets the engine and which one uses `tmux`: [machines](machines.md).
The last section, [How it works inside](#how-it-works-inside), is for those who change its code.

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
  writes no terminal content to disk, and exits when its last tab is closed.
- **Sessions come back**: see [After a restart](#after-a-restart).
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
  `drover-engine` process that ends with the last of them. The new engine writes them into its
  list at the first listing, so that they come back too; one of them that you then end by `exit`
  comes back once. With a home folder shared by several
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
  its reply through (see [A Windows PC](machines.md#a-windows-pc)); in the console of Windows itself a tab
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

The engine needs `sha256sum` and a home folder where a file may be executed. Where one of them is
missing, no new session can be opened on an x86_64 Linux server; those already in `tmux` stay
usable.

## After a restart

The engine keeps a list of its tabs, in `~/.local/share/drover/sessions/` on Linux and in
`%LOCALAPPDATA%\drover-engine` on Windows, readable by your account only: the name, order (which
also says whether you hid the session), title and folder of each tab, the agent in front of it and
the identifier of its conversation. It holds no terminal content and no command line.

After a restart of the machine, a logout or a crash of the engine, the first connection from any of
your devices opens the tabs again, each in its folder. Nothing runs until then. Claude Code and
OpenCode are then started by the engine itself, without a click of yours: the connection that lists
your sessions is enough. A tab leaves the list when you close it, delete its session, or end its
shell yourself (`exit`, Ctrl+D). Closing the last tab of a session also removes whatever the list
still held of that session.

| What was in front of the tab | What the engine types when it comes back |
| --- | --- |
| Claude Code, conversation known | `claude --resume <identifier>` |
| Claude Code, conversation never used or removed | `claude` |
| Claude Code, conversation unknown, alone in its folder | `claude --continue` |
| Claude Code, conversation unknown, several in one folder | `claude --resume`, which asks you which one |
| OpenCode, the last one active in its folder | `opencode --continue` |
| Other OpenCode tabs of that folder | `opencode` |
| A shell, or any other agent | nothing |

What does not come back:

- what was on the screen, its history, and what was running in a shell;
- the options you started an agent with. Claude Code restores the model and most permission modes of
  a conversation, not `bypassPermissions` nor options such as `--mcp-config` or `--add-dir`; it may
  ask whether to resume the conversation;
- on Windows, a folder you moved to with `cd` and started no program in: PowerShell keeps that folder
  to itself, so the engine learns it from a program started there, an agent or any other, and keeps
  it once that program has ended. A program that ends before the engine looks at it (a few
  seconds) and a 32-bit program teach it nothing. Where Claude Code is run by `node.exe` (an `npm`
  install), its folder comes back but its conversation is not known;
- a tab whose folder is gone, or does not answer within 2 seconds (a network folder), opens in your
  home folder, without its agent;
- the agent of a tab you already typed in before its turn came;
- on Linux, the agent of a tab where a program your profile started still reads the terminal when
  its turn comes and 5 seconds later (a question it asks, a `tmux attach`). It stays on the list and
  is tried again the next time the engine starts, unless you move to another folder or start another
  agent in that tab. A question your profile asks with the shell's own `read`, or a program it
  replaces the shell with (`exec`), is not seen: the words go to it;
- an agent run by another account (`sudo`, `su`) or inside a container: the engine only runs, and
  only brings back, programs of your account that see the same files and processes as itself;
- tabs kept by `tmux`.

If the engine ends within a minute of opening the tabs three times in a row, a listing shows the
kept tabs without starting it for ten minutes. Opening, creating or deleting one of them starts it
at once; the shells come back without their agents.

Where the list cannot be saved (a full disk, a file that is not the engine's), the sessions go on
and Drover says so under the machine.

## Removing the engine

On the machine (this ends the sessions it holds and forgets them). Remove first the hooks
you asked for, from the window of the machine or by deleting `~/.copilot/hooks/drover.json`,
`~/.grok/hooks/drover.json` and the folder `~/.claude/skills/drover`: a hook left behind keeps
calling an engine that is gone, which does nothing.

```bash
~/.local/share/drover/engine/drover-engine stop &&
  rm -rf ~/.local/share/drover /tmp/drover-$(id -u)
```

This also removes the name and place the machine keeps for your devices
([Names and order](machines.md#names-and-order-on-your-other-devices)); on a machine without the
engine, `rm -rf ~/.local/share/drover/machine` removes them. A device that still has the machine
writes them again the next time it lists it, until you remove the machine from that device.

Nothing is removed if the engine could not be stopped. With a shared home folder, stop it on each
machine before removing the file. If the file is already gone while an engine still runs, install
it again from Drover, then remove it as above.

On a Windows PC the engine and its two console files are in `%LOCALAPPDATA%\drover-engine`
([A Windows PC](machines.md#a-windows-pc)), with the name and place the PC keeps for your devices
(`machine.name` and `machine.rank`).

## Sessions kept by tmux

A tab kept by `tmux` is a `tmux` session named `drv_<session>_<kind>_<n>`, which you
can also attach to from any terminal (a session renamed with capitals, dots, spaces or accents is
written there in another form, which starts with `t--`); Drover leaves your other `tmux` sessions out of its list.
So that a program can copy from such a tab, Drover turns `allow-passthrough` on for that tab when
it opens it. The option stays on that `tmux` window after you detach, and replaces an `off` you
had set on it; nothing else in your `tmux` changes: a program that writes a bare OSC 52 there,
without the `tmux` wrapper or `tmux load-buffer -w`, copies only if your own configuration has
`set-clipboard on`.

## How it works inside

For a contributor. The rules that bind a change are in `CLAUDE.md`; this section gives the
mechanism and the reasons behind them. The scripts, verdicts, states and daemons are described in
[architecture.md](architecture.md#the-session-engine-on-a-machine), and what a user of a Windows
PC sees in [machines.md](machines.md#a-windows-pc).

### The word typed for an agent

A tab starts the login shell, or PowerShell on Windows. For a tab of an agent, the engine then
types one word, chosen by the kind of the tab: `claude` or `opencode`, and on Windows possibly
`claude.cmd` or `opencode.cmd` instead. These four constants are the whole list of words. When the
engine restores a tab, the word is chosen by the program that was in front of it, and may be
followed by `--continue`, `--resume`, or `--resume` and a conversation identifier that is a strict
UUID (`kept::resume_words`). Nothing else is typed.

`windows_text::word_past_scripts` chooses between the two words of a kind. It looks at `PATH`,
`PATHEXT`, the files they lead to, the text of the `.cmd` file beside the agent's script
(`windows_text::single_program_of`, which reads it and never changes it) and the files of the
folder the tab opens in. Nothing of these is typed or put on a command line.

The choice is made from the engine's own environment, not from the one the user's profile makes.
So when the `.cmd` word is typed, an alias, a function, or another `claude` that a PowerShell
profile puts first on `PATH` is bypassed.

### The aliases of a PowerShell tab

`windows_text::words_behind_scripts` finds the words among `claude`, `opencode` and `opencode2`
that the engine's own `PATH` leads to a script with its `.cmd` beside it, when one of these holds:

- `node.exe` is in that folder too;
- `windows_text::single_program_of` reads the `.cmd` as running one existing `.exe` under its own
  folder.

For those words PowerShell is started with the fixed text of `windows_text::session_aliases`,
which holds the words and nothing else of the machine. That text runs after the user's profile and
decides again, in the shell itself. It aliases a word to its `.cmd`, for the session only, when the
shell still reaches that script, the policy in force refuses it, and one of the two conditions
above holds for the `.cmd`: PowerShell reads the file itself, and nothing read from it is put on a
command line. An alias, a function or a program the user put first is left in place, no execution
policy is set or bypassed, and no file is written.

### The size of a tab

A tab has one size for every client attached to it, the one of the client used last. A client is
used when it attaches, when it says its size, and when a person types in it
(`keeper::typed_by_a_person`, so that what a terminal answers by itself takes nothing). The mirror
keeps the size of each client in that order (`mirror.rs`). When a client leaves, the tab takes
back the size of the one used last among those that remain; with none left, it keeps its size. A
size the tab already has changes nothing.

The application sends a size only when it changes. Before what a person types, the engine's own
`attach` says the size of its terminal again (`platform/linux/client.rs`), so that typing also
takes the size back from a daemon that keeps the last size it was given, left running by an
update.

### The reply to a status query

The reply (`status::QUERY_REPLY`) and its guards are described in
[States](architecture.md#states). On Windows the engine cannot read whether a console echoes what
is typed. It therefore never replies when the tab's own shell is the only program in the tab, but
a program other than the shell that asks without reading is not guarded.

Nothing else is answered. The console host of the package also asks questions of its own: it was
measured not to wait for an answer to its device attributes request, and its cursor position
request waits half a second at most for the window's answer.

### Claude Code's last reply

Spoken replies need the text of Claude Code's last answer, which its `Stop` hook receives. On the
user's click the engine writes one plugin file of its own,
`~/.claude/skills/drover/.claude-plugin/plugin.json` (`hooks.rs`), with one asynchronous hook that
runs `drover-engine said`. Claude Code loads it at its next start; its settings are not edited.

`said` (`cli.rs`, `reply.rs`) reads at most 4 MiB on its input, keeps `last_assistant_message` of a
`Stop` event and nothing else, cuts it at 16 KiB, and sends it to the daemon for the tab named by
`DROVER_TAB`. It sends nothing when `CLAUDE_CODE_ENTRYPOINT` starts with `sdk`, which is a Claude
Code started by a program (`claude -p`, the agent SDK), nor a message without a letter or a digit.
An engine older than 0.32.2, listed as behind and offered the update, does not make that check:
until the user updates it, the reply of a nested `claude -p` is still read as the tab's own.
An interactive Claude Code started inside a tab is not told apart and is still read. It prints
nothing, always exits 0 and never starts a daemon. A tab keeps that text
only while the client armed it (`reply <tab> arm`), one text, the last one, in memory: `take`
returns it once and forgets it, and `off`, the tab's end and the last window detaching forget it. A
text received more than 2 s before the current finished state began is dropped. That rule does not
apply while the tab is working, and the client also takes then. The contract stays 1: words were
only added.
While one tab of an older daemon is left, that daemon keeps them all, the new ones included, and
none has a reply; `tmux` tabs have no `DROVER_TAB`.

### When a click replaces an engine

"Older than the core needs", or than it recommends, depends on what the click is for:

| Constant | Applies to |
| --- | --- |
| `engine_cli::NEEDED` | a Linux machine |
| `windows_cli::NEEDED` | a Windows engine |
| `engine_cli::CONVERSING` | this computer, on Linux |
| `engine_cli::RECOMMENDED` | the update offered with the hooks, spoken replies included (`engine_update`) |
| `windows_cli::SHARING` | every install or update on a Windows machine over SSH, the update offered in the column to share its name and place included |

`engine_cli::REPLYING` is the floor for spoken replies: an engine between it and
`engine_cli::RECOMMENDED` gives replies, and the update is offered, not required.

### An elevated engine on Windows

On an account where Windows separates two levels (`Identity::steps_down`: the process is at the
high level, `EnableLUA` is not 0 and the account is not the built-in Administrator), an engine
command of a client (`ask`, `attach`, `serve`, `hooks` and the direct requests; not `version`,
`report`, `said` or the daemon) is not carried out by the elevated process. `drover_winsys::run_lowered`
starts the same program with the same command line, waits, and ends with its exit status. The
child ends with it, through a job that a daemon can leave; where the elevated process is itself in
a job nothing leaves, no job is added and no daemon starts, as before:

- the token is a restricted copy of the elevated one (`LUA_TOKEN` and no privilege but the one
  every process has), at the medium level, owned by the user, whose new objects the user and the
  system alone may open. That is what lets a program of another logon of the same user identify the
  daemon it starts. It is checked before the child runs: medium level, Administrators for denial
  only;
- the child gets no console and three handles. A standard stream reaches it only when it is a
  pipe; a console never does, and a request whose answer would go to a console or a file is
  refused. The elevated process reads nothing from the child but its exit status;
- where any of this fails, the request is refused (`not_lowered`) and nothing is carried out at the
  high level. An elevated process starts no daemon, and a daemon refuses to start elevated.

The trust rules between a client, the pipe and the daemon are unchanged. The child stays in the
logon of the elevated process, so this is not the separation Windows makes between two logons.

While an engine started elevated by an earlier version still runs, elevated clients keep using it,
so that its sessions do not vanish; it ends with its last tab or with the PC. Hooks are the
exception: a direct `hooks` command is lowered all the same, and `hooks` asked in an elevated
`ask` conversation, like a `machine` word, which writes the name or the place of the machine, is
refused (`not_lowered`). Once that engine has ended, an elevated
conversation that was using it answers `not_lowered` rather than an empty list and ends after a
listing; the desktop application then starts another one, which steps down, and sends again only
what reads (`version`, `list`, `hooks status`): the two engines have their own tabs, and a change
meant for one must not reach a tab of the same name in the other. For the same reason the listing
made at a click, before a session or a tab is created, renamed, moved or deleted, is not sent
again: the refusal reaches the user. Over SSH every request starts
its own conversation, so nothing tells a change made from a list of the ended engine apart: until
the PC is restarted, it reaches the tab of that name in the medium one. A daemon at the
medium level that starts while no such engine holds the elevated pipe takes the elevated list
into its own (`kept::absorb`): entries go through the same validators, one already there is
skipped, one whose name is taken gets the next free number, the medium list is written before the
elevated one is removed, and a list that cannot be read or would not fit is left as it is. A
listing that starts no daemon reads both.

### The name and place of a Windows machine

A Windows machine reached over SSH keeps the name and the rank that devices share in two files
beside the engine, `machine.name` and `machine.rank`, one line each (`machine.rs`; a test runtime
with a namespace has its own). The engine reads and writes them itself, without the daemon. Their
content comes back from `drover-engine list` and from `list` in an `ask` conversation; they are
written only by a line of an `ask` conversation, and there is no command for it:

- `list` answers with `__drover_machine_account` (the computer's name and the engine's folder),
  `__drover_machine_name` and `__drover_machine_rank` before the tabs, even empty, and without them
  where a file cannot be read: the tabs are listed all the same. 512 bytes at most are read of a
  file, and of a file only;
- `machine name|rank <value> [<replaceable>…]`, tab-separated, writes one of the two files and no
  other, and answers the same three lines. A name is at most 64 characters, with no control,
  invisible or direction-override character and no space around it; a rank is a number from 1 to
  2^50; at most 9 replaceable values follow, of the same kind. The value is written only where the
  file holds nothing, that value or a replaceable one, so that a name the device has not read is
  not written over.

The application sends `machine` only to an engine of 0.34.0 or later (`windows_cli::SHARING`), and
reads the three lines of no older one. An older engine is offered the update in the column, and
works as before until the click. The contract stays 1: a word and lines were only added, and an older application skips the lines. This
computer on Windows holds the same two files, which the application reads and writes itself
(`local.rs`).

The engine refuses to write (`not_lowered`) only where `Identity::steps_down` holds
([above](#an-elevated-engine-on-windows)): on such an account, it writes them at no higher level than
medium. Where Windows does not separate the two levels (the built-in Administrator, User Account
Control off), an elevated engine writes them.

### The list of tabs

`crates/drover-engine/src/kept.rs` is the file: a header `drover-tabs 1 <starts>` and one
tab-separated line per tab. Every field is read through the validators of the protocol, a bad line
is skipped, and a file that is not a regular file of the account, is over 1 MiB or has another
header is refused and never overwritten. A line that is not text is a bad line like another. It is
written beside under another name, synced, then renamed. While a write fails, or the file is
refused, the listing carries `//unsaved|1` and `kill` answers `list_not_saved` once the tab is
closed; a `rename` that was done is answered as done. A test runtime (`DROVER_ENGINE_RUNTIME_DIR` or `DROVER_ENGINE_NAMESPACE`) has its own.

`keeper.rs` decides what is in it, and only the daemon writes it:

- `new`, `kill`, `rename`, `title` and `order` write before the reply;
- the folder and the program in front are refreshed by one thread that output wakes, at most every
  5 seconds, and that writes only on a change. An idle tab wakes nothing;
- on Linux the folder is the one of the process in front (`/proc/<pid>/cwd`). On Windows
  PowerShell does not move its own process on `cd`, but starts a program in the folder it shows:
  the folder is the one of the recognised agent, else of the direct child of the shell started
  last (`drover_winsys::folder_of`, which reads the current directory in the memory of that
  process, only of one the engine's account trusts, checked on the handle it reads, and nothing
  else), and the last one seen stays while the shell is alone. While an agent may be hidden behind
  `node` or `bun`, a tab whose conversation is known keeps its folder. It is read at that refresh and at a listing. The folder Claude Code tells wins.
  A listing of an engine that keeps no list does not replace a known folder by the home folder,
  which such an engine reports for a tab opened there;
- a shell that ends by itself removes its tab after a grace (2 seconds on Linux, 10 on Windows) if
  the engine is still there. A shell that is killed is opened again, once a minute. On Windows,
  nothing is removed or written while the session is shutting down;
- `claude agents --json` (`claude.rs`) is run, with the program already in the tab, at most every 30
  seconds and only after a Claude Code tab wrote something. It gives each conversation its process.
  It runs in its own process group (a job on Windows), ended with its answer or after 3 seconds;
- a program in front of a tab counts as an agent, and may be run, only when it is of the engine's
  account (its real, effective, saved and file system users alike), in the engine's mount, process
  and user namespaces (on Windows, of the same account and integrity level or higher), and this is
  looked at again just before it is run.

A daemon that starts opens every tab of the list before it accepts a connection, then types the
words one second apart, under the same lock as a client's input: a tab a client typed in gets none
(a terminal's own replies do not count), and on Linux the word waits, 5 seconds at most, for the
shell to be in front with no other process of its group whose standard input is the terminal or
cannot be read: a shell runs its startup files without job control, so what they start shares its
group. A tab waiting for its word keeps what is written of it until the word is typed or given up;
a typed agent then has 30 seconds to appear, one given up stays until its tab changes folder or
runs an agent. `starts` counts the restores that did not last a minute (`kept::may_start`).
Without a daemon, any request but `stop`, `report` and `said` starts one when the list is not empty; after
three short lives, `list` and `has` are answered from the file for ten minutes, and no word is typed
until a restore lasts a minute.

The listing ends with `//kept|1`. A listing without that line comes from a daemon that keeps no
list, left running by an update: the new client then writes its rows into the list
(`keeper::adopt`). It adds and changes entries and never removes one for being absent, so that a
daemon listed while it ends does not shorten the list; `kill` and `rename` sent through the client
are what remove and rename.

### The console host of Microsoft

`conpty.dll` and `OpenConsole.exe` come from the package Microsoft.Windows.Console.ConPTY. How
they are fetched, checked and carried by each build is in [building.md](building.md); how they are
placed and loaded (`drover_winsys::Host`) is in
[architecture.md](architecture.md#the-session-engine-on-a-machine).

- **Who needs them at build time**: `scripts/check.sh` and a Linux build that does not carry the
  Windows engine need none of these files. A Linux or Android build that carries it takes the
  engine and both files from `DROVER_WINDOWS_ENGINE_DIR` (`scripts/lib.sh`).
- **How a file reaches a Windows machine over SSH**: the script of `windows_cli.rs` starts the
  machine's own `scp.exe`, looked for in `%SystemRoot%\System32\OpenSSH` first, then on `PATH`.
  It then checks the file and places it. Where there is no `scp.exe`, the file goes as lines to
  PowerShell.

The Windows engine has not been tried on a real machine yet.
