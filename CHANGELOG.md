# Changelog

All notable changes to Drover are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.35.2] - 2027-01-02

### Changed

- iPhone test version: the key of the device and the passwords of your machines are now kept in
  the iPhone keychain and open with Face ID, Touch ID or the passcode. Without a passcode, a
  passphrase is still asked. A key already under a passphrase moves to the keychain the next time
  you type it. Importing a key file is not offered yet. The screens and the privacy text about the
  key and the passwords speak of this device and of Face ID, Touch ID or the passcode. Not tried on
  a real iPhone.
- iPhone test version: Drover now keeps its data folder (machines, settings, keys) out of the
  device and iCloud backups, so that a restored iPhone starts from scratch, as on Android. Not
  tried on a real iPhone.

### Fixed

- On a computer, when Claude Code asks a question and you are on « Type something else », you can
  now dictate your answer: the mic was greyed there. The words are put in the answer and not sent;
  you send them with Enter. Only a dictation you start on that line goes there. Not on a touch screen
  yet. Free listening still sends nothing while
  Claude Code waits. Checked against the dialog of Claude Code 2.1.358, not tried on a Windows
  computer.
- On Android, cancelling the fingerprint or phone code prompt while changing a machine's password no
  longer erases the password kept before.

## [0.35.1] - 2027-01-02

### Changed

- iPhone test version: the keys of the voice services are kept in the iPhone keychain instead of
  being lost when Drover closes; they have to be typed once again.
- iPhone test version: removing Drover and installing it again now starts from scratch, as on
  Android. The iPhone keeps what an app stored in its keychain after the app is removed, so Drover
  erases it at the first launch after a new installation. The first launch after this update does
  the same once: a voice service key typed into an earlier test version has to be typed again. Not
  tried on a real iPhone.

### Fixed

- On Android, the check of « Stop when I speak » could say that Drover heard its own voice although
  you stayed silent. With it on, a reply read on the phone's speaker, and the check, now play like a
  call, which the phone can remove from what its microphone hears: the volume keys then set the call
  volume, and the voice may sound like one. Android gets one more permission, to change audio
  settings, without a question. The message of a failed check now says that a voice was heard,
  Drover's, yours or a noise. Run the check again. Not tried on a phone.
- Cancelling the system prompt while the first key was created, then removing the screen lock, no
  longer leaves Drover unable to create a key. A phone already stuck that way gets out by setting a
  screen lock again. Not tried on a real phone.
- A key already in the system store is no longer written over by the one moving there from a
  passphrase file. On Android, a phone where the key was replaced with 0.35.0 or earlier while that move was
  still pending stays on its passphrase: the new key works, the move is refused.
- A store that locks just after saving a key no longer reports the replacement as failed.

## [0.35.0] - 2027-01-02

### Added

- Sign in to a machine with a password instead of a key. It is kept in the system keychain (under
  the screen lock on Android) and never shown again. A refused password is forgotten and never
  retried by itself. It is also forgotten when you accept a changed host key. Where the device
  cannot keep it safely, it is asked at each opening. Two-step sign-in is not supported. Not tried
  on a real phone, iPhone, Windows or macOS machine.
- A version before 0.35.0 cannot read the machine list once a machine signs in with a password:
  set it back to a key before going back.

### Changed

- The Linux package pages and, on Windows, the links of Drover's entry in the installed programs
  give drover.e-xode.net as Drover's website.

## [0.34.0] - 2027-01-02

### Added

- The names of your machines and their order are the same on all your devices, for machines reached
  over SSH and for « This computer », with nothing to press. Each machine keeps its own name and
  place: one that holds none is given those of the first of your devices that reads it,
  so the first device you update gives its names and order to the machines it reaches. A rename or a
  move is written to the machine, and reaches your other devices without a notice. Drover does not write over a name or a
  place the device has not read, except when two devices write in the very same instant.
- Your devices take the names and the order the machines hold, in place of the ones they had.
  Everyone who uses the same account of a machine shares them: renaming it changes what all of them
  see.
- A Windows machine reached over SSH is shared once its session engine is 0.34.0 or later. With an
  older engine, « Update the engine » appears under it: until you click, everything works as before
  and each device keeps its own name and place for it.
- On a Windows administrator account, the engine writes the name and the place without
  administrator rights. Where Windows does not separate them (the built-in Administrator, User
  Account Control turned off), it writes them with those rights.
- Linux and macOS machines need no engine update. Not tried on a real phone, computer or Windows
  machine.

### Changed

- A folded machine shows only its line, with no message and no update offer, a changed host key
  included: they appear when it is opened, and a rename, a move or a new session that fails on it opens it.
- A session you hide is now hidden on every device that reaches the same machine: it is kept on the
  machine, with the order of the sessions. What you had hidden on a device is sent to its machine the
  first time Drover lists it there, which hides again what another device has shown since. No engine
  update is needed.
- A hidden session gives no « waiting », « failed » or « finished » notice and keeps no terminal open
  off screen, as before, now on every device.
- Update every device: an earlier version shows the hidden sessions, at the end of its list, and
  moving a session or a tab there shows them again everywhere.
- A hidden session of a machine that cannot be reached can no longer be hidden or shown until it
  answers again.
- Not tried on a real phone, computer or Windows machine.

## [0.33.0] - 2027-01-02

### Changed

- The settings are made of shorter pages. « Voice » is now two entries, « Dictation » and « Spoken
  replies ». Each keeps its own server, with its own address and key, on a page of its own, and
  nothing is shared between the two.
- Transcripts, the last exchange, the privacy policy and the licences open in the same window; the
  back button returns one step.
- « Notifications » uses switches, and so does the window of a machine. The agent hooks of a machine
  are on a page of their own.
- Typing another server address while a key is saved changes nothing by itself: Drover says that the
  change erases the key, and does it only once you confirm.
- In a group of choices, the arrow keys of a keyboard choose.
- The README and the installation notes no longer carry test remarks beside each system.
- The window of a machine says what the machine needs only while you add it. A newer engine that
  spoken replies need is named on the « Agent hooks » line instead of opening the list by itself.
- Not tried on a real phone, on a real computer, on Windows or with a screen reader.

## [0.32.5] - 2027-01-02

### Changed

- « Last exchange », under the reply settings, now splits « Claude's turn »: the turn itself, how
  long Drover then took to notice it had ended, and how many tries it took to fetch the reply when
  the first one was not enough. Not tried on a real phone, computer or speech server.
- With « Online », a long first sentence of a reply is now cut at its first comma, semicolon or
  colon when that leaves two parts of a suitable length, so the voice starts sooner. Not tried with
  a real speech server.

## [0.32.4] - 2027-01-01

### Added

- Free listening sends a sentence after 1.5 seconds of silence instead of 2; the settings offer 1,
  1.5, 2 or 3 seconds, per device. The phone's speech service may stop sooner.
- On Linux with speakers, « Stop when I speak » works after « Check the speakers »: Drover cancels
  its own voice, and for that reads what the computer plays while it listens, in memory only.
  Speakers plugged into a headphone jack may be taken for a headset: they are then neither checked
  nor echo cancelled.
- The settings show how long each step of the last exchange took, until free listening ends.

### Changed

- With « Online », a reply is read from its first sentence while the rest is prepared, and is
  prepared while a noise delays it. The connection stays open between calls during free listening,
  and closes after one minute unused; a call that fails on it is sent once more. In free listening,
  only 0.3 s of the silence after your last words is still sent.

  Nothing of this was tried on a real computer, a real phone or a real speech server.

## [0.32.3] - 2027-01-01

### Added

- « Stop when I speak », off until you turn it on, in the settings of spoken replies: in free
  listening, Drover listens while a reply is read, and your voice stops it. The detection stays on
  the device. With « Online », what you say goes on as a sentence, with the last 1.5 seconds held;
  with the phone's speech service, the first words are lost. On Windows and Android, and on Linux
  with a headset only: with speakers there, the settings say to use a headset or the button.
- On speakers, « Check the speakers » reads a sentence first, with the microphone listening on the
  device: your voice stops the reading only after that check passed for that voice and that output.
- If the first sentence after an interruption sounds like the reply being read, even two words of
  it, it is not sent nor kept among your transcripts, and readings are no longer watched until free
  listening restarts.
- The settings say what happened to the voice detection during the last reading.

  Nothing of this was tried on a real Windows computer, on a real Linux computer or on a real phone.

### Changed

- Not said in 0.32.2, which already does it: with spoken replies on, opening the window of a
  machine reads the agent hooks of that machine, to offer its engine update.

## [0.32.2] - 2027-01-01

### Fixed

- The reply of a Claude Code started by a program inside a tab, `claude -p` for example, is no
  longer read aloud as the tab's own. This needs « Update » in the window of the machine, without
  closing your tabs. An interactive Claude Code started inside a tab is still read.
- A reply that is only a dash or dots is no longer read, and no longer takes the place of one that
  waits.
- A slow or lost connection, or one bad reading of the hooks, is less likely to lose a reply or to
  stop the reading.
- The notice shown when a turn gives no text to read no longer supposes that another device took
  it.

  The whole path was not tried with a real Claude Code, nor anything on Windows or on a phone.

## [0.32.1] - 2027-01-01

### Fixed

- Claude's replies read aloud were often lost without a word: a reply that arrives late or while
  Claude already works again is now read, and Drover says when none reached this device.
- Replies are now read even while Claude has a task running in the background.
  Neither fix was tried on a real phone.
- While a tab is working, a reply from a Claude Code started inside it may be read before the tab's
  own, and with « Online » its text goes to your speech server.

## [0.32.0] - 2027-01-01

### Added

- **Claude's replies read aloud** in free listening, off by default: Settings, Voice, « Who
  speaks », your device's voice or an online service, on phone and computer. It needs the click
  « Install » for Claude Code in the window of the machine, which updates the engine there and
  writes Drover's own plugin in `~/.claude/skills/drover/`; then close every tab of that machine
  and open new ones, or restart it. The microphone is closed while the voice speaks. Code blocks
  and tables are not read. Tried on a phone with its own voice; not on Windows or with an online
  service. OpenCode: not supported.
- **Your transcripts of the last 24 hours**: Settings, Voice, Transcripts. Copy one, or
  erase all. They stay on the device.
- **Two settings for a dictation**, in Settings, Voice: stop after a silence of 3, 6 or 10
  seconds, and record for 2, 5 or 10 minutes at most. Where the online service refuses a long recording,
  Drover says so. Not tried on a phone or with a server.
- **Free listening on one tab**: hold the mic, or the dictation shortcut, for two seconds on a tab
  of Claude Code or OpenCode. Each sentence is then sent by itself after 2 seconds of silence, never
  while the agent waits for an answer, and listening goes on until you tap the mic. Tried on a
  phone; not on a computer.
- **A « Sounds » page in the settings**: all sounds on or off, then one by one, each with a button
  to hear it.
- **A short beep when a dictation starts recording**.
- **The application logo in « About »**.
- **Tooltips in the colours of the theme**.
- **The demonstration shows the views of the application**: five invented machines with their
  sessions and states, a permission to answer, adding and editing a machine, every settings page
  and full screen, all simulated. Not tried on a phone or in a built application.
- **A « Model » field for voice to text « Online »**, optional: for services that ask for one, such
  as OpenAI or Groq. Left empty, nothing changes. Not tried with a real service.

### Changed

- **A hold acts without letting go**: on a tab of Claude Code or OpenCode, free listening starts
  while your finger or the mouse button is still down. Where a hold does that, a short press of the
  dictation shortcut dictates from the moment you release the keys.
- **A dictation sent online can last five minutes**, instead of two, and up to ten where
  you choose so.
- **New sounds** for a message sent, dropped or not sent, and for free listening stopping without
  you, softer than before.
- **« My server » is now « Online »**, for voice to text and for spoken replies: the address can be
  any service you choose, yours or not.
- **Settings, Voice**: the note that says where your voice goes now sits right under the
  address of the online service, or under « This phone », instead of at the bottom of the page.

### Fixed

- **The demonstration no longer records towards an online service**: on an Android phone set to « Online », its microphone sent the sound there. It now opens only where your setting and
  the demonstration's are both « This phone ».

### Removed

- **The hands-free mode started by a keyword**: free listening replaces it, without any keyword. The
  keyword detector and its French model leave the Linux, Windows and Android packages, and a phone
  erases the copy of the model it had unpacked.

## [0.31.0] - 2026-12-31

### Fixed

- **On a phone, the send arrow sends after you hid the keyboard**: after a dictated message, tapping
  in the terminal then hiding the keyboard left it ready to come back, and the arrow brought it back
  instead of sending. A hidden keyboard now stays hidden until you tap the terminal or « abc ».
- **The send arrow stays while a message is unsent**: it is greyed while the prompt cannot be seen,
  instead of disappearing.

Not tried on a real phone before this release.

## [0.30.0] - 2026-12-31

### Added

- **The stop button breathes while you are being recorded**: a soft disc grows and shrinks behind
  the square. Under reduced motion it stays still.
- **A moving line while your words are transcribed** by « My server »: a thin line glides along the
  top of the bottom bar until the text arrives. It stays off when the device asks for less motion.

### Fixed

- **A tap a little above the send arrow sends**, instead of opening the keyboard. A finger that
  slides there sends nothing. Not tried on a phone.
- **The send arrow stays while you correct a dictated message.** Typing a correction used to take it
  away for good, which showed once the keyboard was closed. It now stays until the message is sent
  or erased. In hands-free, a message you touch is no longer sent by itself: send it with the arrow.

### Not tried

- Nothing of this version was tried on a phone or on a computer before its release. The tap above the
  send arrow was reproduced and checked in a headless browser only.

## [0.29.0] - 2026-12-31

### Added

- **Select, copy and paste with your finger, on a touch screen**: press and hold a word in a terminal to
  select it (a web address is taken whole), move the two handles to adjust, then « Copy » or
  « Paste ». On a blank spot, « Paste » alone. While text is selected the screen stands still, so
  what you see is what you copy, and what arrived meanwhile is shown when the selection closes. A
  copy of several lines drops the side borders of a frame. Paste puts the clipboard at the cursor
  and adds no Enter of its own; in a tmux tab, a program that does not take a paste as one block can
  receive its line breaks as Enter, as with a paste on a computer. While output is held, the send
  arrow, Enter (on the answers or on the on-screen keyboard) and the digits of the answers only close
  the selection: do it again to send. A copy asked by a program in the held output does not replace
  what you copied.
- **Voice to text, on the computer and on the phone**: Settings has a « Voice to text » page.
  Who transcribes is « Off », « This phone » (a phone's own speech service) or « My server », a
  transcription service of yours, reached over HTTPS at the address you type with your key. It is
  off on a computer until you choose it; a phone starts with its own. The key is kept in the system
  keychain (on Android, encrypted on the phone) and is never shown again; after a refused key,
  nothing is sent until a new one is saved. Off, there is no microphone anywhere.
- **A microphone on the computer**: under a Claude Code or OpenCode tab, the input line of the phone
  with its mic and send arrow. Ctrl+Shift+D does the same as the mic, and can be changed in
  Settings, Keyboard. With a server, the words are written once you stop, which can take about as
  long as you spoke; a cross drops them meanwhile.
- **Hands-free on one tab**: hold the mic of a Claude Code or OpenCode tab for a second and confirm.
  Drover then waits for a keyword (« ok majordome » by default, or « majordome » or « ok
  capitaine », chosen in Settings), recognised on your device with a French model carried by the
  application. After the keyword and a sound, speak: after 3 seconds of silence the words are sent
  to the agent, without a touch. Ending with « annule » (or « annuler » alone, or after « non » or
  « finalement ») drops them; nothing is sent while the agent waits for an answer, when its state
  cannot be read, when its input is in shell mode or when they start with « ! » or « / », and Drover does not listen while the agent's
  input already holds text. Words cut by an error of the transcription or by hiding or
  minimising Drover are dropped. Sounds say what was heard, sent, dropped or not sent. The mode pauses while another tab
  is on screen and stops when Drover is hidden or minimised, or after 30 minutes without the
  keyword; on a computer, switching to another window does not stop it. Anyone near the device can trigger it. The text your server returns is sent without review. The application is larger by about 50 MB.

### Changed

- **A new icon hides a session**: a pen gate in place of the closed eye, and the open gate shows it
  again.
- **A new application icon**, a pair of horns over a prompt, also on the key screen and in the loading mark of a terminal.

The voice and the selection were tried on one Android phone with a test build. Not tried: a real
microphone on Windows or on Linux, stopping hands-free when the window is minimised, and the two
fixes below on a real Windows PC.

### Fixed

- **Windows: after a restart of the PC, a tab comes back in the folder you worked in**, no longer
  in your home folder. A new session starts in the home folder and you move with `cd`: the engine
  now takes the folder of the program you start there (Claude Code, OpenCode or any other), and
  keeps it once that program has ended. « + » opens in it too. A `cd` followed by no program is
  still not seen: PowerShell keeps that folder to itself. A 32-bit program is not read.
- To read that folder, the engine now reads, in the memory of a program of your account that runs
  in one of its tabs, the folder that program is in, and nothing else.
- **A terminal no longer stays at the width of a phone once the phone has left.** A tab takes the
  size of the device used last: when the phone leaves it, the tab takes back the size of the
  computer, and typing on the computer takes it back while the phone is still there. Opening a tab
  on a device gives it that device's size; watching it afterwards does not.

Each machine needs one click to update its engine. Both fixes are done by the engine, and an
engine already running keeps the old behaviour, for new tabs too, until its last tab is closed or
the machine restarts. Until then, on a Linux machine reached over SSH, typing already brings the
size of your terminal back; leaving the phone does not. The folder fix works from the second
restart after the update: the first one still uses the old list. Not tried on a real phone and PC,
nor on a real Windows PC.

## [0.28.0] - 2026-12-30

### Added

- **The column of machines and sessions can be made wider or narrower**, on a computer: drag its
  edge, from 240 to 480 pixels, the terminal always keeping at least 480. Double-click, or Enter
  with the edge focused, goes back to 280; the arrow keys move it by 8, Home and End go to the
  limits, Escape gives up a drag. The width is remembered on this device. The terminal is laid out
  again once, when you let go. At its narrowest, « Add a machine » drops its plus sign. A narrow
  window, as a phone held upright, does not change; a phone held sideways or an Android tablet
  gets the edge too.

### Changed

- **More of a session's name shows**: the bin and the eye take less width, also on a computer with
  a touch screen. The pointer left on a name shows it whole, and on a machine's name its full name
  with its address.

Not tried on Windows, nor with a terminal drawn by the graphics card (WebGL).

## [0.27.0] - 2026-12-30

### Added

- **The demonstration can be opened from the settings**, with your machines added: General, « Open
  the demonstration », then « Leave » in the banner. It removes and changes nothing: the terminals
  are detached while you are in it, what runs in them goes on, and no machine is asked anything. On
  a phone, leaving may show the unlock sheet again, as a new start would. A dictated text still
  waiting to be pasted is lost, as when Drover is closed. Not tried on a phone nor in an
  application built for a computer.

- **Android: your words appear while you dictate.** With the mic of Drover, what the phone has
  understood so far is shown in grey where you type, and may change as you go on. It is only shown:
  the text is still pasted once, at the end, without Enter, and the back button leaves nothing.
  It takes three lines at most: of a long text you see the end, behind « … ».
  Nothing is shown when the input is not on screen (history scrolled back, a menu or a question of
  an agent), nor with a speech service that gives no words before the end; the speech window of the
  phone is unchanged.

Not tried on a phone: neither the words the speech service of a real phone sends while you speak,
nor their place over a real terminal. The place of the cursor was checked in the input of Claude
Code 2.1.358 on Linux; OpenCode and the other agents were not tried.

### Changed

- **The five themes are redone to be comfortable all day, and three have a new name and new
  colours**: Modern dark is now Ember, Modern light is Sage, Solarized light is Paper. A settings
  file that names an old one opens the new one. A custom theme keeps the colours written in it,
  including one started from a renamed theme.
  - Night keeps its look; five of its sixteen terminal colours that were hard to read (red, blue,
    magenta, grey and bright red) are lighter.
  - In Day, Ember, Sage and Paper, the terminal now raises a text colour to a contrast of 7 with
    its background (4.5 before). This also applies to a custom theme started from one of them.
  - **An agent already running keeps its colours until you restart it.**
  - A version before this one does not know Ember, Sage and Paper: it shows Night.

- **A session's state has its own column, before its name**, as on a machine's line. The bin and
  the eye take the place of the tab count, in room kept for them: nothing moves or changes width
  any more under the pointer or the keyboard. The bin turns red under the pointer.

## [0.26.0] - 2026-12-30

### Fixed

- **One list of sessions on a Windows administrator account.** Sessions opened at the PC were not
  listed from your phone or another computer over SSH, and the reverse. Both now use the same list.
  The engine reached over SSH gives up its administrator rights to do so.

### Changed

- **Tabs opened on a Windows PC over SSH no longer have administrator rights** (once the engine
  is updated and the PC restarted, see below), nor do those of Drover for Windows run as
  administrator. Do not type an administrator password into a tab: a
  malicious program already running under your account, without administrator rights, could read
  or alter what you do from the phone, as it already can with the sessions of the PC.
- Windows engines below this version are listed as to update. **Update, then restart the PC
  once.** Until the PC restarts, an earlier engine that still runs with all the rights keeps being
  used over SSH: **new tabs opened over SSH keep full administrator rights**, you see only the
  sessions of that engine, and the hooks of Copilot and Grok cannot be read or changed. After the
  restart the two lists become one.
- Also until that restart, the earlier engine ends when its last tab is closed, and a list shown
  from it can outlive it. Closing, renaming or moving a tab or a session from a list not yet
  refreshed, on your phone or another computer, can then reach the tab of the PC that has the same
  name.
- Where the rights cannot be lowered, the request is refused and Drover says so.

The Windows tests of the repository ran on Windows Server 2022 and 2025 runners, where User
Account Control is on. On both, a tab was opened the way a program at the PC opens one, then used
over SSH: it had no administrator rights. Nothing was tried on a real PC: no Windows 10 or 11, so
neither the real pair of rights of a desktop session and an SSH one, nor PowerShell, the console
host or the sign-in of Claude Code in a lowered SSH session, nor a session surviving the end of the
connection that started it, nor the merge of the lists after a real restart, nor Windows 11's
Administrator protection, nor a PC with User Account Control turned off.

Claude Code 2.1.358 and OpenCode 2.7.0 started in tabs of a lowered session, over SSH, on a
Windows Server 2025 runner: each drew its first screen and reacted to a key, without administrator
rights. No account was used there, so signing in and a real request were not tried.

## [0.25.0] - 2026-12-30

### Added

- **The microphone can be tried in the demonstration.** On Android, the demonstration now has the
  mic: tap it, speak, and the words go into the invented prompt line; the send arrow sends them and
  a prepared answer comes back. The dictation is the phone's own, so its speech service may process
  the audio, but no machine is contacted and the text stays in Drover. Leaving the demonstration
  while it records stops the recording. A computer has no mic there, as elsewhere.

### Changed

- The demonstration's banner reads « Demonstration: invented machines »: the microphone is real.
- In the demonstration, a long input wraps over several lines instead of showing only its end, and
  an OpenCode tab draws OpenCode's prompt box instead of Claude Code's.

This was tried in a headless Chromium with emulated touch, against a stand-in for the phone's
dictation. It was not tried on a phone: neither the permission sheets, nor real speech reaching the
line, nor the microphone indicator after leaving, nor the box being recognised at the phone's own
width and font size or after rotation, nor a phone without a speech service or offline.

## [0.24.0] - 2026-12-30

### Added

- **Sessions come back after a restart.** The session engine keeps the list of its tabs on the
  machine. After a reboot, a logout or a crash, the first connection from any of your devices opens
  them again with their names, order, titles and folders, and Claude Code and OpenCode take up their
  conversations. There is nothing to press. A tab goes only when you close it, delete its session or
  end its shell. What was on the screen, running commands and the options an agent was started with
  do not come back. Update the engine of each machine: until then, its sessions end with a restart
  as before.
- **Delete a session.** A trash button on a session stops all its tabs, after a confirmation.

### Changed

- Every machine and this computer ask for the engine of this version, which keeps the sessions.
- A renamed session keeps what you type: capitals, dots, spaces and accents. A name with many of
  them is shorter than 32 characters; one that is too long is refused. An older Drover shows such a
  session under a coded name starting with `t--`, and sessions renamed before keep their dashes until
  renamed again.

Tried with stand-in agents, on Linux in a container, with the engine and its shells stopped by
signals. On Windows, the engine's tests ran on Windows Server 2022 and 2025: after its process is
forced to stop, a tab comes back with its name, title, order and folder. Not tried: a real reboot or
logout; resuming real Claude Code or OpenCode conversations; on Windows, starting an agent again in
a restored tab, and a sign-out or shutdown. `--continue` and `--resume` are those of the current
Claude Code and OpenCode.

## [0.23.0] - 2026-12-30

### Changed

- **On a phone, a bar under the terminal holds the keys, the mic and the send arrow.** It is the
  same on every tab and keeps its height: the button that opens the keys is at its left, the mic and
  the arrow at its right, drawn larger. The answers to an agent's question show in it, and nothing is
  drawn over the agent's prompt any more. The terminal is 3 to 4 rows shorter. The mic stays there
  over a menu, a full-screen program or a history scrolled back, but nothing dictated is pasted
  there: the text is kept and goes in once the prompt of Claude Code or OpenCode is back or, in any
  other tab, once the full-screen program or the history is left. In a tab kept by tmux that is not
  an agent's, a full-screen program cannot be told from the shell, as before. A text dictated for
  Claude Code or OpenCode never goes into anything else: if the agent leaves the tab, it stays kept,
  until it is closed or other words are dictated there. The notice of a kept text now says why it
  waits, and closing it drops the text. The arrow shows only when the prompt is on screen.
- **Tabs on a phone: the ones out of sight show.** The close button is on the open tab only, a side
  of the tab bar that holds more tabs fades, and the number of tabs at the right opens their list,
  with the state of each, its close button and a new tab. An amber dot on the number says that a tab
  out of sight waits for you. To close another tab, open it first or use the list.

A computer's layout does not change. This was tried with preview data in a headless Chromium with
emulated touch. It was not tried on a phone, nor with a real Claude Code or OpenCode session.

## [0.22.0] - 2026-12-30

### Added

- **A dictation language, apart from Drover's.** In Settings, General, on a phone that dictates,
  choose English or French for what you say, whatever language Drover is shown in. On the first phone
  tried, the automatic detection of 0.21.0 did not work: with Drover in English, French spoken still
  came out as English. On a phone whose speech service ignores the automatic request, choose the
  language there. "Automatic" keeps what 0.21.0 did.

The setting was tried with preview data in a headless Chromium with emulated touch. It was not tried
on a phone.

## [0.21.0] - 2026-12-29

### Added

- **Send what you dictated without opening the keyboard.** On a phone, once your words are in the
  prompt of Claude Code or OpenCode, an arrow appears at the right of the prompt and the mic moves
  beside it; a tap sends. The arrow goes away as soon as you type or press a key in the terminal.
  Nothing is sent to an agent known to be waiting for an answer, nor to one whose state could not be
  read; an agent that reports no state, or a tab that has shown none since Drover started, is not
  checked. The arrow does not know what another device
  did to the prompt: it may stay and send what is there now, with OpenCode even once the prompt was
  emptied, with Claude Code when Drover did not see it empty, as for a tab that was not on screen.

### Fixed

- **A dictation is no longer pasted when the machine's engine stops answering.** Drover took a tab
  whose states could not be read for one that was not waiting. The text is now kept, for a tab that
  has reported its state before, until the states can be read again.
- **Android: dictation follows the language you speak, not only the phone's.** With Drover's language on
  automatic, from Android 14, Drover asks the phone's speech service to tell which language is spoken,
  among the phone's preferred languages, French and English, and to switch to it: French spoken with
  Drover in English came out as wrong English. Where the phone has its own recognition with those
  languages installed, the in-app recording uses it instead of the usual speech service. Where the service fails on that request, Drover asks
  again as before. After such a failure, or two dictations in a row that hear nothing, Drover asks as
  before until it is restarted. A language chosen in Drover, and Android 13 or earlier, work as they did.

The send arrow was tried with preview data in a headless Chromium with emulated touch. Nothing here
was tried on a phone or with a real Claude Code or OpenCode session: whether a speech service follows
the language request at all, and how well it then recognises, is not known yet.

## [0.20.0] - 2026-12-29

### Changed

- **Coming back to Drover no longer opens on an error.** The last screen stays readable under a small
  "Resynchronising…" card while Drover reconnects by itself; nothing shows when it takes less than half
  a second. The red message, "Retry" and "offline" in the list now come only when the machine still does
  not answer after 20 seconds, or at once when it refuses. A tap on "Retry" shows the card right away.
  A terminal that does not attach, or stays blank, for 20 seconds gets the red message and "Retry".
- **Drover checks the connection as soon as you return.** When the window shows again, the network comes
  back or a computer wakes, each remote machine is asked for a sign of life and reconnected if none
  comes within 3 seconds; a connection that is sending an image or the engine, or in the middle of a
  change (a tab or a session created, renamed, moved or closed), is left alone. A link lost while
  Drover is hidden is not retried until you are back.
- **A line tells you when something you typed may be lost.** If you typed just before or during a cut,
  Drover asks you to check the screen. Nothing is kept or sent a second time.

Tried with preview data in a headless Chromium with emulated touch, and the connection check against the
test server of the Rust tests: not on a phone, not with a real machine or network, not with a real Claude
Code or OpenCode session, and not in the Windows or Linux application.

## [0.19.1] - 2026-12-29

### Fixed

- **"Retry" on a frozen terminal shows what it did.** When the machine still could not be reached,
  the attempt failed within milliseconds and the card looked untouched. "Reconnecting…" now stays
  long enough to be seen, a line says when the machine still does not answer, and a failed tap no
  longer pushes the next automatic try further away. Tried with preview data in a headless
  Chromium with emulated touch, not on a phone nor with a real machine.

## [0.19.0] - 2026-12-29

### Fixed

- **"A key for Drover?" no longer comes back once you chose your own keys.** On Android, opening
  Drover more than 30 seconds after unlocking the phone made it forget that choice. It is now kept
  until a Drover key exists, created or imported from Settings, even while the key storage does not
  answer.
  If the choice was already forgotten, the screen shows one last time. Not tried on a phone.

- **The mic is there on a Windows machine.** Claude Code draws its prompt as `>` there, which
  Drover did not take for a prompt, so no mic was placed. Tried with a copy of that screen in a
  unit test, not from a phone on a Windows machine.

### Removed

- **The ten-minute pause after three refused connections.** It gave no countdown, did not count the
  time a phone spent asleep, and closing Drover was the only way to end it sooner. A refused machine
  is still left alone until you act, and a late failure of an earlier request no longer cuts that
  short. Each machine saved with a refused key is tried once at each start, several on one server
  included. A server that bans repeated failures may block your address if you keep trying.

### Added

- **Try Drover without a machine.** While no machine is added, a link on the first screen and in the
  empty list opens a demonstration: invented machines, sessions in several states, and prepared
  answers to what you type. A banner says that nothing is real and leaves it. The demonstration
  contacts no machine, opens no web page, and changes neither your settings, your keys nor your
  machines. Dictation and adding a machine are not part of it. Tried in a headless Chromium: not on
  a phone, nor in the Windows or Linux application.

### Changed

- **Dictation stays in Drover on Android.** Tap the mic and speak: it becomes a red square, in the
  same place and only while it listens. Tap the square and the text goes into the prompt, without
  Enter. Pauses do not end it; a long silence or five minutes does, and the text is kept. Changing
  tab, opening the list of sessions or a window of Drover, or leaving Drover also stops it and keeps
  the text; the back button discards it.
  - Drover now asks for the microphone, the first time you tap the mic. If you refuse, or if the
    phone cannot listen inside an application, dictation uses the phone's speech window as before.
  - The phone's speech service does the listening and may send the audio to its publisher. Drover
    receives the text only.
  - Tried with preview data in a headless Chromium with emulated touch, the phone's side imitated.
    Not tried on a phone: neither the recording, the permission dialog, pauses and punctuation, nor
    the speech window it falls back to.

## [0.18.1] - 2026-12-29

### Fixed

- **The mic on a phone takes the tap.** It acts as your finger leaves it, after a long press too,
  and no longer moves while your finger is on it: a screen drawn in between could move it, and the
  tap then went to the terminal, which opened the keyboard instead of the dictation. A word still
  being composed by the keyboard could lie over the button and take the tap the same way; it no
  longer does.
- **A dictation that gives nothing says so.** A line reads that nothing was heard, or that the speech
  service did not answer when it closes within a second. Closing it yourself after that says
  nothing.

### Changed

- **The mic is part of the prompt.** A flat icon, without circle or frame, inside the input of Claude
  Code (both of its renderers) and OpenCode, at its right end, on the lowest row whose end is free.
  It hides rather than cover what is written, on a menu, while you read the history, and on a screen
  of theirs it does not recognise: it no longer goes to the bottom right of the terminal. In a shell
  or another agent's tab it sits at the end of the cursor's row when that is free, except over a
  full-screen program in a tab kept by Drover's engine.
- **The red button that interrupted an agent is gone.** Esc is in the keys opened from the tab bar,
  and in the answer row while an agent waits for you.

Tried with preview data, screens recorded from Claude Code 2.1.358 with both renderers and screens
captured from OpenCode 2.6.7, in a headless Chromium with emulated touch: not on a phone, not with
an on-screen keyboard, not with the Android speech service, not with OpenCode 1.x.

## [0.18.0] - 2026-12-29

### Added

- **Links written in a terminal open.** Ctrl+click on a computer, a tap on a touch screen (which
  opens no keyboard): plain `http` and `https` addresses, over several lines too, and the links a
  program declares with their own text. A program that follows the mouse does not receive that click.
  An address the terminal wrapped over several rows opens directly. When the address is not written
  that way on screen (hidden target, lines a program broke itself, a name in another alphabet), a
  dialog shows it in full, with its host, before it opens; for broken lines it also offers the
  address of the touched line alone, since the join can be wrong. An address a program broke inside
  a margin or a frame is not joined: the piece you touch opens as written. Addresses of this computer
  or of a local network open like any other. Other schemes, user names in
  an address and invisible characters are refused. An address at the top of the screen that may have started above it, one with concealed text, or text of a colour
  barely different from its background, is shown in that dialog first; so is every address of a tab where a
  program changed the terminal's colours, and one longer than the rows Drover joins. The dialog's
  buttons ignore a tap for half a second. Drover may therefore ask the system to open any
  `http` or `https` address, where it could only open the pages of its « About » page. Tried with
  preview data in a headless Chromium: not on Windows, in the Linux application, on a phone, nor with
  the system browser of any of them.

### Changed

- **One input on a phone: the agent's own prompt, with the mic at its right.** The "Type here…"
  field under the terminal is gone. Tap the prompt to type, as in the terminal. The mic sits at the
  right of the prompt of Claude Code and OpenCode, and moves above it when what is typed comes under
  it; on any other screen (menu, shell, scrolled history, another agent) it stays at the bottom right
  of the terminal. Tapping it opens no keyboard.
  - A dictated text is put into the terminal of the tab where you tapped the mic, without Enter (a
    program that does not take pasted text as one block, a pager or a one-key question, acts on it
    as on typing). One that has to wait cannot be read or cancelled meanwhile. You
    no longer read it over in a field first: it reaches the machine at once, and the program acts on
    it when you press ↵. If that tab waits for your answer, has lost its connection or, for an
    agent that reports states, if they cannot be read, the text is kept and put in afterwards; a
    line says so. A prompt that ignores pasted text and that the agent
    has not reported still loses it.
  - While an agent works, a stop button sits beside the mic. While it waits for you, the mic is
    hidden and a row under the terminal holds 1, 2, 3, ↑, ↓, ↵ and Esc. A digit chooses that answer at once, and
    2 is often "yes, and do not ask again"; after an answer the keys ignore a tap for half a second. The mic first stays where
    it was, inactive, until your finger is up and half a second more, so that a tap meant for it
    does not reach the question. An agent that draws its question before Drover learns of it may
    still have moved the mic.
  - The button of the other keys moved to the right of the tab bar.
  - Tried with preview data and screens captured from Claude Code 2.1.358 and OpenCode 2.6.7 in a
    headless Chromium with emulated touch: not on a phone, not with the Android speech service, not
    with OpenCode 1.x.
- **Machines and sessions are dragged like tabs.** The item lifts and follows the pointer, the
  others slide aside and its place is drawn; the list scrolls near its edges and Escape puts the
  item back. A machine is carried as its header and session count; a session stays in its machine.
  The six-dot grip is gone: on a touch screen, keep a finger still on a machine name or a session,
  then drag; a finger that moves first scrolls. Alt+Up and Alt+Down move a focused session, or a
  machine from a button of its header. Tried in a headless Chromium with preview data, with
  emulated touch: not on a real Windows computer, in the Linux application or on a phone.

### Fixed

- A second reordering of the sessions made while the first was still being written no longer
  flashes or falls back to the earlier order.
- On a touch screen, dragging a finger scrolled Claude Code very slowly. In a tab kept by Drover's
  engine, one line of finger travel now sends it one wheel report instead of one for three lines.
  Other tabs keep one for three, tmux moving five lines on each. Short swipes in the same direction
  now add up. Not tried on a phone.

### Not tried

- On a real phone, with the Android speech service or keyboard, on Windows, in the Linux
  application, with any system browser, or with OpenCode 1.x. What is above was tried with preview
  data and captured screens only.

## [0.17.0] - 2026-12-29

### Added

- **An input line under the terminal on a touch screen, with its microphone.** Write or dictate
  there, read it over, then send: the text is pasted into the terminal as one paste, then Enter.
  While the tab waits for you, the text is inserted without Enter; on an agent tab the states are
  read again just before sending. A prompt the agent has not reported, or an agent that reports
  none, can still receive the Enter. The line grows up to five lines over the terminal, which keeps its size. Each
  tab keeps its own unsent text, in memory only. Typing in the terminal works as before.
  - At the left of the line, a button unfolds the row of keys: Esc, Ctrl, Tab, Shift+Tab, the four
    arrows and Enter. The row is folded at first, and remembered apart for agent tabs and shell
    tabs. Tapping Ctrl puts C, D, R, O, B, L, Z in its place without opening the keyboard; "abc"
    opens it for another letter. A new set of keys ignores taps for half a second.
  - While an agent works and the line is empty, a stop button sends one Esc. While it waits for you,
    the line holds Esc, the two arrows, Enter and a pencil that brings the field back. The line does
    not change under your finger, while the field holds text or while the keyboard is open: a dot
    then marks the button of the keys. Shell tabs and agents that report nothing keep the field.
  - On Android, the microphone opens the speech service of the phone and puts the text in the line,
    never sending it by itself. Drover asks for no microphone permission.
  - An armed Ctrl key is now filled with the accent colour, and acts on the first letter typed even
    when the phone's keyboard holds it in a word being composed. A digit or an accent typed while it
    is armed is dropped; Enter, a word and a paste go through.
  - A choice prompt that ignores pasted text also ignores what is inserted while it waits, and the
    states are refreshed every few seconds: a prompt that has just appeared may not be known yet.

- **Drag the tabs of a session to reorder them.** The tab lifts and follows the pointer, its
  neighbours open its place, and that place is drawn. On a touch screen, press and hold a tab, then
  move it; a quick swipe still scrolls the tab bar. With the keyboard, Alt + Left or Right moves the
  focused tab one place.
  - The order is kept on the machine that runs the session, as the order of the sessions is: another
    device shows it at its next list, and it lasts as long as the session. An earlier Drover
    that reorders the sessions of that machine puts the tabs back in the order they were created.
  - Tried with preview data in a headless browser and in the test container only: not on Windows, in
    the Linux application or on an Android phone.

- **A notice when a session needs you and is not on screen.** When a session starts waiting for
  you, fails or finishes, one notice shows its state, its name and its machine, and for a wait what
  it waits for (permission, answer, sign-in). It never shows anything of the terminal.
  - It sits in the sidebar, above "Add a machine", and covers no terminal. On a phone, where the
    sidebar is hidden, it is a line under the tabs; the terminal gives it that line while it is
    there, so the program in it is resized when it comes and when it goes.
  - A click opens the session on the tab concerned and unfolds its machine; the cross closes the
    notice. It leaves by itself after 8 seconds, 5 for a session that finished, and at once when
    its state no longer holds. The state mark stays in the sidebar.
  - One notice at a time: several sessions are counted in it, and the click opens the most urgent
    (failed, then waiting, then finished).
  - No notice for the session on screen, for a hidden session, for a machine that does not answer,
    when Drover starts or when a list is read again without a change.
  - Settings, "Notifications": each of the three states has its switch, and the notices as a whole.
    The window of a machine can mute it; a muted machine has a mark after its name. These choices
    are kept on this device, not in `config.json`.
  - "System notification" is listed there as coming soon and cannot be turned on yet: Drover shows
    nothing outside its window, and nothing while it is minimised or closed. It makes no sound.
  - Nothing new runs at rest: a notice comes from the list Drover already reads every 5 seconds,
    and one timer runs only while a notice is shown.
  - Notices follow the states, so an agent that reports none causes none. Tried with preview data
    in a headless browser only: not with a real agent, nor on Windows, in the Linux application or
    on Android.

### Changed

- A state that a program in a terminal reports there is shown within about a second: the sessions of
  that machine are read again at once instead of at the next 5-second read, at most once a second.
  States reported by a hook still come with the 5-second read.
- On a touch screen, arriving on a session keeps the terminal's focus without opening the on-screen
  keyboard; a tap on the terminal opens it.

### Fixed

- On Android, the back button of the phone closed the application: it now closes the open dialog or
  panel first, then goes from a session to the list, and leaves the application only from the list.
- On a touch screen, a terminal could not be scrolled: dragging a finger now scrolls it, with
  momentum, and a drag no longer opens the keyboard. A program that follows the mouse, or one on the
  alternate screen, receives what a mouse wheel would send it.
- On Android, the on-screen keyboard covered the bottom of the terminal, where an agent's prompt is:
  the application is now resized above it.
- While dictating or composing text on a phone, the text being composed wraps inside the terminal
  instead of running off the screen on one line.
- Tapping a key of the key bar or another tab while text was being composed lost that text: it is
  now sent first.

Not tried on a phone: the input line, the microphone, the keys, finger scrolling, the back button
and the resize above the keyboard. They were tried with preview data in a headless browser; the
Android code of the microphone and of the resize is only compiled by the build. Sending two lines
as a paste then Enter was tried with Claude Code 2.1.358, not with OpenCode or another agent.

## [0.16.2] - 2026-12-29

### Fixed

- On Android, adding a machine with a key file failed with « This file cannot be read. » once the
  machine's identity was trusted: Drover forgot the chosen file when it left the form. The same
  happened after going back a step, or after cancelling the removal of a machine.

Not tried on a phone.

## [0.16.1] - 2026-12-29

### Fixed

- **The Android package is in the release.** 0.16.0 was published without it: the check of its
  signature could not read what the signing tool now writes, and refused a package.
  Not tried: the signing job with the release key before this release (it only runs on a version
  tag; its new lines were tried with build-tools 37.0.0 and throw-away keys), and the package on
  a phone or an emulator.

## [0.16.0] - 2026-12-29

### Changed

- **Drover's identifier is `net.e-xode.drover`**, after the domain of its publisher, E-XODE; it was
  `dev.exode.drover`. An update from 0.15.0 keeps everything:
  - at its first start, before anything else is opened, Drover renames its data folder to the new
    name: `~/.local/share/net.e-xode.drover` on Linux, `%APPDATA%\net.e-xode.drover` and
    `%LOCALAPPDATA%\net.e-xode.drover` on Windows. The passphrase-protected key, the record of
    where the key is kept and what the interface remembers (folded machines, hidden sessions) come
    with it. A folder already in use under the new name is never replaced. A folder that cannot
    be renamed (a program still holds it) is tried again for two seconds; after that Drover runs
    this once on the folders of the earlier name, exactly as 0.15.0 did, and tries again at the
    next start: it never starts empty;
  - the keys in the system keychain do not move: their entries keep the name `dev.exode.drover`.
    Moving a private key from one entry to another could fail half-way; a name nobody sees is
    not worth that;
  - machines and settings (`~/.drover/config.json`) and the sessions of this computer (engine,
    socket or pipe) never depended on the identifier;
  - the Windows installer replaces the installed version in place, and the Linux packages keep
    their name. Installers and packages now name E-XODE as publisher, where they said `exode`.
  - The Android package is `net.e_xode.drover` (a package name takes no hyphen). No Android
    package was published under the earlier name.
  - **On Windows, when the installer offers to uninstall the installed version first, leave
    "Delete the application data" unticked** in the uninstaller of 0.15.0 (it is unticked by
    default): ticked, it erases the data folder before 0.16.0 can take it over, as it would
    before any update. The keys kept in the system keychain are not in that folder.
  - Not tried on a real Windows or Linux desktop: the renaming is covered by unit tests, the
    installer's behaviour was read in its template. Going back to 0.15.0 afterwards would start
    it without its data folder.
- **The state marks move in one manner.** A mark that moves shows its whole shape in grey, the
  grey of the tab counters, and takes its colour, which is the text colour of the theme for a
  working tab.
  - Working: the three pebbles light up from the bottom one, then go out in the same order, the
    first lit being the first out, and rest grey for a moment before starting again. They no
    longer disappear.
  - Waiting for you, and failed: a stroke runs along the shape and gives it its colour, amber or
    red; once whole it returns to grey from where the stroke began, and starts again. A failure
    already seen stays red and still.
  - Finished: when a tab finishes while its mark is on screen, the sprout is drawn once, in a
    little over two seconds, then stays as before, white until seen and grey afterwards. It is
    not drawn when Drover opens, when a list is read again or when a machine is unfolded.
  - With reduced motion asked from the system, nothing moves and each mark is whole in its
    colour. Nothing runs when no such mark is shown or when the window is hidden.
  - Smooth motion costs more than the jumps it replaces. Measured in a headless browser on the
    development server with about ten marks on screen, the main thread of the page goes from
    0.2 % of a core to 0.6 % when only working marks move, their fade being left to the
    compositor, and to 2.3 % when waiting or failed marks are drawn; it stays at 0.03 % when
    none moves. Not tried on Windows, in the Linux application or on Android.

- **Drover's own key is optional, and start-up says what is true.** The first screen asks
  "A key for Drover?" once: create one, or continue with your own keys. The choice is kept and the
  screen does not come back.
  - When the system keychain (or Drover's storage) holds a Drover entry that cannot be read as a
    key, most likely left by a creation that did not complete in a version before 0.10.2, the
    screen no longer says "The stored key cannot be read" in front of every start: it says that
    Drover has no usable key, "Continue with my keys" is the first button, and that choice is
    kept too. Continuing writes and deletes nothing: the entry stays where it is until you ask
    for a Drover key, created or imported, which takes its place after a confirmation that says
    that, if the entry was a key, machines that accepted it will refuse Drover.
  - When the storage of the key does not answer (most often a locked or stopped system
    keychain), the screen says so, without red, and offers "Retry" and "Continue without
    Drover's key" only: nothing there creates or replaces a key. That choice lasts until Drover
    is closed, and remote machines cannot connect meanwhile.
  - A key behind a passphrase is asked for as before; "Continue without the key this time" is
    now a button, and the start-up screen no longer offers to replace that key.
  - A machine set to Drover's key when there is none says so under its name, without red, with
    "Choose a key" and "Create Drover's key". A locked key or a storage that does not answer
    stays red, and so does any failure of a machine that has its own key.
  - A choice to skip made in an earlier version is kept. If the application's own storage is
    cleared, the screen shows once more and nothing else is lost.
  - If a key appears while the start-up screen is importing over such an entry, nothing is
    imported: the machines are listed at once and a window says that Drover already has a key.
  - Tried in the preview interface and by the unit tests only: not on a real system keychain,
    and not on a computer that holds such an entry.

- **The settings window keeps one size, with its families at the left.** General (language),
  Appearance (theme), Keyboard (shortcuts) and Drover's key each have their page; only the page
  scrolls, and choosing a theme no longer makes the window grow or shrink. Up and down move
  between families, and between themes, which apply as they are reached; Escape closes and gives
  the focus back to the settings button. In a window narrower than 760 px and on a phone, the
  window fills the screen: the list of families with their current value, then the page, with a
  back arrow.
- **The custom theme is edited beside the application, not over it.** With "Custom" chosen,
  "Edit the colours" closes the settings and opens a panel on the right edge, without a veil:
  the column, the tabs and the terminal are the preview. The 36 colours are in three parts
  (Interface, Terminal, 16 colours), and the sixteen are also shown together on the terminal
  background. On a phone and in a narrow window the panel is a sheet over the lower half. The
  panel covers the terminal and does not resize it; keys typed in the terminal still go to its
  program. "Done", or Escape in the panel, closes it.
  - Reaching "Custom" for the first time starts it from the theme in use when the settings were
    opened, not from a theme passed over with the arrows. Once a colour was edited, "Started
    from" asks before it replaces the 36 colours; after the answer the keyboard focus returns
    to "Started from", so Escape still closes the panel.
- **The settings button shows a gear** instead of two sliders, at the same place.
- Tried in the preview interface, in Chromium on Linux, in French and English, with Night and
  Solarized light: not on Windows, not on a phone, and not in the Linux application.

### Added

- **Android: keys open with the fingerprint or the phone's code, and a machine can have its own
  key.** Built, not tried on a phone yet: nothing below ran on a device or an emulator.
  - On Android 11 or later with a screen lock, Drover's key and the keys you import are encrypted
    by a key of the Android Keystore. Drover asks for your fingerprint or the phone's code once
    per opening of the application, for all keys; not at all when it is opened within 30 seconds
    of unlocking the phone, and never for a reconnection. Creating a key or saving a machine with
    a new key later than that asks again. No passphrase is typed any more.
  - A key file is chosen in the phone's file picker, machine by machine as on a computer, or as
    Drover's own key. Drover asks for no storage permission, reads only the chosen file, once, and
    keeps its own copy. The private key never reaches the interface.
  - A phone that already has a key under a passphrase keeps it: after the next unlock with the
    passphrase the key is copied under the screen lock, and the passphrase is no longer asked.
    The passphrase file is deleted at a later opening, once the key has been read back from the
    phone's storage. The key stays the same. If the move fails, the settings say so, the
    passphrase stays and the next unlock tries again.
  - Removing the screen lock makes Android erase these keys. Drover then says so, keeps the
    machines listed and recreates nothing by itself: a new Drover key has to be authorised on each
    machine, and a machine that had its own key gets its file chosen again. This also works
    when the lock was removed while Drover was open, without closing the application.
  - A phone without a screen lock, or before Android 11, keeps the passphrase and a single key;
    the screen says that a lock removes the passphrase.
  - The Android package gains the normal permissions `USE_BIOMETRIC` and `USE_FINGERPRINT` (its older
    name, declared by Android's biometric library) and one transparent activity, from the official
    Tauri biometric plugin, and no other permission.
  - Not tried: everything on a real phone, among which whether the phone's Keystore keeps the key
    in secure hardware, a face unlock that Android classes as weak (Drover then asks to unlock
    again with the phone's code), real file pickers and the names they give, adding a fingerprint, changing the code.
    PEM and PuTTY files picked on a phone go through the same reader as on a computer; only
    OpenSSH files are in the automatic tests of that path.
- **Linux: repositories for apt, dnf and pacman, so that Drover updates with the system.** Each
  release rebuilds three signed repositories on <https://e-xode.github.io/drover/> from the `.deb`
  and the `.rpm` of the last three releases; the commands are in
  [docs/install.md](docs/install.md). They work once the repository is live: it is published
  only after its signing key exists, and the first publication has not run. Proven with a
  repository built by the same script and a throw-away key, in containers: install of 0.14.0 then
  update to 0.15.0 with `apt` (Debian 13, Ubuntu 24.04), `dnf` (Fedora) and `pacman` (Arch), and
  the refusal of a repository signed by another key. Not tried: the workflow itself and GitHub
  Pages.
- **Android: the package is in the release.** A version tag builds the Android package (arm64),
  signs it with Drover's release key and attaches `Drover_<version>_arm64.apk` and
  `SHA256SUMS-android`, when the repository holds that key; without it, or when the Android build
  fails, the release is published without Android, never with a test key. A test package of
  0.15.0 or earlier carries the earlier identifier: the new one installs beside it and starts
  empty. Remove the old one once your machines accept the new key. Proven: the signing step, on the 0.15.0 test package with a
  throw-away key, and its refusals. Not tried: a release run with the key, and the package on a
  phone.
- **Arch Linux: a recipe for the AUR**, `drover-bin`, that a release will publish by itself.
  Dormant: the AUR accepted no new account on 2026-12-29. The recipe is on the repository site
  meanwhile, and builds with `makepkg` (tried in an Arch container).
- The `.deb` and the `.rpm` carry an AppStream description (`net.e_xode.drover.metainfo.xml`), so
  that software centres show Drover with its text and its screenshot.
- **Settings, "Drover's key".** One line says whether Drover has a key (none, created, locked,
  keychain not answering) with one button: create it, show its public key, unlock it or retry.
- **Settings, "About".** A fifth and last page of the settings: the version, the MIT licence, the
  source code, how to contribute or report a problem, the release notes of the version, the
  publisher, the privacy policy and the licences of Drover and of its components. Nothing is added
  to the working screen.
  - The four links open the browser of the system, through the Tauri opener plugin, new in the
    application. The interface may ask for these addresses only: the repository, its
    `CONTRIBUTING.md`, the release notes of a version (`releases/tag/v` followed by three numbers)
    and the page of Drover on `www.e-xode.net`, in English or in French. It may open no file, no
    folder and no other address. Drover itself makes no request to these sites;
    `docs/privacy.md` says what a click does.
  - The privacy policy and the licences are read from the application, without the network.
  - Not tried in an installed application: this version was checked in the preview and by the
    tests only, so the opening of the browser on Windows, Linux and Android is built and not tried.
- **Hide a session from the left column without closing it.** A closed eye takes the place of the
  tab count while a row is under the pointer or holds the keyboard focus (on a touch screen it
  sits, dim, at the end of each row): one click and the row leaves the column. The session stays
  open on its machine with its tabs and programs; nothing is sent to the machine.
  - A line "2 hidden" under the machine says they exist. A click unfolds them: a click on one
    opens it and leaves it hidden, its open eye puts it back at its place. The list is folded
    again at the next start. No counter at the top of the column, no menu, no dialog.
  - A hidden session that works or has finished is silent. One that waits for you or failed puts
    the amber or red mark on its machine, folded or not, and on the "hidden" line while that
    line is folded; it still counts in the amber dot of the phone's menu button and does not
    come back by itself. While the line is unfolded it carries no mark: each hidden row shows
    its own state there, working and finished included, and the machine keeps the amber or red
    mark only.
  - A hidden row is not dragged: the order of the sessions, which is kept on the machine,
    changes only from the rows of the column, and a hidden session returns at its rank.
  - The choice is kept on this device only, like folded machines: hiding on the computer hides
    nothing on the phone. It survives a restart and follows a rename; removing a machine, or
    changing its address or its account, forgets the names hidden for it. A session created from
    this device is never born hidden. A hidden session that ends leaves the count once its
    machine says so; while the machine does not answer, the line stays, dimmed.
  - A hidden session that is not the one on screen is detached on this device: its terminals
    are closed here and attach again when it is opened. A hidden session that works no longer
    keeps the window's state timer running. Read in the code and by the unit tests: memory and
    processor were not measured.
  - A double click on an eye hides or brings back one session, never the next one too. A
    folded machine still counts every session ("5 sessions, 2 hidden").
  - Known limit: a session has no identity but its name. If a hidden session ends and another
    device reuses its name between two listings of the machine by this one (Drover closed, its
    window not visible, the machine not answering, or the few seconds between two listings), the
    new session starts hidden here; it is counted on the "hidden" line.
  - Tried in the preview interface (Chromium, mouse, keyboard and emulated touch, Night and Day,
    English and French) and by the unit tests only: not in the Windows, Linux or Android
    application, and not on a real phone. Nothing in a tab changes, for Claude Code as for
    OpenCode.

### Removed

- **No AppImage from this version on.** The releases hold the `.deb` and the `.rpm`; the
  repositories above replace it for updates. The AppImage of an earlier release stays where it
  is and still works.

### Fixed

- **The find bar of the system's web view no longer opens over Drover.** Ctrl+F, Ctrl+G and F3,
  with or without Shift, opened it when the focus was outside the terminal. The keys still reach
  the program in the terminal. Not tried on Windows: checked in the preview interface, in
  Chromium on Linux, where the terminal still received the keys.
- **Closing the last tab no longer ends now and then in "the session engine answered io".** The
  engine leaves with its last tab; a request that reached it at that very moment (the list, a
  close, a rename, opening a tab) was reported as an error instead of "no session". It concerns
  this computer and machines over SSH. The Windows engine gets the same correction, not tried on
  Windows.
  - The correction is in the engine, not in the application: an engine that is already installed
    keeps the old behaviour, and nothing in Drover offers to replace it for this correction.

## [0.15.0] - 2026-12-28

### Added

- **Sessions on a Windows PC from Drover for Linux and for Android.** Both now carry the engine
  for Windows and the two files of Microsoft's console host that Drover for Windows carries
  (about 0.9 MB more in each package), and open, leave and find again sessions on a Windows
  x86_64 PC through its OpenSSH server: the engine is installed at your click, three files in
  `%LOCALAPPDATA%\drover-engine` of the account you sign in with, each checked on the PC before
  it takes its name. Nothing changes in what the application may do; the engine a PC needs is
  still the one of 0.10.4.
  - An administrator account has two lists of sessions: over SSH it gets its full rights, a
    program started at the PC fewer, and the engine keeps the two apart. Sessions opened at the
    PC in Drover for Windows are not listed over SSH, nor the other way round.
  - An image cannot be pasted into a tab of a Windows machine yet.
  - The install sends about 1.8 MB, the larger file within 90 seconds: not possible below about
    100 kbit/s upwards.
  - Tried on GitHub's Windows runners only, by the test of the `engine windows` workflow: the
    core of the application, as a Linux program beside Windows Server 2022 (WSL 1) and as a
    Windows program on Windows Server 2025, against the system's OpenSSH server and the pinned
    Win32-OpenSSH 10.4, with cmd, Windows PowerShell and Git Bash as default shell, for an
    administrator and for a standard account.
  - Seen three times on the runners: the very first sign-in of an account Windows has never
    opened takes longer than the 20 seconds a listing waits, and the machine is shown as not
    answering; the next try works.
  - Not tried: a Windows 10 or 11 desktop, an antivirus, a real phone, a real network, Windows on
    ARM, a PC without `scp.exe`, and the installed applications: a run by hand built the Linux
    and Android packages and checked only that they carry the Windows engine.
- **The key file of a standard Windows account** is shown beside the one of an administrator
  account when a Windows machine refuses the key: `%USERPROFILE%\.ssh\authorized_keys`.

### Changed

- **The command that shows the host key of a Windows machine** names the file of OpenSSH for
  Windows, `C:\ProgramData\ssh\ssh_host_<type>_key.pub`, instead of the Linux path; in Drover
  for Windows too.
- **The texts about the engine name both systems**: one file in `~/.local/share/drover/` on
  Linux, three in `%LOCALAPPDATA%\drover-engine` on Windows. A build that does not carry the
  Windows engine says so where it refuses a Windows machine.
- **Builds.** The Linux and Android packages are built with the Windows engine of the same run,
  the signed one when the run signs, and the release is refused when the application of the
  `.deb` does not carry it; a run of `installers` that does not sign names every artifact
  `-unsigned`. The engine and the console files of a release run are kept seven days, for the
  Android bundle that is built apart. The base image of the SSH test container is pinned by
  its digest.

### Fixed

- **The copy of the engine to a Windows machine no longer stops.** A file sent over SSH, from
  Drover for Windows too, was read by PowerShell from its input, and that read sometimes never
  returned: the install ended after 90 seconds with "the machine is busy" (9 of 39 cases on
  GitHub's Windows runners, with every server, default shell and account). The file now goes to
  the machine's own `scp.exe` (the one of Windows first, else the first on the path), started by
  the same script, which still checks the SHA-256 and gives the file its name only then: no copy stopped in two measures of 72 cases each, half
  from the Linux program beside Windows Server 2022 and half from the Windows one on Windows
  Server 2025, with cmd, Windows PowerShell and Git Bash as default shell. Where no `scp.exe` is found the copy goes as before;
  that path is covered by unit tests only.

## [0.14.0] - 2026-12-28

### Added

- **Themes.** The settings window has a new section, « Appearance », with six choices: Night
  (the look Drover always had, unchanged), Day, Modern dark, Modern light, Solarized light and
  Custom. A choice applies at once to the whole window, the terminals already open included,
  and is kept in `~/.drover/config.json` (`"theme"`); nothing is written while it is Night.
  Custom opens an editor under the list: the theme it starts from, then each of its 36 colours
  with a picker and its hexadecimal value; every valid change is shown and written at once.
  The same values are in `"customTheme"` of the configuration file and can be edited there: a
  value that is missing or badly written takes the one of the starting theme, the editor says
  which, and a typing error in a colour never stops Drover. Changing the starting theme
  replaces the 36 values by its own. At start-up the last theme is put back before the
  application loads, so the window does not show Night first.
  Each theme is one file of `themes/`, read by the interface, by the terminal and by the core.
  The interface pairs of every theme pass WCAG 2.1 (4.5 for text, 3 for an icon). In every
  theme but Night, the terminal raises to 4.5 the contrast of a text colour that would be
  under it on the background (xterm.js `minimumContrastRatio`); measured on the development
  server with the terminal drawn without the graphics card, 121 columns by 49 lines,
  scrolling coloured text: 7 to 9 ms of script for five lines instead of 6.6, the higher
  figure for Solarized light where almost every colour is corrected; not measured with the
  graphics card, nor on Windows. Night keeps the ratio 1 and costs what it did.
  **A program already running keeps the colours it chose**: Claude Code and OpenCode ask the
  terminal for its background when they start, so restart the agent, or use its own theme
  command, after going from a dark theme to a light one. The 16 colours of the terminal and
  its default text change at once.
  Seen in the preview only, in a headless Chromium at 1280 and 390 pixels wide, in French and
  English. Not tried: an installed application on Linux, Windows or Android; the colour
  picker of WebKitGTK and of the Android WebView (the hexadecimal field does not need it);
  Claude Code and OpenCode on a light background; the title bar of the window and the Android
  system bars, which still follow the system and not the theme. A version before this one
  refuses a configuration file that has `theme` or `customTheme`: choose Night and remove
  `customTheme` before going back.

## [0.13.0] - 2026-12-28

### Added

- **Seventeen coding agents are named on their tab.** Besides Claude Code and OpenCode, a tab
  now carries the name of Codex, GitHub Copilot CLI, Pi, oh-my-pi, Qwen Code, Hermes Agent,
  Kimi Code, Grok Build, Mastra Code, Kilo Code, Qoder, Factory Droid, Devin, Cursor Agent and
  Antigravity while one of them runs in front, recognised by its command word alone, in the
  engine and in `tmux`. A new tab still starts Claude Code, OpenCode or a shell: the others
  are typed. Their states show when the agent reports them itself (Program Status Protocol).
  Proven on a throw-away Linux runner with the real agents and a local stand-in for the
  model: Claude Code 2.1.358, OpenCode 2.6.7, Codex 0.180.0, Qwen Code 0.33.1 and Copilot CLI
  1.0.129 (working, waiting for a permission, done). Every other name is built and
  unit-tested, never seen with the real agent; none of the new names was tried on Windows.
  The table in the README says, per agent, what is proven, built or not supported.
- **States of Copilot and Grok by a hook, on your click.** The window of a machine lists
  the two and writes, per agent and only when asked, a hook in the agent's own settings
  that runs `drover-engine report`; « Remove » takes back exactly what was written. A file or
  settings Drover did not write are never replaced. Each tab's shell now has `DROVER_TAB`, a
  token the hook uses to tell the engine which tab it speaks for. This needs the engine of
  this version on the machine: the window offers the update. **After the update, close every
  tab of that machine and open new ones**: while a tab opened before it is left, the old
  engine keeps them all, and neither the hooks nor the new names work. The
  command written cannot fail, even with an older or missing engine. Kimi gets
  no hook: which of its versions accept one was not established.
  Proven on a Linux runner for Copilot CLI 1.0.129: the engine wrote the hook, the real agent ran it at each event, a second tab showed working, waiting for a permission and done, and the removal left nothing; that version also reports by itself, which wins in its own tab. Grok's
  hook is built from its documentation and was never run by the real agent; Grok cannot
  say that it waits. Nothing of this was tried in an installed application or on Windows.

## [0.11.0] - 2026-12-28

### Added

- **Settings.** A button at the foot of the column, beside « Add a machine », opens a window
  with the language (Automatic, English, Français) and the list of keyboard shortcuts, read
  only. The language applies at once and is kept in `~/.drover/config.json`; Automatic follows
  the language of the system. Not tried in an installed application: the preview only.
- **The state marks move, a little.** A working tab shows its three stones for five seconds,
  then goes down to one and back in five more; the top stone of a tab that waits for you lifts
  briefly every three seconds; a failed tab dims slowly until its tab has been opened. One timer
  drives every mark of the window. It stops when nothing moves, when the window is hidden and
  when the system asks for reduced motion, where every mark stays still. Measured in the preview
  only; whether a minimized window stops it on Windows is not tried.
- **An `.rpm` package for Fedora and its relatives**, `Drover-<version>-1.x86_64.rpm`, beside the
  `.deb` and the AppImage in each release, built by the same job and named in
  `SHA256SUMS-linux`. Like the `.deb`, it carries none of the system libraries and is not
  signed. It was installed with `dnf` in a Fedora 43 container and its libraries resolved;
  the application was not run there, and no other `rpm` system was tried.

### Changed

- **A terminal that has nothing to show yet** shows the Drover mark alone, larger, its three
  lines lighting up in turn, without « Attaching… »; still only when the wait lasts more than
  150 ms. Under reduced motion the mark is still.
- **State colours and their order.** Working is white, waiting amber, failed red. A finished tab
  keeps its sprout once seen, in grey, until the tab works again, instead of losing it; a failed
  tab that was opened stays red and still. A session and a machine show one state only, the
  first of: failed, waiting, working, failed and seen, finished not seen, finished seen. A
  failure already seen never hides a tab that waits for you or works. Waiting came before
  failed, and finished before working.
- **The state of a machine sits before its name**, folded or not, in the place of the connection
  dot, which shows when the machine has no state. A machine that is offline shows a red dot and
  no state.
- **The « + » of a new tab follows the last tab** instead of sitting at the far right of the
  bar. When the tabs are wider than the bar, and on a phone, it stays in view at the right.
- **The first screens** (no key yet, key locked, key unreadable, key storage not answering) show
  a small Drover mark, the title, the explanation in grey, then one button per line; « Skip this
  step » is a quiet link under them.

### Removed

- **The counter of waiting sessions at the top of the column**, to the right of « Drover », and
  its click that opened the next waiting session: too much on that line. The amber mark of each
  session and machine says it, and on a phone the amber dot on the menu button stays.

## [0.10.4] - 2026-12-28

### Fixed

- **A typed `claude` or `opencode` now starts in a PowerShell tab with the usual `npm install -g`
  on Windows**, where `claude.ps1` and `claude.cmd` are in `%APPDATA%\npm` and `node.exe` is
  elsewhere. Since 0.10.2 the word was made an alias of the `.cmd` file only with `node.exe`
  beside it, so this common install stayed refused ("running scripts is disabled on this
  system"), and a Claude or OpenCode tab typed the `.cmd` word there only when the opened folder
  held no file named `node`. The `.cmd` files that `npm` writes for `@anthropic-ai/claude-code`,
  `@opencode/cli` and `opencode-ai` never start `node`: after eight fixed lines, their only
  command is `"%dp0%\node_modules\…\name.exe" %*`. The alias is now also made, and the `.cmd`
  word also typed, when the engine reads exactly that in the `.cmd` file: the eight lines `npm`
  writes, then one quoted `.exe` under the folder of the file, named with letters, digits, `.`,
  `_`, `-` and `@`, no `..`, followed by `%*` and nothing else, and that `.exe` exists. The file
  is read (4096 bytes at most), never changed, and nothing read from it is put on a command
  line; PowerShell checks the same shape itself, after your profile, before it makes the alias.
- **Everything else keeps the refusal of 0.10.2**: a `.cmd` file with another line, a second
  command, a redirection, `&`, a program named without its path, a path that leaves the folder,
  a missing `.exe`, or a folder whose name holds `&`, `|`, `<`, `>`, `^`, `%` or `!`. The case
  with `node.exe` beside the `.cmd` file is unchanged. The execution policy is still neither
  changed nor bypassed, and nothing is written.

- **Changing session no longer shows an empty screen.** Each change of session closed every
  terminal of the session left and attached every terminal of the session opened again, so the
  screen stayed empty for the time of that round trip. The five sessions shown last, the one on screen
  among them, now stay attached: coming back to one of the four behind shows its screen at once,
  as it is, with what its programs wrote meanwhile. The least recently shown session is closed first,
  and a machine never holds more than eight open terminals, the limit of ten of an SSH server
  left aside for listing and for a new tab. A session kept behind is closed when it, its machine
  or its connection goes away, when it is renamed, and when the key is locked. Only the session
  on screen takes the keyboard, copies a selection, receives a pasted image, marks a finished tab
  as seen and uses the graphics card. A terminal that is not on screen sends no size to its
  machine. Each time it comes back on screen it is fitted and its size is sent again, changed or
  not: a session that another device opened and shrank meanwhile takes the size of this window
  back. That holds for Drover's engine, which applies the last size it is given; a session kept
  by tmux is sized by tmux among its clients, and a size sent again unchanged changes nothing
  there.
- **A session opened for the first time shows its tab first.** The tab on screen attaches alone;
  the other tabs of the session attach once it has received its first screen, or after one
  second.

### Changed

- **On Windows the engine is to update below 0.10.4**, on this computer and on a Windows PC over
  SSH: your click replaces it. Tabs already open stay in the engine that started them. Linux
  engines are not concerned.

- **A terminal that has nothing to show yet** shows a small Drover mark and « Attaching… » in
  its middle instead of a bar at the bottom, and only when the wait lasts more than 150 ms.

### Proven, and not

- **With the real agents, on GitHub's Windows Server 2022 and 2025 runners**, installed by
  `npm install -g` and talking to a local stand-in for the model: Claude Code 2.1.358 and
  OpenCode 2.x (`@opencode/cli` 2.6.7) show working, waiting for you and done in a tab of the
  engine with Microsoft's console host. OpenCode 1.x (`opencode-ai` 1.19.6) reports nothing, so
  its tab shows no state. That run is also where the three `.cmd` files were read.
- **This fix** is tested on the same runners with Windows PowerShell 5.1 and PowerShell 7,
  policy `Restricted`, with `.cmd` files of the shape `npm` writes that run a copy of `cmd.exe`
  as their program, not with the agents themselves; the parser is tested on Linux with the
  three real texts and hostile ones. Not tried on a Windows 10 or 11 desktop.
## [0.10.3] - 2026-12-28

### Added

- **A tab on Windows shows the state of its program**: working, waiting for you, finished or
  failed, as on Linux. Claude Code reports only once its question `ESC ] 7501 ; ?` got a reply,
  and the console of Windows itself neither passes that question on nor lets a reply through.
  The Windows engine now brings the console host that Microsoft publishes for this, `conpty.dll`
  and `OpenConsole.exe` of the package Microsoft.Windows.Console.ConPTY 1.25.261218001 (MIT
  licence, in the third-party notices), and runs its tabs in it. Two files are added beside
  `drover-engine.exe`, on this computer and on a Windows PC over SSH, by the click that installs
  or updates the engine. They are Microsoft's files, unchanged and signed by Microsoft; Drover
  does not sign them again.
- **What is checked.** The build downloads one named version of the package and refuses it
  unless the SHA-256 of the package and of each of the two files are the ones written in the
  repository and both files carry a valid signature of Microsoft Corporation. The application
  carries the two files; where it places them, the copy is compared with what it carries, and
  with the same SHA-256 on a Windows PC over SSH, before it takes its name. The engine computes
  the SHA-256 of both files before its first tab, each time it starts, and uses them only when
  both are the pinned ones; it loads the library by its whole path, and Windows looks for what that library needs
  in `System32` only. A file that is missing or different is left alone and the tabs run in the
  console of Windows as before, without states.
- **A file already there is never overwritten** by an install. Only your click on the update of
  an older engine replaces a console file that differs. On this computer, an install asked again
  for the version already there puts back a console file that is missing or differs; over SSH
  it changes nothing.
- **The reply to a program is written only in that console host**, in one attempt that never
  waits (a full input drops it), once per program until something is typed into the tab, and
  never when the shell of the tab is the only program in it, which is where PowerShell would
  show the reply as typed text.

- **Not tried on a user's computer, nor with Claude Code or OpenCode themselves.** The
  `engine windows` workflow runs every engine test twice, in the console of Windows and in the
  console host of the package, on Windows Server 2022 and 2025, with two test programs (one
  native, one on Node.js) that ask and report as the protocol says. Windows 10 and 11 desktops,
  a Windows PC over SSH and an antivirus that would refuse the two files are not tried.
- **What the engine cannot see on Windows**: whether the console echoes what is typed. A program
  other than the shell that asks `ESC ] 7501 ; ?` and then does not read its input leaves the
  reply to whatever reads next. On Linux the engine reads that from the terminal and stays
  silent.
- **After a change of size, the console host of the package asks the window where its cursor
  is** and waits for the answer for half a second at most, before the next thing the program
  does with the cursor. Drover's window answers. On GitHub's Windows runners, a test window
  that does not answer made the first command after each new size take about 0.55 s instead of
  0.05 s; the commands after it took the same time in both consoles. Starting a tab took about
  1 s instead of 0.5 s for the same reason. Not measured on a user's computer.
- **With no window attached, a program that asks the terminal what it is** (`ESC [ c`) gets no
  answer in the console host of the package, as on Linux: that question goes to the window.
  The console of Windows answered it itself.

### Changed

- **On Windows the engine is to update below 0.10.3**, on this computer and on a Windows PC over
  SSH: your click replaces it and adds the two files. Tabs already open stay in the engine that
  started them and show no state until they are closed. Linux engines are not concerned.

## [0.10.2] - 2026-12-28

### Added

- **A Claude Code tab kept by tmux shows whether it is working, waiting for you or done.** tmux
  passes no status report on, so these tabs showed nothing. While it lists the sessions of a
  machine that has such a tab, and at most every 15 seconds, Drover now runs
  `claude agents --json` on that machine, stopped after 3 seconds and with
  `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`; a rename, an ordering or a new tab never waits for
  it, and after three questions that brought nothing it asks only every 10 minutes. Of the answer, only the process number, the
  status and the kind of a wait leave the machine: no folder, no session name, no session
  identifier. The limits: a state can be up to about 20 seconds late, and stays as it was when
  Claude Code does not answer; done is shown only if
  Drover was running and saw the work; a session that waits for a scheduled wake-up looks
  finished; OpenCode shows nothing in a tmux tab; nothing either without `timeout` on the
  machine (macOS by default) or without `claude` on the `PATH` or in `~/.local/bin`. A tab kept
  by the engine is unchanged, and this change does not touch the engine. Not tried on a user's machine yet.

### Changed

- A Windows engine of 0.10.0 or 0.10.1 is shown as to update, on this computer and on a Windows
  PC over SSH, and the click replaces it. Close the tabs of that PC so that the new engine takes
  over. Linux machines are not asked to update.
- Where an agent installed as a script is found, the PowerShell of a tab is started with
  `-NoExit -Command`; elsewhere it is started as before.
- **The key is no longer required to open Drover.** The first screen offers to create the key or
  to skip this step; This computer works without it. A remote machine asks for it when you add
  the machine, where you can create the key, import yours or pick a key for that machine alone,
  and a machine that waits for the key says so in the sidebar with a button to set it up.
- When the key is locked, unreadable or its storage does not answer, Drover can be opened without
  it for this time.

### Fixed

- **On Windows, `claude` typed in a PowerShell tab starts Claude Code where PowerShell refuses
  scripts.** 0.10.1 did not fix this: it changed the word the engine types into a Claude or
  OpenCode tab, and the interface only opens PowerShell tabs, where you type the word yourself.
  `npm` installs `claude.ps1` beside `claude.cmd`, PowerShell prefers the script and the default
  execution policy of Windows PowerShell refuses it. The Windows engine now starts the PowerShell
  of a tab with a few fixed lines that make `claude`, `opencode` and `opencode2` aliases of their
  `.cmd` file, for that tab only, when PowerShell itself, after your profile, would reach such a
  script, the policy in force is `Restricted` (or `AllSigned` and the script has no valid
  signature), and the `.cmd` file and `node.exe` are in the folder of the script. An alias, a
  function or a program of yours that comes first is never replaced. The execution policy is
  neither changed nor bypassed, and no profile or file is touched.
- **What is still refused**: an install where `node.exe` is not beside `claude.cmd`, because that
  file would then run a `node` found in whatever folder you are in. **This is the usual install**:
  the installer of nodejs.org puts `node.exe` in `C:\Program Files\nodejs` and `npm install -g`
  writes `claude.ps1` and `claude.cmd` into `%APPDATA%\npm`. There, type `claude.cmd` in a folder
  you trust. Covered: the agent's files in the folder of `node.exe`. Also refused: a `PATH` with a relative
  folder or a network share before the agent; a tab opened before the update; a shell started
  inside the tab. The README lists them with what to do.
- Not tried on a user's computer yet. The `engine windows` workflow tests it in a tab of
  PowerShell 7 and in a Windows PowerShell 5.1 started the way a tab starts it; the `AllSigned`
  case is not tested.
- **On Linux, the first start no longer stops at "This device already has a key".** Drover handed
  the key to the system keychain in a binary form; a keychain that keeps text only, as KWallet
  does, gave back something else, the damaged entry stayed, and every new attempt to create or
  import a key was refused. On Linux the key is now handed over as text, a key that does not read
  back as written is removed at once, and the keys already stored by earlier versions still load.
  The keys imported for a machine are stored the same way. Not tried against a real keychain yet.
- A stored key that cannot be read is said so, with the choice to replace it by a new key, after a
  confirmation, or by a key you already have. A key that can be read is never replaced by a new
  one.

## [0.10.1] - 2026-12-28

### Fixed

- **On Windows, a Claude or OpenCode tab starts where PowerShell refuses scripts.** `npm` installs
  an agent as `claude.ps1` beside `claude.cmd`, PowerShell prefers the script, and its default
  execution policy refuses it: the tab showed "running scripts is disabled on this system". The
  Windows engine now looks at the `PATH` and `PATHEXT` it was started with, the way PowerShell
  does, and types `claude.cmd` or `opencode.cmd` when the plain word would reach a script with
  such a file beside it. Because that file starts `node` by name unless `node.exe` sits beside
  it, and `cmd` looks in the current folder first, it is typed only when `node.exe` is beside it
  or when the folder the tab opens in holds no file named `node`. It types the plain word in
  every other case: a `claude.exe` found first, nothing found, or a folder of `PATH` it cannot
  read the same way (relative, network share). What is typed is still one word of a closed
  list, and in a tab the execution policy is neither changed nor bypassed. An alias or a
  function named `claude` in your profile, or a profile that puts another `claude` first on
  `PATH`, is not followed when `claude.cmd` is typed. Not tried on a user's computer yet.
- A tab of the shell on a Windows machine is labelled PowerShell, not Bash.

### Changed

- A Windows engine of 0.10.0 is shown as to update, on this computer and on a Windows PC over
  SSH, and the click replaces it. An engine that is running is not replaced: close the tabs of
  that PC so that the new one takes over. Linux machines are not asked to update.
- The README says that a tab on Windows shows no state yet (Claude Code reports only after a
  reply to its query, which the Windows pseudoconsole does not pass to the engine), that a new
  tab shows no state before the first prompt, that the Linux packages are not signed, and that
  releases start with this version: 0.10.0 has none.

## [0.10.0] - 2026-12-28

### Added

- **This computer**: on an x86_64 Linux desktop, and in Drover for Windows, the dialog that adds a
  machine starts with a choice between a remote machine and this computer. This computer needs a
  name only, no address, key or host key, then the usual click that installs the engine; editing
  it offers its name and its removal. Its sessions are kept by the Drover engine on the computer
  itself: nothing goes through SSH or the network, the application writes the engine file and
  talks to it directly. It can be added once. It needs the engine of version 0.10.0: an older one
  already on the computer is shown as to update, and the click replaces it. A machine reached over
  SSH with the engine of 0.9.0 is not asked to update. Android does not offer it. Not tried yet on
  a real Windows PC.
- What this computer does not do, said plainly. Adding it and opening its tabs ask no confirmation
  from the system: whatever drives the interface of Drover can open a terminal on this computer.
  A machine can write to the clipboard from the tab you are looking at, and what you then paste
  into a tab of this computer runs on this computer. On Windows, before it starts its background
  process, the engine inspects only the job object it is directly in: sessions can still end with
  a job further out.
- **Drover for Windows carries the session engine for Windows.** It offers this computer, and it
  accepts a Windows PC reached through its SSH server, whatever that server's default shell (cmd,
  PowerShell, Git Bash). In both cases the engine is installed only after the click for that
  machine, over SSH by one PowerShell script that checks the file before it places it. The
  `installers` workflow builds that engine on Windows, signs it with the identity that signs the
  installer before the application is compiled around it, and refuses to build an application to
  be signed around an engine that is not signed by E-XODE. Drover for Linux and Android carry the
  Linux engine only and still refuse a Windows machine; their warning now says that Drover for
  Windows can open sessions there. Not tried yet on a real Windows PC.
- The session engine also builds for Windows, where a tab runs PowerShell in a pseudoconsole and
  is reached through a named pipe that only the same user, at the same integrity level, may
  open. Its system calls live in a new crate, `drover-winsys`, the only place with
  unsafe code.
- The engine answers a conversation on its input (`ask`) and attaches without a terminal
  (`attach --frames`) on Linux as it does on Windows. The application uses them for this computer:
  with an engine of 0.10.0 one such conversation stays open, and listing the sessions every five
  seconds starts no program. While the engine is missing or older, each listing starts it once
  more to ask, until you install or update it.
- **Lost connection**: when the link to a machine goes away, each of its terminals keeps its last
  screen under a veil that says "Connection lost." or "The machine did not answer in time.", that
  the screen is frozen and that what is typed is not sent, with a Retry button. A terminal that
  cannot be opened again shows the same veil with its own reason, such as a refused key. Keys, the
  key bar and a paste are dropped while it shows, never replayed. Sessions of other machines show
  nothing. In the column the machine has its red dot and "offline" with a retry mark on its own
  line, and its session names are dimmed.
- A machine that is only slow to answer says so in the column, with a hollow dot and nothing red,
  and its terminals stay as they are.
- A privacy policy, on the screen that creates or unlocks the key and as a public page
  (`docs/privacy.md`).
- The Android build also produces an App Bundle (`.aab`) beside the package, signed with the same
  key, and a store listing for Google Play lives in `store/google-play`. A workflow started by
  hand, `play`, can send both to the internal test track; it does nothing until the publisher has
  set up its Google identity (`docs/google-play.md`). Nothing is published yet.

### Changed

- A machine that stopped answering is tried again by itself, 5, 10, 20, 40 then every 60 seconds,
  on the listing that already runs every five seconds, counted from the last failure and never
  while an attempt is still pending; a refused key or a changed host key still waits for you, and
  its terminals stop trying too. When the machine comes back its terminals reattach.
- A command that gets no answer in 20 seconds is followed by one SSH ping of 10 seconds. A machine
  that answers it, or whose terminals still receive bytes, keeps its connection and is shown as
  slow; otherwise the connection is closed at once instead of after 80 seconds. The channel of a
  command given up is closed, and a command cut off by the link is reported as a link failure.
- A refused channel no longer closes the connection and every terminal of the machine: the
  connection is dropped on an SSH error only when it is really closed or holds no terminal.
- A terminal that ends by itself never shows an error: `terminal:exit` now says whether the link
  was lost.
- The box under a machine name, with its message and Retry, stays only where no session can carry
  the message: a first listing that failed, a refused key, a host key to check, the engine.
- The application carries a list of engines (`bundled-engine` for Linux, `bundled-windows-engine`
  for Windows), each checked at compile time for its file type and its checksum line.
- The configuration file gains a `local` field for this computer. An earlier version of Drover
  refuses a configuration file that holds it: remove this computer from the list before going
  back to 0.9.0.
- On Linux, a tab gets the `SSH_AUTH_SOCK` that the running engine had when it started, and none
  if that engine was started from an SSH session, as before. The tabs of this computer reach the
  agent of your desktop session when the desktop started the engine. Opening Drover from the
  desktop does not change an engine that is already running: while an engine started over SSH
  still holds tabs on this computer, the tabs opened from the desktop do not have the agent.
- **Releases**: a version tag now publishes the release by itself, with the Windows installer,
  the Linux `.deb` and `.AppImage`, all built by GitHub Actions from the tagged commit, and their
  SHA-256 lists; these notes are its text. Before, the tag left a draft with the Windows installer
  alone, and the Linux packages were built on a server and added by a script, now removed. A
  release holds no Android package. The README says where to download and how to check a file.
  Not tried before this version: its tag is the first run of the job that publishes.
- On Windows, writing to a client of the engine that no longer reads, and waiting for it to read
  a reply, now end after a delay instead of holding the engine.
- On Android, the interface keeps clear of the status and navigation bars, where the system
  WebView reports them (version 136 or later).
- The Android package targets API level 36 instead of 37, so that machines of your own network
  stay reachable on Android 17 without a new permission.
- **Full screen** replaces the focus mode: the whole application takes the screen, with the list and
  the tabs where they were, and nothing floats over the terminal. Its button moves from the tabs to
  the end of the line of the application name, the same button leaves, and F11 still does both;
  Escape goes to the terminal. It no longer needs an open session, nor ends when one disappears.
  Android has no such button.
- Scrollbars have no arrows and no track. In the sidebar, the dialogs and the tab bar, the line
  that edges the area lights up over the part you see and thickens under the pointer; nothing shows
  when everything fits. The terminal keeps a thin mark at the right of the text, shown while the
  pointer is over it or while it scrolls, with the same number of columns as before.

### Fixed

- What an agent copies (Claude Code, OpenCode: an OSC 52 sequence) now reaches the
  clipboard of the computer that runs Drover, and a selection made in the terminal is copied when
  the button is released, once, not during the drag; selecting the same text again after the
  selection was cleared, by typing for instance, copies it again. Not tried yet on Windows nor in the
  Linux webview, and with no real run of either agent. Only the tab you are looking at, in the
  focused window, may write; a request to read the clipboard is never answered; a request over
  1 MiB or naming only the primary selection is ignored, and control characters are taken out of
  the text, so that it cannot leave a bracketed paste. The tab must really be on screen: not the
  hidden view of a narrow screen, and no dialog open. In a tab kept by `tmux`, Drover turns
  `allow-passthrough` on for that tab and touches no other option: the `tmux` server's
  `set-clipboard` stays as you set it. A program on a machine can replace your clipboard while its
  tab is in front: there is no setting yet to refuse it.
- A tab shows OpenCode when it was started by its other name, `opencode2`. In an engine tab this
  needs the engine of this version: an engine already installed keeps the old detection until
  you update it.
- The README no longer says that every OpenCode 2 reports its state (2.1.0 or later, and a failed
  run only from 2.6.0 with an option), nor that the wheel never goes through the machine.
- F11 no longer moves the keyboard into the terminal while a dialog is open or a text field has
  it: what was being typed, a passphrase for instance, could reach the remote shell.
- When the window refuses to change, the full screen button keeps showing the real state.

## [0.9.0] - 2026-12-28

### Added

- Session states. Each tab shows what its agent is doing: working (rising pebbles, grey), waiting
  for you (amber), finished (a sprout, cleared once you have looked at the tab) or failed (red);
  nothing at rest. A session, and a folded machine, show the most urgent one only, in the order
  waiting, failed, finished, working. Every mark has a text for screen readers, and nothing is
  animated.
- A counter at the top of the sidebar gives the number of sessions that wait for you and opens
  the next one on the right tab, unfolding its machine; it is absent when nothing waits. On a
  phone, the menu button carries an amber dot instead.
- A tab kept by the Drover engine tells what its program reports about itself: working, waiting
  for you (a permission, a question, a sign-in), finished or failed. Claude Code and OpenCode 2
  report it through the Program Status Protocol (OSC 7501); a shell, an older agent or a `tmux`
  tab reports nothing and shows no state. The engine keeps the state only, never the text of a
  message, and a state that says "working" or "waiting" ends with the program that reported it.
  States come with the list of sessions, so up to five seconds late.
- An engine installed by an earlier version can be updated: Drover knows when the engine of a
  machine is older than it needs and shows a quiet line under its name, **Update the engine**. One
  click replaces it, for that machine, once the new file has been checked there. Nothing is replaced
  without that click, and never by an older engine or by one meant for another version of Drover.
  Until then everything keeps working, without states.
- Tabs that were open before the update stay open, usable and kept by the engine that started
  them, so they show no state until they are closed; tabs opened afterwards are kept by the new
  one. Both are listed together.
- Where several machines share one home folder (a network home), the update replaces the file all
  of them run, and an engine running on another of them may stop with its tabs: close those tabs
  before updating.

### Changed

- The connection dot of a machine is neutral: full when connected, hollow while connecting, red
  when the connection failed. The green dot "active in the last minute" is replaced by the states.
- The engine answers a program that asks whether it understands status reports, with the fixed
  reply of the protocol, on that program's input. It is the only thing the engine ever writes to a
  program. The engine adds nothing to the stream it shows; a program that asks and then stops
  without reading the reply can leave those bytes visible at the prompt that follows.
- A running engine now keeps its socket in `/tmp/drover-<uid>/2/`. The folder
  `/tmp/drover-<uid>/` itself is still the one of an engine started by Drover 0.7.0 or 0.8.0.

## [0.8.0] - 2026-12-28

### Changed

- The Drover session engine is now required on x86_64 Linux servers: new sessions and tabs are kept
  by it, and none is opened there until it is installed, with or without `tmux`. Installing stays
  one click, **Install the Drover engine**, for that machine; nothing is installed without it.
  Sessions already open in `tmux` stay listed and usable, before and after. Linux on ARM and macOS
  work with `tmux` as before.
- Adding an x86_64 Linux server now requires installing the engine: a step offers it, and if you
  refuse, the machine is not added, its `tmux` sessions included. A saved machine shows a notice
  with the same button, and editing it is not blocked.
- The connection test reports only a missing `tmux` or a required engine; the other states of the
  engine show in the sidebar once the machine is saved.
- An x86_64 server without `sha256sum`, or whose home folder forbids running programs (`noexec`),
  cannot take the engine and so gets no new session.
- When the engine cannot be driven (it does not answer, its folder in `/tmp` is refused, it is
  meant for another version of Drover, or its file is gone), the `tmux` sessions of the machine
  stay listed and usable, and the engine tabs already shown stay on screen.
- Drover says plainly that it cannot open sessions on Windows yet.
- Sidebar: the chevron that folds a machine is at the far right of its header; a folded machine
  shows its number of sessions in a small outlined badge after its name; a session shows its number
  of tabs alone in a small square, the full wording staying as its tooltip and accessible name.
- The current session, the folded machine that holds it and the active tab are marked by a short
  neutral line, detached from the edge, in place of the blue bar.

### Added

- When the engine file is removed while the engine still runs, Drover offers to install it again,
  which brings its sessions back.

### Removed

- The `sudo apt install tmux` command and **Test again** in the dialog that adds a machine.

## [0.7.0] - 2026-12-27

### Added

- Drover has its own session engine for Linux servers (x86_64). On a machine without `tmux`, the
  machine's notice and the dialog that adds it offer **Install the Drover engine**: one file,
  `~/.local/share/drover/engine/drover-engine`, copied from the application, checked on the machine
  against its SHA-256 and removed if it differs. Nothing is installed without that click, and an
  engine in place is never replaced. The README says what runs and how to remove it.
- In a tab kept by the engine, scrolling is the terminal's own: the wheel no longer makes a round
  trip to the machine. Sessions already in `tmux` stay listed and usable; new tabs go to the engine
  once it is installed. An engine file that cannot run on a machine (another architecture on a
  shared home directory) leaves that machine working with `tmux` as before.
- The visible terminal is drawn by the graphics card when there is one, which makes scrolling and
  redraws lighter on a large window. Without one, or if it fails, the terminal is drawn as before.
  `"renderer": "dom"` under `terminal` in `config.json` turns it off.

### Changed

- The cursor no longer blinks: a blinking cursor kept the processor busy while nothing happened.
  `"cursorBlink": true` under `terminal` in `config.json` brings it back.
- Drover shows the machines as soon as it starts, without waiting for the slowest one to answer.
- A tab opened in the background has the size of the visible one from the start, so the program in
  it is no longer redrawn twice, and showing it no longer makes the screen jump.
- Stretching the window sends the new size once, when the stretching pauses.

### Fixed

- Keys typed very quickly always reach the machine in the order they were typed.
- A large paste is no longer cut when its tab is closed while it is still leaving: the terminal is
  closed once nothing has left for two seconds, not two seconds after the request.
- Closing a terminal whose connection is stuck no longer holds up the other terminals.
- A machine whose login shell is fish lists, opens and closes its sessions:
  what Drover sends is run by `sh`.
- A machine that hangs up at the first refused key (`MaxAuthTries 1`) is reported as refusing the
  key, not as unreachable, and counts towards the pause after three refusals.
- Editing a Windows machine without changing its address shows the Windows way to authorise the
  key, not the Linux command; when Drover cannot tell which system it is, it shows both.

## [0.6.0] - 2026-12-27

### Added

- A saved machine can be edited: name, address, user, port and key. The pencil next to it opens the
  same window as adding one, and removing the machine is now there.
- The key is chosen in one list: Drover's, those it already holds, those of the `.ssh` folder, or
  another file.
- Retry shows that it is connecting, and a machine that refused the key offers to fix the
  connection.

### Changed

- Adding a machine: one command for the key type presented, a field where its answer is pasted and
  compared, then the key is tried. The command that authorises it appears only if it is refused, and
  names the account it ran under. Nothing is saved until the machine accepts the key and has tmux.
- A Windows SSH server is recognised before any key is sent: Drover says that sessions need tmux,
  and continues only if you ask.

### Fixed

- A machine that refuses the key is no longer contacted again by the tabs and refreshes, and three
  refusals in ten minutes pause the attempts, so that the machine does not ban the device.

## [0.5.0] - 2026-12-27

### Added

- Drag machines and sessions in the left column to order them; on a touch screen, by their grip.
  The order of machines is kept on the device, the order of sessions on the machine.
- A chevron folds a machine to hide its sessions; the number of them stays, with a dot when one
  is active.
- Double-click a tab to give it a name of your own; an empty name brings back the default one.
- The installers carry `THIRD_PARTY_NOTICES.txt`: the libraries Drover contains, and the text of
  their licences. The AppImage also carries the notices of the system libraries it bundles.

### Changed

- Closing a tab stops it at once, without asking. Removing a machine still asks.
- One set of drawn icons, all the same size, replaces the text symbols; removing a machine shows a
  bin, so it no longer looks like closing a tab.
- A single **+** adds a tab: a shell, in which you start Claude Code or OpenCode yourself.
- A build stops when free disk space runs low while it runs, and a release is built from clean
  caches.

### Fixed

- Leaving a session name unchanged no longer renames it when its folder changed meanwhile.
- A folder whose name holds a line break no longer shows a session that does not exist.
- To recognise Claude and OpenCode, only their names are sent back by the machine, never the
  arguments of the running commands.

## [0.4.0] - 2026-12-27

### Changed

- "+" on a machine opens a shell at once: no more dialog. The session takes the name of the folder
  you are in, until you rename it.
- A tab shows Claude or OpenCode while that program runs in it, and Bash otherwise.
- A new tab opens in the folder of the tab you are looking at.

## [0.3.0] - 2026-12-27

### Added

- Paste an image into a terminal: it is copied to the machine, under `~/.cache/drover/images`, and
  its path is typed for you. Images older than a day are removed at the next paste.
- Focus mode: F11, or the button at the right of the tabs, puts the window in full screen and shows
  the terminal alone.
- Double-click a machine, or a session on a wide screen, to rename it.
- Ctrl+Backspace erases a whole word in a terminal, and Ctrl+Shift+C copies the selection.
- The Windows installer, the application and its uninstaller are code-signed.
- Drover is open source, under the MIT licence.

### Changed

- Ctrl+V pastes into a terminal, so dictation tools can write in it. It is no longer sent to the
  program on the machine; in vim, Ctrl+Q starts a block selection.
- Changing or removing a machine says so before its own SSH key is deleted from the keychain.
- The browser menu of the right click is gone.
- The SSH key button at the top of the list moved to Add a machine, where the key is chosen.

### Fixed

- Drop-down lists are readable.

## [0.2.1] - 2026-12-27

### Added

- Register machines from the interface: host key shown for comparison before the machine is
  saved, then checked at every connection.
- A device key generated by the application, kept in the system keychain or encrypted with a
  passphrase; the public key and the command that authorises it are shown for copy.
- Sessions on a machine, each a group of tabs running Claude Code, OpenCode or a shell in tmux;
  several tabs per session, added and stopped from the interface.
- Sessions keep running when the application closes or the network drops, and are found again on
  the next start or from another device.
- The Android package refuses system backup and device-to-device transfer of its data.
- Touch key bar (Ctrl, Esc, Tab, arrows) and a single-column layout on narrow screens.
- Interface in English and French.
- Use an existing SSH key (Ed25519, ECDSA or RSA; OpenSSH, PEM or PuTTY) instead of the generated
  one, on Linux and Windows.
- A key of its own for a machine, chosen or imported when the machine is added, on Linux and
  Windows with a system keychain.
- One editable JSON file, `~/.drover/config.json`, for machines, language and terminal settings.
  A machine written there by hand without a `hostKey` is contacted only after you have checked its
  host key; a `hostKey` you write yourself is trusted as it is.
- The command that authorises the key never appends it to the previous line of `authorized_keys`.
- Build scripts for Linux and Android on the development server, and a Windows installer built by
  GitHub Actions.
