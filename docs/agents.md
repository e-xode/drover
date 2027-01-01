# Coding agents in a tab

A new tab opens a shell, and an agent is typed in it; the tab then carries its name for as long as
it runs in front, recognised by its command word and by nothing else. Three labels, and no other: **proven** is what a throw-away GitHub runner showed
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

**Claude Code: spoken replies.** Claude Code reports its states by itself and needs no hook for
them. To read its replies aloud, the same window writes, on your click, one file of Drover's,
`~/.claude/skills/drover/.claude-plugin/plugin.json`, which Claude Code loads as a plugin of your
account at its next start (a folder set with `CLAUDE_CONFIG_DIR` is not read). The file is in the
account's settings folder: it applies to every Claude Code of that account on the machine, and a
home folder shared between machines shares it. It holds one asynchronous `Stop` hook that runs `drover-engine said`:
the engine reads the end-of-turn event and keeps only the last reply, in memory, for a tab in free
listening. The reply of a Claude Code started by a program (`claude -p`, the agent SDK) is not
passed on; an interactive one started inside a tab is still read. Your Claude Code settings are not
edited. It works in tabs of Drover's engine, not in
`tmux`, and not when hooks are disabled. **After the engine update it needs, close every tab of the
machine and open new ones, or restart the machine**: while one tab opened before the update is
left, the old engine keeps them all. A later update offered for an engine that already gives replies
keeps your tabs open, with nothing to restart. Tried with Claude Code
2.1.358 on Linux; not tried on Windows. OpenCode: spoken replies are not supported.

**The hook of Copilot and Grok.** These agents can run a command of yours when a turn
starts, ends or waits. In the window of a machine, « Agent hooks » lists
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
