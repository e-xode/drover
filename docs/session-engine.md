# The Drover session engine

What keeps your sessions alive on a machine, what installing it changes there, and how to remove
it. Which machine gets the engine and which one uses `tmux`: [machines](machines.md).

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

## Removing the engine

On the machine (this ends the sessions it holds). Remove first the hooks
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

On a Windows PC the engine and its two console files are in `%LOCALAPPDATA%\drover-engine`
([A Windows PC](machines.md#a-windows-pc)).

## Sessions kept by tmux

A tab kept by `tmux` is a `tmux` session named `drv_<session>_<kind>_<n>`, which you
can also attach to from any terminal; Drover leaves your other `tmux` sessions out of its list.
So that a program can copy from such a tab, Drover turns `allow-passthrough` on for that tab when
it opens it. The option stays on that `tmux` window after you detach, and replaces an `off` you
had set on it; nothing else in your `tmux` changes: a program that writes a bare OSC 52 there,
without the `tmux` wrapper or `tmux load-buffer -w`, copies only if your own configuration has
`set-clipboard on`.
