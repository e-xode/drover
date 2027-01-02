# Drover

[![Checks](https://github.com/e-xode/drover/actions/workflows/checks.yml/badge.svg?branch=main)](https://github.com/e-xode/drover/actions/workflows/checks.yml)
[![Installers](https://github.com/e-xode/drover/actions/workflows/installers.yml/badge.svg?event=push)](https://github.com/e-xode/drover/actions/workflows/installers.yml)
[![Linux repositories](https://github.com/e-xode/drover/actions/workflows/linux-repository.yml/badge.svg)](https://github.com/e-xode/drover/actions/workflows/linux-repository.yml)
[![Latest release](https://img.shields.io/github/v/release/e-xode/drover)](https://github.com/e-xode/drover/releases/latest)
[![Licence: MIT](https://img.shields.io/badge/licence-MIT-blue)](LICENSE)

**Many machines, many agents, one quiet window.**

Drover is for people who run many agents on many machines. It
keeps them all in one list: every machine, every session, one click from the terminal where the
agent is working.

**[drover.e-xode.net](https://drover.e-xode.net/en)** presents Drover, with screenshots.
**[Download the latest release](https://github.com/e-xode/drover/releases/latest)** for Windows,
Linux and Android, or [install from the Linux repositories](#try-it).

![Drover on a computer, in its demonstration: five machines and their sessions in one list, marks on those working, waiting or failed, and the terminal of a Claude Code session waiting for an answer](docs/images/demo.png)

## Why

One agent in one terminal is easy. Five machines with four sessions each is not: terminals pile
up, SSH windows drop, and you no longer know which agent is waiting for you.

Drover exists to hold as many machines, and as many agent sessions on each, as you care to run,
in an interface that stays simple: one list, one row of tabs, one terminal. Little on screen,
colour only where it means something, and a design made to be looked at all day.

## What you get

- **Every machine and session in one list**, each session one click from its terminal.
- **What each agent is doing, at a glance**: working, waiting for you, finished or failed, on the
  tab, the session and the machine.
- **Sessions that outlive the window.** Close Drover, lose the network, change device: the agents
  keep working, and the same sessions are there when you come back. After the machine restarts,
  they are opened again.
- **Nothing to fill in.** **+** opens a shell on the machine; go to your project and start your
  agent. The session takes the folder's name, and the tab says what runs in it.
- **Real terminals**, built for fluid scrolling, with copy on select and an image you paste
  copied to the machine, its path typed for you (not yet to Windows machines).
- **Remote machines over SSH, and the computer you sit at**, side by side: Linux, macOS and
  Windows machines.
- **Your order, your names, your colours**: drag, rename, fold; five themes and one you draw
  yourself; English and French.
- **A phone-sized layout**, with a bar for Ctrl, Esc, Tab and the arrows on touch screens.
- **Keys that stay yours, or a password**: the private key is never sent, neither a key nor a
  password is ever written in clear, and the host key of a machine is checked before anything is
  sent to it
  ([keys and host keys](docs/machines.md#keys-and-host-keys)).
- **Voice**: dictate, talk hands-free and hear Claude's replies, through your device or a server of
  yours ([what is sent](docs/privacy.md)).
- **Free listening on one tab**: hold the mic for two seconds; each sentence is sent after a
  silence, until you tap the mic.

## On mobile

<p align="center">
  <img src="docs/images/iphone-list.png" width="260" alt="Drover on an iPhone: every machine and its sessions in one list, with a mark on those waiting for you">
  <img src="docs/images/android-session.png" width="260" alt="Drover on Android: a Claude Code session in a tab, in its terminal">
</p>

Every machine and session in your pocket: the whole list, then one tap to the terminal where the
agent is working. Android is released; the iPhone version is in development. Shown in the built-in
demonstration, with invented machines.

## The Drover session engine

Sessions have to live on the machine, or they would end with your connection. Drover brings its
own engine for that: a small program in your home folder, installed only when you click, with no
root, no service and nothing listening on the network. It keeps the tabs, their history and the
state each agent reports. Where the engine does not exist yet (macOS, Linux on ARM), `tmux` keeps
the sessions instead.

What it installs, what runs, how to update or remove it:
[docs/session-engine.md](docs/session-engine.md).

## Agents

Type an agent in a tab, and the tab carries its name:

Claude Code · OpenCode · Codex · GitHub Copilot CLI · Qwen Code · Grok Build · Kimi Code · Pi ·
oh-my-pi · Hermes Agent · Mastra Code · Kilo Code · Qoder · Factory Droid · Devin · Cursor Agent ·
Antigravity

Claude Code, OpenCode, Codex, Qwen Code and GitHub Copilot CLI also tell Drover what they are
doing, live. What each agent shows, and how it was tried: [docs/agents.md](docs/agents.md).

## Try it

**Windows and Android**: take the installer (`.exe`) or the Android package (`.apk`, arm64) from the
[releases page](https://github.com/e-xode/drover/releases/latest). Android is also
[on Google Play](https://play.google.com/store/apps/details?id=net.e_xode.drover).

**Linux** (x86_64): add Drover's repository once, and updates come with your system's.

Debian, Ubuntu, Mint and their relatives:

```bash
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://e-xode.github.io/drover/drover.gpg | sudo tee /etc/apt/keyrings/drover.gpg > /dev/null
echo "deb [arch=amd64 signed-by=/etc/apt/keyrings/drover.gpg] https://e-xode.github.io/drover/apt stable main" | sudo tee /etc/apt/sources.list.d/drover.list
sudo apt update
sudo apt install drover
```

Fedora and its relatives:

```bash
sudo curl -fsSLo /etc/yum.repos.d/drover.repo https://e-xode.github.io/drover/drover.repo
sudo dnf install drover
```

Then add a machine and press **+**. Arch Linux, plain packages, checksums and how to remove the
repository: [docs/install.md](docs/install.md). There is no macOS application yet.

To look around first, without any machine: while none is added, the application offers
**Try without a machine**, a demonstration with invented machines and prepared answers.

From the sources, the interface also runs with preview data (Node.js 24):

```bash
npm ci
npm run dev
```

Then open <http://localhost:1420>.

[docs/install.md](docs/install.md) lists the packages of each system and how to check a download.

## Going further

- [Website](https://drover.e-xode.net/en): features, download and help, in English and French.
- [Machines](docs/machines.md): what a machine needs, adding one, keys and host keys, everyday
  gestures, this computer, a Windows PC.
- [The session engine](docs/session-engine.md): install, update, removal, sessions kept by `tmux`.
- [Agents](docs/agents.md): names, states and the optional hooks, agent by agent.
- [Configuration](docs/configuration.md): the one file behind the settings.
- [Roadmap](docs/roadmap.md): what is planned.
- [Architecture](docs/architecture.md), [building](docs/building.md),
  [privacy policy](docs/privacy.md), [changelog](CHANGELOG.md).

## Support

Drover is free and MIT licensed: every feature, and none is reserved for sponsors. If it serves
you, you can [sponsor it on GitHub](https://github.com/sponsors/e-xode).

## Contributing and licence

Contributions are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md). Drover is released under the
[MIT licence](LICENSE).
Drover is published by [E-XODE](https://www.e-xode.net/en/products/drover).
