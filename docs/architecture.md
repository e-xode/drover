# Architecture

## Layers

```
Vue interface (src/)  →  src/backend/  →  Tauri commands (src-tauri/)  →  drover-core  →  SSH  →  the session engine or tmux on the machine
```

`drover-core` owns every decision that touches a machine or a secret. `src-tauri` exposes its
functions one to one and turns terminal output into the events `terminal:data` (base64 bytes) and
`terminal:exit`, which says whether the link was lost or the terminal ended by itself.

## Device key

`keys.rs`, `key_file.rs`, `device_lock.rs`. One key per installation: an Ed25519 key created in the application, or
an existing Ed25519, ECDSA or RSA key imported from a file.

| Where | Storage | At start |
| --- | --- | --- |
| Linux, Windows with a keychain | system keychain (Secret Service, Windows Credential Manager): OpenSSH text on Linux, binary OpenSSH form on Windows | ready |
| Android 11 or later with a secure screen lock | the store `drover` of `android-native-keyring-store`: a private SharedPreferences file whose entries are OpenSSH text encrypted (AES-GCM) by a key of the Android Keystore, which works for 30 seconds after the user authenticated with a strong biometric or the phone's code | locked until the user approves in the system sheet; ready without a prompt within 30 seconds of unlocking the phone |
| iPhone with a passcode (test version) | the system Keychain: generic password items of the service `drover`, never synchronised, accessible only while a passcode is set and on this phone only (`WhenPasscodeSetThisDeviceOnly`), opened by user presence (Face ID, Touch ID or the passcode) | locked until the user approves; having just unlocked the phone does not count |
| No keychain; Android without a secure lock or before Android 11; iPhone without a passcode, or whose Keychain refuses | OpenSSH private key file encrypted with the user's passphrase (bcrypt-pbkdf, AES-256-CTR), in the application's data directory | locked until the passphrase is typed |

The choice is made once, when the first key is saved: the keychain if it answers, the passphrase
file otherwise. It is recorded next to the application's data (`device_key.storage`), for the
keychain once it has accepted that first key, so that a creation given up records nothing, and
never revisited: a keychain that stops answering is an error shown to the user, never a reason to create
or look for another key. The interface only ever receives the public key.

The key is optional at start: the first screen offers to create it or to continue without it, and
that choice is remembered on the device (`drover.keySkipped`) until a Drover key is created,
imported or read: a later answer of the key storage, or none, does not bring the screen back. On Android the
first answer can be "locked" and the next "missing", when only imported keys exist. Continuing
writes and deletes nothing. A key behind a passphrase is skipped for one run only, and its screen
offers no creation and no replacement. Without the key, This computer works
and a remote machine set to it waits for it; the key is then set up from the settings window
("Drover's key": its state and one button), from the machine dialog or from the machine's notice
in the sidebar.

On Linux the keychain receives text only, `encode_unprotected`: a Secret Service keeps the entry
as `text/plain`, and KWallet does not give back bytes that are not UTF-8. Entries in binary form
written by earlier versions are still read (`decode_stored`). A key that does not read back as
written is rolled back at once: the previous entry is restored, or the new one deleted, so that a
failed attempt leaves no entry behind. A store that closes between the write and the reading back
is not a failed save. An entry that exists but cannot be decoded is the state
`unreadable`: it is replaced by a new key only on the user's explicit request, and a key that
decodes is never replaced by a new one. An import over such an entry is confirmed like any
replacement, and the interface reads the state again just before it: the core itself does not
tell an unreadable entry from a key when an import asks to replace.

Import: Rust lists the private keys of `~/.ssh` and reads the chosen file; the interface sends a
path and passphrases, never key material. The current key is replaced only on explicit request,
and restored if the new one does not read back. On Windows, the binary form keeps an RSA 4096 key
within the 2560 bytes Windows Credential Manager accepts. RSA keys sign with SHA-2 only.

On Android (`device_lock.rs`, its `Keystore` compiled for that target only; built, not tried on a
phone yet), the "keychain" is that Keystore-protected store, with the entry names of the desktop
(`device-key`, `machine-key/<name>`) and one more state: closed until the phone's owner approves.

- A closed store answers `KeyLocked`: the state is `locked` with `needsPassphrase` false. The
  command that meets it asks `tauri-plugin-biometric`, from Rust, for the system sheet (fingerprint
  or phone code), then tries once more. `key_unlock` then reads the default key and every machine
  key named in `config.json` inside the 30 seconds; they stay in memory for the life of the process
  (`shelf::RememberingShelf` for machine keys), so one approval serves an opening of the
  application and reconnections ask nothing. A write after the 30 seconds (a new key, a machine
  saved with a new key) asks again.
- The sheet accepts what the phone calls a biometric; the Keystore key opens only for a strong one
  or the code. A phone whose face unlock is weak passes the sheet and leaves the store closed:
  the command then answers `key_needs_code`, whose text asks to unlock again with the phone's
  code, which the sheet always offers (it asks for a confirmation after a face, so that the code
  can be chosen first).
- Removing the secure lock destroys the Keystore key, and with it every stored key. The store then
  answers `KeysErased`, shown as `unreadable` with its own text; machines stay listed. Nothing is
  recreated silently: the erased store is given up when the user asks for a new Drover key or
  saves a machine with a key file picked again; for a machine key, only once another store has
  opened, so that a phone left without a lock keeps its state and says that the keys were erased. If the phone has no lock any more, the new key
  goes under a passphrase. The library keeps an opened store for the life of the process and
  cannot delete or re-key it: when the lock was removed while Drover runs, `DeviceLock` sees the
  missing key at the next use, empties that store and takes the next one (`drover-2`, …), whose
  number is the file `device_lock.turn` of the application data; an erased store met at start-up
  is deleted and reused. `device_lock.rs` holds this logic over the trait `Safe`, implemented for
  Android by `Keystore`, for the iPhone by `ItemSafe` (below) and in the tests by a fake that
  models an opened store.
- A phone that already has a passphrase file keeps it (`SelectedStore` records the first choice).
  After an unlock with the passphrase, when the store can be opened, the key is written to it, read
  back, and the record set to `moving` (`move_to_device_lock`); the file stays. The library does
  not report a write that did not reach the disk and reads back from memory, so the move ends
  only in a later run: once the key read from the store is the one of the file (same public
  key), the record becomes `keyring` and the file is deleted; a record `keyring` beside a file
  left by a stop in between ends the same way. A store that holds nothing or another key puts
  the record back to `passphrase`. A move never writes over another key the store already holds;
  replacing the key while a move is pending first removes the copy that move wrote. A move that
  fails is reported (`moveFailed` in the key
  status, shown in the settings), the file and its passphrase stay, and the next unlock tries
  again.
- A key file is chosen in the system picker (`tauri-plugin-dialog`, called from Rust; no storage
  permission). Rust opens the returned `content://` address through `tauri-plugin-fs`, reads at
  most 64 KiB into a zeroised buffer and keeps the text in one slot in memory (`PickedKey`,
  replaced by the next pick, dropped when used, on cancel and when the dialog closes). The
  interface receives a token, a display name, whether the file is encrypted and, when readable,
  the algorithm and the fingerprint; it gives the token back where a desktop gives a path. The
  address is neither stored nor sent to the interface.
- The three plugins are registered on Android only and no capability names them
  (`capabilities/default.json` holds `core:default` and the opener's `allow-open-url` for `http`
  and `https` addresses, nothing else): the webview can call none of them.

On iPhone the secrets go to the system Keychain (`crates/drover-apple`, compiled for that target
only; built, not tried on a device), under the services `drover` (the device lock) and
`drover-voice` (the keys of the voice services). The interface, the commands and the logic above
`Safe` are those of Android.

- The device key (`device-key`) and the machine passwords (`machine-password/<machine id>`) are
  items of the service `drover`. `ItemSafe` (`device_lock.rs`, over the trait `Items`, tested with
  a fake) is the `Safe` of the iPhone, `AppleItems` its items. The name of a store names only a
  record, never an item, so that a reinstallation after an erasure does not lose what was written
  under a later store. No key is imported yet: there is no file picker there (`canImport` is
  false and there is no shelf of machine keys).
- Witness and record. Removing the passcode erases the items, and an erased item looks like one
  never written. Before its first secret, Drover therefore writes one more item, `witness`, under
  the same protection, then an empty file `device_lock.<store>` in the data folder. A silent read
  of the witness answers "locked" when it is there, which is enough. A record without a witness,
  or without a passcode, means the keys were erased (`KeysErased`), also once a passcode is set
  again; a witness without a record (a new data folder) gets its record back; no passcode and no
  record, or a Keychain that refuses (status -34018 for instance), means there is no storage under
  the lock: a first key then goes under a passphrase, while for a key already recorded in the
  Keychain a refusal is an error.
- Approval. Without one, every read is silent and answers "locked". The command that meets it
  asks, from Rust, for the system's device authentication (`LAContext`,
  `deviceOwnerAuthentication`, with the title sent by the interface as its reason), then tries once
  more. The approved context is used for less than 30 seconds, counted both on the clock that
  stops while the phone sleeps and on the wall clock (`lifetime.rs`), and is invalidated when the
  window is suspended (`WindowEvent::Suspended`, sent when Drover stops being the active
  application: left, or the phone locked), never on `Resumed` or `Focused`. This relies on an
  order not proven on a device: if the authentication sheet itself suspends the window, it does so
  before the new approval is stored. A sheet left unanswered for 120 seconds is invalidated and
  counts as refused. A sheet still on screen is not cancelled by Drover: an answer that arrives
  after the window was suspended is kept as a new approval. Keys and passwords already read stay in memory until the process ends, as on
  Android: forgetting an approval closes only what has not been read.
- The held `LAContext` is declared `Send` by hand (`unsafe impl Send`, `approval.rs`). It lives in
  one mutex, which `with_approval` keeps locked during each Keychain call that uses the context, so
  it moves between threads and is never used by two at once; `Sync` is not claimed. Apple does not
  document the thread safety of this class: this rests on that reading.
- iOS leaves Keychain items in place when the application is uninstalled, so a new installation
  starts by erasing both services. An installation is recognised by the empty file
  `keychain.installed` of the data folder: present, nothing is erased; certainly absent, it is a
  first launch; when that cannot be told, nothing is erased. The order of a first launch is fixed:
  a draft `keychain.installed.tmp` is written, so that a folder which cannot be written prevents
  the erasure; both services are erased; the draft takes the marker's name; only then is the
  Keychain used. Until this has succeeded every read, write and removal fails, and each one tries
  again (`installation.rs`). A failure there is never reported as a locked Keychain, which would
  pass for a key that is still there.
- Backups. At each start, before that check, the data folder is excluded from the device's and
  iCloud backups (`NSURLIsExcludedFromBackupKey`, `backup.rs`), so that a restored phone has no
  marker, record, configuration or key file and starts from scratch, as on Android. A failure is
  reported and does not stop the start. What the web view stores for the interface (its local
  storage) is outside that folder and stays in backups; the iPhone has no dictation yet, so it
  holds no dictated text.

Keys of their own: `shelf.rs`. A machine may use a key imported for it, kept in the keychain
under `machine-key/<name>`; `config.json` holds only the names (`keys`, and `key` on a machine).
Such a key is stored when the machine is saved, and deleted when the last machine using it is
removed or given another key in the application. A name already in the keychain or cited by a
machine is never written over. It needs a system keychain, or on Android the store above: without
one, and on iPhone for now, every machine uses the default key.

## Passwords

`passwords.rs`. A machine with `signIn: password` signs in with a password in place of a key. The
type `Password` is zeroised when dropped, shows as redacted in debug output, is read from the
interface and never serialised back, and holds 1 to 1024 bytes without line break or NUL.
`PasswordBook` keeps it in memory and, where the device can protect it, on a shelf of its own:
the keychain account `machine-password/<machine id>` on Linux and Windows, the same name in the
Keystore-protected store on Android and in the Keychain on iPhone. `keepsPasswords` of the key
status says which case the device is in. A keychain that holds the device key and stops answering is an error
(`password_store`), never a silent fall back to memory.

- What is kept, on the shelf as in memory, is the password with the destination it was typed for:
  host, port, user and host key (on the shelf, its SHA-256 fingerprint). It is read back only when
  all four are those of the machine as configured now; otherwise the entry is erased where that is
  possible and the password is asked again (`password_needed`). No erase has to succeed for a
  password to stay with its destination.
- A password is stored and read back before a new machine is written to `config.json`, and deleted
  if that write fails. For a new address, port or user, the old one is erased first, then the
  configuration is written, then the new one is kept.
- It is erased when the machine refuses it, is removed or is set back to a key, and when a changed
  host key is trusted.
- A machine without a saved host key has no password on the shelf. One typed in this run stays in
  memory and is stored, bound to the key, when the first key is saved; one the shelf already holds
  is not used then.
- `passwordRefused` in `config.json` keeps a stored password from being read where an erase may
  have failed: after a refusal, and after a first host key saved while the keychain does not
  answer. It is removed when a new password is stored, or on a change to a key whose erase
  succeeded.
- A new address, port or user needs the password typed again. A test with the stored password is
  made only when address, port, user and host key are those of the saved machine.
- On a phone the one approval of an opening reads the passwords with the keys; adding or editing
  a machine and saving its host key ask for the system sheet if the store is closed.

Sign-in (`ssh.rs`), after the host key is verified: a `none` request tells the methods;
keyboard-interactive is tried where offered, and only a single hidden prompt is answered with the
password; the `password` method is used where keyboard-interactive is not offered or failed before
the password was sent. The password is sent at most once per connection, within 30 seconds. A
further prompt, a visible one or several at once is `password_second_step`; neither method offered
is `password_unavailable`. A machine that does not answer two attempts in a row after receiving the
password is left alone until Retry. The sentence OpenSSH answers to a command under an expired
password is `password_expired`.

## Configuration file

`config.rs`, `settings.rs`: `~/.drover/config.json` (application data on Android) holds the
settings and the machines with their trusted host keys, and no secret. It is validated on every
read; an invalid file is an error and is left as it is. A machine without `hostKey` is refused
(`host_key_unknown`) until the user has checked the key. The `machines.json` of version 0.1.0 is
taken over at the first start and renamed `machines.json.bak`.

## Themes

One JSON file per theme in `themes/` (`scheme`, `minimumContrast`, 15 colours of the interface
under `ui`, 21 of the terminal under `terminal`, named as xterm.js names them). No other file
holds a colour. `theme.rs` embeds the files, knows the closed list of names, reads `theme` and
`customTheme` of the settings and answers the theme to show (`theme_get`, `theme_choose`,
`theme_customize`): an unknown name is Night, and a custom value that is not `#rrggbb`
(`#rrggbbaa` for `overlay`) takes the one of its base and is listed in `ignored`, without making
the file invalid. What the interface asks to save is refused unless it is complete and valid. The
interface (`src/shared/theme.js`) turns that answer into CSS custom properties on the root
element, which every `$color-*` of `variables.scss` points to, and into the `theme` and
`minimumContrastRatio` of each terminal. Night is also in the style sheet, generated from its
file by `vite.config.js`, and `public/theme-boot.js` puts back the last theme applied, kept in
local storage, before the application loads: only checked hexadecimal values are ever written
into a style. `src/backend/mock.js` resolves the same way for the preview.

## Host keys

Adding a machine starts with a handshake that authenticates nothing and returns the presented host
key. The user compares its SHA-256 fingerprint with the machine's own, and only then is the machine
saved with that key. Every later connection offers only that key's algorithm and refuses any other
key before authentication (`host_key_changed`). Trusting a new key is a separate, explicit action.

## Adding and editing a machine

One dialog does both. The probe also returns the command that prints the fingerprint of the
presented key type, and whether the server announced itself as Windows (`OpenSSH_for_Windows`, read
from its first line before the handshake; a warning the user may pass, never a trust decision). A
connection that closes during authentication is `unreachable`, not a refused key, unless the
server said so: a server that ends the attempts by a disconnect message has refused it (OpenSSH with
`MaxAuthTries 1` sends reason 2, "Too many authentication failures"; others send reason 14, no more
authentication methods), while a network cut sends none and any other reason, such as too many
connections, stays `unreachable`. The user
may paste the output of the command: the interface compares it, and trusting stays a click.

`machine_test` then connects with the trusted host key and the chosen key, a key file not yet
imported or the password, checks that the machine can keep sessions, and stores nothing. It reports two things
only: `engine_required`, a machine the engine is offered on that does not have it, and
`tmux_missing`, a machine the engine does not exist for that has no `tmux`. The machine is saved
when it passes. On `engine_required`, adding opens a step whose button saves the machine and
installs the engine; editing saves and leaves the notice of the sidebar, so that changing a key is
never blocked. A change of
name alone is saved at once. `machine_update` keeps the id and the position: a new address or port
is written only together with its host key, and replacing the host key of an unchanged address
remains `machine_trust_host_key`.

## Refused connections

Drover does not repeat a refused attempt on its own, which a server that bans repeated failures
(fail2ban and the like) would punish:

- after a refusal, the machine is latched: tabs and listings get the same error without touching
  the network, until Retry (`machine_reconnect`), an edit of its connection or a change of the
  device key; a refused password is erased besides, so that nothing is sent until it is typed
  again;
- what the user asks again is tried again: Drover counts no refusals and imposes no wait. The wait
  is kept per machine and in memory: each start tries each machine once, several on one host included.

## Sessions and tabs

A tab is a tmux session named `drv_<session>_<kind>_<n>` (`kind`: `claude`, `opencode`, `bash`,
what the tab was created with).
A session, in the interface, is the group of tabs that share `<session>`. Nothing about sessions is
stored on the device: the list is read from `tmux list-sessions` on the machine, so another device
sees the same sessions.

The order of sessions is a tmux user option, `@drover_order`, written on every tab of each session
of the machine; sessions without it follow, by name, and a new tab takes its session's. The engine
keeps the same number for its tabs.

A hidden session is said in that number too, so that every device that lists the machine hides it
(`tmux::placement`), and the engine and its contract know nothing of it:

| Number written | Meaning |
| --- | --- |
| none, or 4294967295 | shown, no rank |
| 1 to 999999999 | shown, that rank |
| 1000000000 | hidden, no rank |
| 1000000000 + rank | hidden, that rank kept |

4294967295 is what shows a session without a rank again: an order cannot be erased, and the engine
refuses 0. A session is hidden when one of its tabs is. A reorder and a new tab of a hidden session
keep it hidden; hiding or showing writes the tabs of that session only (`session_hide`), and a
failure to write is reported. A version of Drover earlier than this one reads a hidden session as
ranked last, shows it, and shows it again everywhere when it reorders.

A name given to a tab is the option `@drover_title` of that tab (at most 64 characters, no control
character, no `|`).

`<session>` holds lowercase letters, digits and dashes, 32 characters at most. A renamed session
shows what was typed: a name that needs more than that is written in `<session>` itself, after
`t--` (`names::session_name_for`, read back by `typed_name`), so nothing else is stored and every
device reads the same name. There `a-z` and `0-9` stand for themselves, `-` is `--`, `A-Z` are `-a`
to `-z`, `.` is `-0`, a space is `-1` and any other character is `-9<hex code point>-`. A plain name
is written as it is. A name too long once written is refused, never cut. Commands carry only the
written name. The order of machines is the order of the `machines` array of `config.json`.

- Create: `tmux new-session -d`, then, for an agent, its command is typed into the shell with
  `send-keys`, as a user would. Leaving the agent returns to the shell.
- New session: a shell in the home directory, under the reserved name `auto--<n>`. It is shown under
  the name of the folder of its first tab, read at every listing; the tmux session is not renamed
  until the user renames it.
- New tab: in the current directory of the tab being looked at.
- Shown kind: read at every listing from the program in the foreground of the tab, from tmux and
  from `ps` for a program whose process has another name. A tab under ten seconds old keeps the kind
  it was created with. A program behind `ssh`, `sudo` or a container shows as Bash.
- Attach: one SSH channel with a pseudo-terminal running `tmux attach-session`.
- Close the application or lose the network: the channel ends, tmux keeps the session.
- Stop a tab: `tmux kill-session`, as soon as its close button is used.

One SSH connection per machine carries all its channels; it is reopened when needed.

### Names and order shared between devices

`shared.rs`, with the merge in `manager.rs`. Each machine holds its own name and rank, one line
each, in `~/.local/share/drover/machine/<id>.name` and `.rank`, where `<id>` is `/etc/machine-id`,
or `default` where there is none, so that machines that share a home folder keep their own. A
Windows machine, this computer included, holds `machine.name` and `machine.rank` in `drover-engine`,
under the local application data. A file is written to a temporary one, then renamed; on Linux and
macOS it is readable by the account only.

The listing script reads the first line of each file, 512 bytes at most (`head`, started only for a
file that exists), a final carriage return left out, before the sessions, and prints three lines (`__drover_machine_account`,
`__drover_machine_name`, `__drover_machine_rank`); the core keeps the first of each. Writing is
`tmux::share_command`, with the values validated and quoted. It replaces a value only where the
machine holds nothing, the value the device last saw, one it sent and got no answer about, or the
new one, then prints what the machine holds; where that is another value, the core takes it and
drops its own. A value is noted as sent once the machine is connected, eight at most, so that
reading it back is not taken for another device's change. Two devices that write in the same
instant are not locked against each other. This computer is read and written the same way
by the core itself (`local.rs`). Linux and macOS machines need no engine change.

`shared.json`, beside `config.json`, keeps for each machine the last value seen and a change not yet
sent, with the host, port and user they were recorded for: what no longer matches an entry is not
used. A value that changed on the machine is taken; a change made here is written when the machine
answers, unless another device wrote first; a value that disappeared is written again; a machine
that holds nothing the device has seen is given the name and rank the device has for it, as soon as
it is read, so that the first device to read it gives them. The default name of this computer is not written. A machine the device has never read is given no rank. Ranks are spaced so that a
move usually rewrites one. Machines without a rank keep their place and the others fill the
remaining places. A listing answers before anything is written: the application publishes after it,
and a failed write waits 5 minutes, a new change or a listing that failed. A `shared.json` that
cannot be used stops the sharing only: listings and changes to the machines go on, and a failure met
during them is only logged to the console.

What comes from a machine is untrusted: a name of at most 64 characters, with no control, invisible
or direction-override character, not looking like the name of another machine of the device
(capitals, spacing and emoji variant aside) or like « This computer », and a rank in bounds; anything else leaves the local value. Nothing but the name and the place is taken, and
nothing is read before the host key is checked. Two entries of a device that reach one account keep
one place: only one follows.

A Windows machine over SSH is read and written by its session engine, from 0.34.0
(`windows_cli::SHARING`; [session-engine.md](session-engine.md#the-name-and-place-of-a-windows-machine)),
where its SSH server opens a shell of Windows; one that opens WSL is a Linux machine. The core asks
the engine's version before it sends a word that writes, and sends none to an older engine: the
machine is left unshared. Its listing says `lacksNames`, for which the column shows the usual
update button, labelled « Update the engine »: the engine is not outdated for anything else, and
nothing is installed without a click. Every click that installs or updates the engine of a Windows
machine over SSH replaces one older than `SHARING`, never by an older one. While Drover installs an
engine, it does not list that machine on its own.

### A lost or slow connection

A command that gets no answer in 20 seconds is followed by one SSH ping of 10 seconds
(`ssh.rs`). A machine that answers it, or whose terminals still receive bytes, keeps its
connection and is listed as slow (`machine_busy`); otherwise the connection is closed and its
terminals end with `terminal:exit` saying that the link was lost. The interface
(`src/shared/link.js`) then keeps the last screen of each terminal of that machine, drops what is
typed while it has no link, and tries again: each terminal at once when the machine answers, then after 1.5, 3, 6 and
12 seconds, the machine after 5, 10, 20, 40 then every 60 seconds, on the listing that already
runs every five seconds and never while an attempt is pending. A refused key or a changed host
key is never retried by itself, and neither is a refused password.

For the first 20 seconds of such a failure the interface says only that it is resynchronising,
with a small card that appears after half a second; the red message, Retry and the offline mark
of the column come after that. After a reattachment the card stays until the first bytes arrive.
An attachment that has not returned after 20 seconds, or an attached terminal that has drawn
nothing 20 seconds after it, is given up and closed, and the red card offers Retry. The card a tap
on Retry asked for lasts 20 seconds; where the list of the
machine fails meanwhile, it can stay about half a minute.
A line warns when something typed just before or during the cut may not have reached the machine;
nothing is kept or sent again.

Nothing is listed or retried for a terminal whose link is lost while the window is hidden. When
the window shows again, when the system says the network is back, or when the five-second timer
finds that it slept for more than 15 seconds, the interface looks at every remote machine again:
`machine_check` sends one SSH ping on the connection that is held and closes it if neither a
reply nor a terminal byte arrives within 3 seconds (`ssh.rs`), then the machine is listed. A
connection that is sending a file (a pasted image, the engine) or waiting for a command that changes
the machine (a tab or a session created, renamed, ordered or closed, a hook) is kept without being
asked: closing it could cut the change in half, and a change the check finds cut is not sent a
second time. Reads and listings keep no link. The check opens no connection and does not lift the latch of a refused attempt. A machine that
refused the key or whose host key changed, and this computer, are left alone.

## This computer

`local.rs`, `ask.rs`. A machine with `local: true` has a name only and is never connected to:
`LocalEngine` writes the engine carried by the application into the user's own folders
(`~/.local/share/drover/engine/drover-engine` on Linux, `drover-engine\drover-engine.exe` under
the local application data on Windows), checks the file before it takes its place, and drives it
as a child process. One conversation (`drover-engine ask`) stays open and answers the listing and
every action; a terminal is a second process, `attach --frames`, whose input carries keys and
sizes in frames. This needs the engine of 0.29.0 (`engine_cli::CONVERSING`, the one that gives a
tab the size of the client last used; the tabs are kept since 0.24.0, conversations came with
0.10.0): an older file is listed as to update, and each listing
starts it once to ask its version. A Windows engine, on this computer or over SSH, is to update
below 0.29.0 (`windows_cli::NEEDED`); 0.10.3 brought
its console host (see The session engine on a machine). Since 0.10.2 a
PowerShell tab runs a typed `claude` where its script would be refused: the shell is started with
`-NoExit -Command` and the fixed text of `windows_text::session_aliases` when
`windows_text::words_behind_scripts` finds such an install, and with `-NoLogo` alone otherwise.
Such an install has `node.exe` beside the `.cmd` file or, since 0.10.4, a `.cmd` file that
`windows_text::single_program_of` reads as the one `npm` writes for a program (eight fixed lines,
then one quoted `.exe` under `%dp0%` and `%*`), with that program on disk; the text of the file
only decides, and PowerShell checks the same shape before it makes the alias.
The core offers this
computer only where the application carries the engine of the system it runs on (`Drover::
on_this_computer`): Linux x86_64 desktops, and the Windows application. It is listed once at most.

## The session engine on a machine

`crates/drover-engine` is a static Linux binary (x86_64, musl) carried inside the application
(`engine_bundle.rs`, feature `bundled-engine`). Every released application also carries the engine
built for Windows and its two console files (feature `bundled-windows-engine`; the Linux and
Android builds are given them by `DROVER_WINDOWS_ENGINE_DIR`, see `docs/building.md`): with it the
core drives a Windows SSH server through that engine, and the Windows application also offers this
computer (`windows_cli.rs`: it reads which shell the server
opens, cmd, PowerShell or Git Bash, and installs with one PowerShell script that checks the file
before it places it); a build without it refuses a Windows machine. On Windows a tab runs
PowerShell in a pseudoconsole and the daemon is reached through a named pipe that only the same
user, at the same integrity level, may open (`crates/drover-winsys`, which holds the unsafe
calls to Windows, as `crates/drover-apple` holds those to Apple: the iPhone Keychain, the
device authentication and the exclusion from backups). None of the Windows paths has been tried on
a real machine yet.

The Windows engine does not use the console of Windows when two files of Microsoft are beside
it: `conpty.dll` and `OpenConsole.exe` of the package Microsoft.Windows.Console.ConPTY, which the
Windows application carries (`engine_bundle::CONSOLE_FILES`, fetched at build time by
`scripts/fetch-conpty.ps1`, see `docs/building.md`). The console of Windows keeps a status query
for itself and loses a reply typed to a program; this console host passes both.

- **Placing them**: `LocalEngine::install` and `Drover::install_on_windows` place the two files
  before the engine. A file is written under another name, compared (bytes on this computer,
  SHA-256 in `windows_cli::console_script` on a machine), then given its name. On this computer,
  `LocalEngine::install` asked again with the version already installed puts back a console file
  that is missing or differs (`repair_beside`); over SSH that install changes nothing. A file already
  there is kept, whatever it holds, unless the click replaces an older engine: then one that
  differs is moved aside and replaced, and put back if that fails.
- **Using them**: once per daemon, `shell::console_host` computes the SHA-256 of both files beside
  its own program and compares them with `windows_text::CONSOLE_FILES`. Only then
  `drover_winsys::Host::load` loads the library, by an absolute path and with
  `LOAD_LIBRARY_SEARCH_SYSTEM32`, so that what it imports comes from `System32`. Anything else,
  a load that fails included, leaves `CreatePseudoConsole` of the system: the tab works and shows
  no state.
- **The reply on Windows** (`platform/windows/tab.rs`): written only when the tab runs in that
  console host, and only when the job of the tab holds a program other than its shell, which is
  where PowerShell's line editor would show the reply as typed text; once per such program until
  something is typed. The write takes the turn of the tab's input only if it is free. The input
  of a tab is a pipe opened for overlapped writes (`drover_winsys::Feed`, a named pipe with one
  instance, reserved for the user as the engine's own pipe is): a reply that Windows does not
  take at once is cancelled (`Feed::write_without_waiting`), which a full input does. The
  engine cannot read the input mode of a console it is not attached to, so a program other than
  the shell that asks without reading leaves the reply to the next reader; attaching to that
  console would expose the daemon to its control events.
- **Measured on GitHub's runners** (Windows Server 2022 and 2025): the console host asks the
  window for its device attributes when a tab starts. A window that never answers does not slow
  the start, so the engine answers nothing in its place. A device attributes request of a program
  goes to the window, and stays unanswered with none attached, as on Linux. After a tab starts
  and after each change of size, the console host asks the window where its cursor is
  (`ESC [ 6 n`) before the next thing a program does with the cursor, and waits for the answer
  for half a second at most (`WaitForConptyCursorPositionToBeSynchronized` in Microsoft's
  source). xterm.js answers it. The test windows that did not answer it measured that half
  second once per size (first command about 0.55 s instead of 0.05 s, the next ones the same in
  both consoles); the engine answers nothing in the window's place, since two answers would give
  the second one to the program as typed text.

On a Linux machine it lives in one file,
`~/.local/share/drover/engine/drover-engine`, and holds tabs in a daemon reached through a socket
in `/tmp/drover-<uid>/2/`. It relays the bytes of a program as they come and adds none to that live stream;
on attach it first sends a reset, the history it holds and a redraw. Scrolling belongs to xterm.js.
It keeps the list of its tabs on the machine and opens them again after a restart
([session-engine.md](session-engine.md#the-list-of-tabs)).

### One list on a Windows administrator account

The level of a process is part of its pipe name and of its list of tabs, and neither side trusts a
lower one. An administrator gets the high level over SSH and the medium one at the PC, so both use
the medium one: an elevated engine starts itself again at that level and passes it the request
([session-engine.md](session-engine.md#an-elevated-engine-on-windows)).

### States

A program says what it is doing with the Program Status Protocol, `OSC 7501`
(`crates/drover-engine/src/status.rs`). The engine reads these reports where it already reads the
output for its history (`Capture::unhandled_osc`), and the bytes still reach the window unchanged.

- **What is kept**: per tab, at most 64 records, each an identifier, a state, the kind of a wait
  and the time of the change. `msg`, `title`, `app` and `progress` are never stored, decoded or
  listed; only their length is checked, as the limits of the specification ask. A report that
  breaks a limit, or holds a `;`, is ignored whole. A full reset (`ESC c`) removes every record.
- **What is shown**: one word per tab, in this order when records differ: `waiting` (`blocked`),
  `working`, `failed` (`error`), `done`. `idle` straight after `working` or `blocked` counts as
  `done`, because OpenCode reports no `done`; `idle` after a reported `done` or `error` is rest. No
  record, or rest, gives no line.
- **When it ends**: each record keeps the foreground process group of the terminal at the moment
  it was read. At a listing, `working` and `waiting` records whose group is no longer in front are
  dropped; `done` and `failed` stay until the program or a reset removes them. There is no timer.
- **The reply**: a program that asks (`OSC 7501 ; ?`) gets `ESC ] 7501 ; ? ESC \` on its input,
  from the engine, so that it works with no window attached (on Windows only in the console host
  of the package, see above). The thread that reads the terminal
  makes one attempt that never waits, after it has released the screen; a full input drops the
  reply. At most one reply is written per piece of output read. It is the only thing the engine
  writes to a program. The reply is the query itself, so one that comes back must not be answered
  again: none is written while the terminal would echo it as it is (`ECHO` on and `ECHOCTL` off;
  `stty -echoctl` and a file shown with `cat` were enough), and a foreground process group is
  answered once until something is typed into the tab, which ends the loop of a program that
  copies its input to its output.
- **The list**: after the row of a tab,
  `//state|<tab>|<working|waiting|done|failed>|<permission|question|auth|>|<since>`. `since` is
  the time of the change in milliseconds, to be compared for equality only. A client of 0.8.0
  skips the line, because it reads only rows that start with `//|`. The core reads it only before
  `__drover_tmux`, for a tab the engine listed and a word it knows (`tmux::parse_list`), and gives
  `Tab.state`: `null` or `{ name, kind, since }`.

A state is what a program wrote, not a fact checked by Drover: any program, or a file shown with
`cat`, can write one. It is displayed and nothing acts on it.

### Other agents, and states told by a hook

A tab names the program in front by its command word, from one closed list that the engine
(`names::AGENT_WORDS`) and the core (`names::AGENT_COMMANDS`) hold and a test compares: `claude`,
`opencode`, `opencode2`, `codex`, `copilot`, `pi`, `omp`, `qwen`, `hermes`, `kimi`, `grok`,
`mastracode`, `kilo`, `kilocode`, `qodercli`, `qoder`, `droid`, `devin`, `cursor-agent`, `agy`.
The interface opens shell tabs only: an agent is typed there. An agent that writes OSC 7501 itself is read as above, whichever it is.

For an agent that reports nothing, the engine can be told by the agent's own hooks:

- every tab's shell gets `DROVER_TAB`, a token made when the tab is created, never its name;
- `drover-engine report <working|waiting|done|failed|clear> [permission|question|auth]` gives
  that state to the daemon for the tab of that token and for no other. It reads no input,
  prints nothing and always ends with 0, also without `DROVER_TAB`, without a daemon or with
  words it does not know. The state is kept like a reported one (`status::HOOK_ID`), ends with
  the program in front, and is dropped as soon as that program reports by itself;
- `drover-engine hooks <status|install|remove> [claude|copilot|grok]` runs on the machine, in the
  command itself and never in the daemon. Claude Code's is not a state hook: its one file,
  `~/.claude/skills/drover/.claude-plugin/plugin.json`, runs `drover-engine said`, which hands the
  last reply to the daemon (§ Spoken replies). It is written only when `~/.claude` exists and that
  folder holds nothing else, and removed only when it is the exact file install writes, with the
  two folders of its own. For the two others, install writes `~/.copilot/hooks/drover.json` or
  `~/.grok/hooks/drover.json` only when the agent's folder exists and that file does not; remove deletes the file when it
  is what install writes or when every command in it is the reporter (`hooks::is_of_the_reporter`,
  so that a file written by another version stays removable), and the `hooks` folder when it
  is then empty. Every written
  command ends so that it cannot fail (`>/dev/null 2>&1 || :`, or a PowerShell `try` and
  `exit 0`), except Claude Code's on Windows, which starts the engine directly. Anything else is
  refused
  (`hook_taken`) and left as it is. The files are read and changed on the machine: nothing of
  them goes to the client, a log or an error. Grok runs a hook through a shell, so
  its hook is written on Linux only, and only when the engine's path is plain;
- no hook is put on a tool about to run or on a permission whose answer is read from the
  hook: Copilot's `preToolUse` and `permissionRequest` are not used, a wait is told by its
  `notification` event. The end of a turn (`Stop`, `agentStop`) and its start for Copilot and
  Grok are events these agents let a hook answer; the reporter prints nothing and ends with
  0, which they read as no answer.

The core sends the two words of a closed list (`hooks::HookAction`, `hooks::HookAgent`) through
`engine_cli::hooks_command` or `ask::hooks`, and reads back only `//hook|agent|standing` lines.
An engine that does not know the command answers `usage`: the interface then offers the update
(`engine_cli::RECOMMENDED`), which is the user's click like any other engine update. The same update
is offered for an engine older than that version (`behind` in the listing). When spoken replies are
on, the window of a machine reads the hooks by itself and shows them if there is an update to offer.

### States of a Claude Code tab in tmux

tmux passes no status report on, so for a tab that tmux keeps the core asks Claude Code
(`tmux::list_command_asking_claude`, `watch.rs`). The engine and the interface take no part in it.

- **The pid**: the foreground line of a listing ends with the pid of the program in front,
  `__drover_foreground|<tty>|<claude|opencode>|<pid>`. `Tab.pid` holds it for a Claude Code tab and
  is never serialised.
- **The question**: when the core asks for it, the listing ends its tmux part with
  `timeout -k 1 3 <claude> agents --json </dev/null 2>/dev/null`, run from `/` with
  `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` (without it each call opens connections), never
  with `--all`. `<claude>` is `command -v claude` when that is a path, else
  `$HOME/.local/bin/claude`. Without `timeout`, or without that file, nothing runs. The script is
  constant: no value of the interface or of the machine reaches it.
- **Bounded**: Claude Code is stopped after 3 seconds and killed one second later. The reader of
  its answer runs under `timeout -k 1 5`, reads the pipe as it comes (`-W interactive`, passed only when
  `awk -W version` names `mawk`, which otherwise waits for the end of the input) and leaves as soon as the array is
  closed, so a child
  that Claude Code left with the pipe open holds nothing: the listing is held about 5 seconds at
  most, and nothing of the question is tied to the output of the listing.
- **What leaves the machine**: a constant `awk` program reads the answer as JSON, strings and
  nesting included, and prints `__drover_agent|<pid>|<busy|waiting|idle>|<permission|question|>`
  for each object of the top-level array whose `pid` is a number and whose `status` is one of
  those three words. `waitingFor` gives the kind: `permission prompt` and `sandbox request` are
  `permission`, `input needed` is `question`, anything else is no kind. `cwd`, `name`,
  `sessionId` and every other field stay on the machine and are never logged. A closed array
  is followed by `__drover_agents`: without that line the question got no answer.
- **When**: only in the listing the interface asks for (`sessions_list`), never in the one that
  precedes a rename, an ordering or a new tab; at most every 15 seconds per machine
  (`watch::INTERVAL`), and only if the listing before it showed a tmux tab with Claude Code in
  front. No timer: the interface already lists every 5 seconds, so a state is up to about 20
  seconds late. After three questions in a row that brought no answer, or an answer without any
  watched pid, the next ones are 10 minutes apart until one brings a state or another Claude
  Code comes in front of a tab.
- **What is shown**: `busy` is `working`, `waiting` is `waiting` with its kind, `idle` is `done`
  only after `working` or `waiting` was observed for that pid, as the engine does with a
  reported `idle`. A pid the answer does not hold, or one with an unknown status, shows nothing
  and forgets what was observed. A question without an answer (timeout, error) changes nothing:
  the last state stays, so one slow answer does not lose `working`. `since` is the clock of the machine at the listing
  that saw the change, in milliseconds.
- **What is kept**: per machine, in memory, the last state of each watched pid. It is kept
  between two questions, follows a tab that is renamed, and goes when another pid is in front
  of the tab or when Drover stops. A record of the engine always wins, and a tab the engine
  keeps is never given a state this way.

Limits: `done` exists only if Drover was running while the work went on; a session waiting for a
scheduled wake-up is `idle` for Claude Code and so looks finished; OpenCode has no such command
and shows nothing in tmux; a folder name with a line break can write one of these lines, like
any program can write a state.

### Two daemons after an update

A daemon started by the engine of 0.7.0 or 0.8.0 knows no state and cannot be restarted without
ending its tabs. The engine therefore numbers its daemons by generation (`runtime::GENERATION`):

- the earlier daemon listens in `/tmp/drover-<uid>/` and runs as `serve`; this engine starts its
  own as `serve 2`, in `/tmp/drover-<uid>/2/`, with its own lock, so neither is taken for the other;
- `list`, `order` and `stop` ask both; `has`, `kill`, `title` and `attach` go to the daemon that
  holds the tab; `rename` checks every new name in both, then asks both; `new` refuses a name the
  earlier daemon holds, then always uses the daemon of this generation, which it starts if needed
  (`client::Daemons`);
- this engine never starts a daemon of the earlier generation, which ends as before, with its
  last tab.

The two checks of a name are not one operation: two clients that create or rename the same name
at the same moment, one in each daemon, could both succeed. Names come from the one merged list,
so it takes two Drover windows acting within the same instant.

The core keeps no memory of which machine has it. Every script sent starts by looking for that
file and asking its version (`engine_cli::locate`); the listing, the check and the creation scripts
then give a verdict (`tmux.rs`), in the same run, so there is no extra round trip. The engine is
offered on the system this build carries it for (`engine_bundle::bundled_system`, `uname -sm` on
the machine, asked only when no usable engine is there). On such a system it is required: nothing
new is started without it. Elsewhere, and in a build without an engine, `tmux` keeps the sessions.
Every script goes to the machine as one argument of `/bin/sh -c` (`names::through_sh`, called in
`manager.rs`), written so that bash, zsh, dash and fish read the same words: the login shell only
starts `sh`.

| Machine | Tmux sessions | New session or tab | Listing says |
| --- | --- | --- | --- |
| Engine ready | listed, usable | engine | nothing |
| Engine offered, file absent | listed, usable | refused | `engine_required`, offers to install |
| Engine offered, file there but unable to run | listed, usable | refused | `engine_unusable` |
| Daemon running, file gone | listed, usable | refused | `engine_lost`, offers to install |
| Daemon running, file unable to run; or mute | listed, usable | refused | `engine_unreachable` |
| Another contract | listed, usable | refused | `engine_version` |
| Runtime directory refused | listed, usable | refused | `engine_unsafe` |
| No engine for this system, `tmux` there | listed, usable | tmux | nothing |
| No engine for this system, no `tmux` | none | refused | error `tmux_missing` |

`sessions_list` returns `{ sessions, engine, outdated }`: what could be listed, the refusal if
there is one, and whether a working engine is older than the core needs (`engine_cli::NEEDED`),
which blocks nothing and is what the update button is shown for. `__drover_tmux` separates the engine's rows from those of `tmux`, and each tab says which one
keeps it (`Tab.engine`). In the states where engine sessions may be hidden (`engine_lost`,
`engine_unreachable`, `engine_version`, `engine_unsafe`) the interface keeps the engine tabs it
already shows (`src/shared/sessions.js`), and renaming, ordering, hiding or showing sessions is
refused, because the list may be incomplete. The machine itself enforces the rule: the creation script ends before
starting anything when the verdict refuses.

| Action | On a tab of the engine | On a tab of `tmux` |
| --- | --- | --- |
| List | `drover-engine version`, `drover-engine list` | `tmux list-sessions` |
| New tab | `drover-engine new <tab> --cols --rows [--directory] [--order]` | `tmux new-session` |
| Title, stop, attach | the engine when `drover-engine has <tab>` says the tab is its own (`attach` gets `--history` from the scrollback setting) | tmux |
| Rename a session | every new name is checked in both; each tab is renamed where it lives | tmux |
| Order, hide, show | `drover-engine order <n> <tabs>` | the tmux option `@drover_order` |

Names never collide because they are chosen from the one list. An engine that answers another
contract number than the core's (`engine_cli::CONTRACT`) is neither driven nor replaced.
`CONTRACT` stays 1 as long as the list only gains lines an earlier client skips.

- **It does not answer** (its code `unreachable`, or a failure of `list`): `engine_unreachable`.
  For one tab (`has` failing other than "unknown tab"), the script uses tmux only if tmux holds
  that very tab; otherwise it ends with a non-zero status. `attach` then writes nothing: a pane
  receives no byte that a program did not write, so its reconnection delays keep growing and stop
  after the last one. A live daemon with no engine to ask never counts as "no engine": `engine_lost`
  when the file is gone, `engine_unreachable` when it is there but unable to run. Titles, renaming
  and ordering fail, and `attach` falls back to tmux only for a tab tmux holds. A daemon counts as
  live only when `/tmp/drover-<uid>` and an `engine.sock` in it or in its folder `2` belong to
  the account (`[ -O ]`) and `/proc/net/unix` lists that path as listening now
  (`engine_cli::locate`, function `held`). A
  socket left by a killed daemon, one in a folder of another account, or a machine without `/proc`
  changes nothing.
- **The file cannot run there** (not executable, or `version` prints nothing, and there is no
  daemon): no engine session can exist. Where the engine is offered it is `engine_unusable`: the
  file is never written over, so nothing is offered until the user removes it. Elsewhere the file is
  ignored.
- **Its runtime directory is refused** (`unsafe_runtime`): every engine command fails with
  `engine_unsafe`, since a daemon may still hold sessions there.
- **Another contract**: `engine_version`; only `version` is ever asked of it.

Installing is `Drover::engine_install`, called by the command `engine_install(machineId)` and by
nothing else: no listing, test, reconnection or timer reaches it. It uses the machine's connection,
so the host key has been compared first. The click is for one machine but the file is written in
the account's home folder: where machines share that folder, the consent covers each of them, and
every x86_64 Linux machine among them finds and uses the file from then on.

1. `engine_cli::survey_command`: `uname -sm`, and whether the file exists. A system outside the
   closed list gives `engine_unsupported`. A file already there is written over in one case only:
   it answers the same contract, and its version is below `engine_cli::NEEDED` and below the
   version of the engine this application carries (`Survey::Replaceable`, step 3). An engine of
   the same contract that is recent enough counts as installed, whatever its digest (each client
   carries its own build of the engine, so digests differ between clients); anything else gives
   `engine_version`.
2. `engine_cli::install_command`, with the binary on standard input: `umask 077`; refuse without
   `sha256sum`; create the directory with mode 700; write to a temporary file in it; compare its
   SHA-256 with the digest built with the application (64 hexadecimal characters, or the command is
   not built); mode 700; `ln` to the final name, which fails if a file appeared meanwhile (refusal `present`) or if the
   name cannot be given (`place`); compute
   the SHA-256 again on the file as placed; run `drover-engine version` and check the contract. Any failure removes the temporary file, the
   file if it was placed, and the directory if empty, and gives `engine_install_failed`.
3. `engine_cli::replace_command`, for a replaceable engine, with the binary on standard input:
   `umask 077`; refuse without `sha256sum`, or if the file to replace is not a regular file; write
   to a temporary file beside it; compare its SHA-256; mode 700; run `version` on the temporary
   file and require exactly the version and contract of the engine carried; run `version` on the
   file in place and require exactly what the survey found; then `mv -f`, one rename. Any refusal
   removes the temporary file and leaves the engine in place as it was. A running daemon keeps the
   program it was started from, and its tabs.

Removing it is done by hand (`docs/session-engine.md`); the interface has no command for it yet.

## Pasted images

`images.rs`: a terminal pane that receives an image from the clipboard sends its bytes; the core
checks the format (PNG, JPEG, GIF, WebP) and the size (10 MB), names the file itself, writes it
through the standard input of a command to `~/.cache/drover/images` (readable by its owner only),
and the pane types the returned path into the terminal. Ctrl+V is left to the system, so it no
longer reaches the remote program as a control character.

## Selection, Copy and Paste by finger

On a touch screen only (`pointer: coarse`), `src/panes/touchSelection.js` turns the `contextmenu`
that the web view sends for a long press into a selection of xterm.js itself: the word, or the
whole address (`selectedText.js`), with two handles and a small bar drawn over the terminal
(`SelectionTools.vue`, placed by `barPlace.js`). No timer is involved, and the terminal's events
are listened to only while something is open. `select()` also works under a program that follows
the mouse, and nothing is sent to it. While a selection is open the output is held and not written
(`heldOutput.js`), 2 MiB at most, above which the selection closes; the held text counts as not
drawn for dictated text, which waits. A handle dragged past the edge scrolls the history of the
normal buffer only. A copy of several lines loses a `│` or `┃` edge when every line that reaches it
has one. The selection closes on a tap elsewhere, a change of tab, a veil, an exit, a resize and a
key sent from the bar under the terminal; while output is still held, Enter (from that bar or the
on-screen keyboard), the digits of that bar and the send arrow close it and send nothing, since the
screen they act on is out of date (`selectionClosing.js`). A clipboard request (OSC 52) found in the
output a Copy releases is ignored, so that it does not replace what was copied. Paste reads the clipboard through `clipboardRead` of the backend: on Android the web view
refuses `navigator.clipboard.readText()`, so `ClipboardPlugin.kt` returns the text of the first
item. Control characters are removed and no Enter is added after the text. tmux takes a bracketed
paste itself, so in a tmux tab a program without bracketed paste can receive the line breaks as
Enter, as with a paste on a computer.

## Panes

`src/panes/index.js` returns the component that displays a tab. Contract: props `machineId`, `tab`
(`tmuxName`, `kind`, `index`), `active`; optional exposed methods `sendKey(sequence)`, `armCtrl()`,
`disarmCtrl()`, `openKeyboard()`, `ctrlArmed`, used by the touch key bar, and `ready`, `hush()`,
`insert(text)`, `attached`, `offering`, `sendable`, `settle()`, `edits()` and `submit()`, used by the
mic and the send arrow.

A touch screen has no text field of Drover's: the program's own prompt is the input line. Under the
terminal, `ControlBar.vue` is a bar of one height on every tab: the button that opens the keys
above it at the left, the mic and the send arrow at the right. While the agent of the tab waits,
`AnswerKeys.vue` takes their place, once no finger is down and no on-screen keyboard is open; until
then the mic stays, greyed, and the keys button bears an amber dot. While free listening is on, the
mic stays beside those keys. A dictation in progress keeps
its square: the answers come once it is over. The bar draws nothing over the terminal and never
appears or goes, so the size sent to the machine does not change with it. The mic is greyed while
its tab is not attached, redraws after a cut, or is covered by the list of tabs or a dialog.

On a computer the same bar is shown under a tab of Claude Code or OpenCode while voice to text is
not off, with the mic and the arrow only: no keys button and no answers, a keyboard makes them
useless. It comes and goes with the tab and the setting, never while typing or dictating, so an
agent tab has one size and a shell tab another. Each pane is fitted when it is shown: going from one
to the other resizes nothing that stays hidden. The mouse keeps the focus in the terminal, and
`hush()` leaves it there.

## Voice to text

`fleet.voice` is what `voice_get` answers (`src/backend/voice.js`): who transcribes (`off`,
`device`, the phone's own service, or `server`, a service of the user's), the choices of this system,
the address, the model name (empty unless one was typed), and whether a key is saved or was refused. It is
read at start-up, without holding it back, and each time the settings page opens. The key goes to the
core, with the address typed beside it, and never comes back: the core refuses a key for another
address than the saved one, and the page keeps the key field read-only while the two differ.
Choosing another transcriber drops the recording and ends free listening, and
the core sends nothing unless the transcriber is `server`. The call uses an HTTP proxy named by the
environment and is refused where that proxy is a SOCKS one (`service.rs`). The call posts the sound as
`file`, with `language` and `model` only when they are set; the model is checked when it is saved and
again before each call. A computer starts off, a
phone with `device`. With `off` no mic is drawn,
no screen is watched for a prompt and no shortcut is taken. `VoiceSettings.vue` is the page
« Dictation » of the settings, and its server is on a page of its own. Dictation and spoken replies
have two separate servers, each with its own address, key and model, and nothing goes from one to
the other.

With `server`, `dictation_start` and `dictation_heard` keep their names and answers, and no partial
text is shown. When the recording stops by itself, the core says so on the channel of
`dictation_start` with `{ ending: true }`. The service may take about as long as the speech lasted:
meanwhile the bar reads that the words are being written and a cross takes the place of the mic, to
discard them (`dictation_cancel`, which ends `dictation_heard` at once; the request given up no
longer holds back the next one, and a refusal it still brings is kept). An empty reply means that
nothing was heard: nothing is inserted. A key refused, missing or paused ends free listening at once.

On a computer a shortcut does what the mic does, Ctrl+Shift+D unless changed in the settings,
Keyboard (`drover.shortcuts`, in `src/shared/shortcuts.js`). `ControlBar.vue` takes it in capture on
the window, so that it never reaches the terminal, and leaves it alone under a dialog. Where a hold
starts free listening, the shortcut acts when its key, or one of its modifiers, is released, and held for
two seconds it starts free listening while still down (`src/shared/shortcutHold.js`); elsewhere it acts
at once. It needs Ctrl or Alt with a key, or F1 to F12; a shortcut already listed, Ctrl with a
letter alone and AltGr are refused. Nothing is taken outside Drover's window.

`src/panes/promptWatcher.js` tells whether the prompt of an agent is on screen, for the arrow. It
knows the input box of two agents, from their screens: Claude Code, the lowest `❯` (`>` on Windows,
or `!`) row between two rules, whichever its renderer, and OpenCode, the block of `┃` rows closed by
`╹▀`. For the arrow it reads rows only while one is offered, in the pane on screen, after a drawing
of the terminal; no timer runs. A menu, a permission question, a full-screen program or a history
scrolled back has no prompt, and so a greyed arrow.

A question of Claude Code takes words on one of its numbered rows, « Type something else », and
dictated text may go there too (`onAnswerRow`), though the tab waits. The row is recognised only
when all of this holds, in a tab of Claude Code whose screen is neither scrolled back nor in the
copy mode of `tmux`: the cursor is inside the words of a `❯ N.` row, or of the rows they wrap onto
(on a numbered option it stays on the `❯`); and what is under it ends with the keys of a question,
« enter to submit … esc to cancel », or « enter to confirm … esc to cancel » for a row with a box
to tick. A permission menu, the plan approval and its « Tell Claude what to change » have neither.
It is not the prompt: no send arrow is offered there, and the user submits with Enter or ↵. Only a
dictation started with the cursor on that row is pasted there: a text kept for the prompt waits for
the prompt. Seen
with Claude Code 2.1.358; another wording of that line would only leave the mic greyed. The row is
read from the cursor, after a drawing, only while the tab waits and is on screen with voice to text
on, and once more before the paste. Only a dictation asked for with the mic goes there: free
listening keeps refusing a tab that waits. On a touch screen the bar does not offer the mic there
yet.

Nothing dictated is pasted on a screen without a prompt either: before a paste the screen is read
once (`createPasteGate`). A tab of Claude Code or OpenCode takes the text only where its prompt is,
or on the free-text answer above; a shell tab or another
agent refuses it over a history scrolled back and, for a tab of the engine, over a full-screen
program (`tmux` always draws one, so its tabs are not told apart there); no tab takes it before it
has drawn anything. A refused text is kept like one for a tab that waits, and only while one is kept
is the screen read again, after each batch of output or drawing.

`src/shared/press.js` makes the mic and the arrow act when the finger or the mouse button lifts over
them, except for a hold of two seconds on the mic, which acts while still pressed and leaves the
release nothing to do. It cancels the touch events, so that the browser makes no click, long press
or keyboard out of them; a click without either (keyboard, screen reader) acts as usual. What is
under a finger does not change until it lifts, or until the hold acts. On a touch screen, while the
keys are folded, the arrow and its empty place also take the touches just above the bar: a finger
that lands there would otherwise reach the terminal, which opens the keyboard. A message of the pane
with its button, or a selection, takes those touches back while it shows. A finger that moves
further than a tap does on the arrow sends nothing.

Once a dictated text is pasted into a tab of Claude Code or OpenCode, the arrow sends it with one
Enter. It takes the mic's place at the right end and the mic stands beside it; while dictating, the
square stands there too and the end stays empty, so that the square is never where the arrow
appears. `src/shared/sendControl.js` holds whether it is offered: once the words are seen in the
prompt, the arrow stays while the message is corrected, with the keyboard open or closed, until the
prompt is seen empty (sent with the keyboard's Enter or erased; dim text, a placeholder and the
cursor do not count), a lost connection or a change of the program in the tab. It is greyed, and sends
nothing, while the prompt is out of view, and hides while the prompt is covered. A tab that is not on screen is not read, so a prompt changed from
another device may keep the arrow. What is typed or pasted after a dictation is counted (`edits()`): keys, pastes, words being
composed and text the keyboard puts in by itself.
`src/shared/useSend.js` first ends a word the keyboard is still composing (`settle()`), reads the
states again and sends nothing to a tab that waits, nor to one that reports states and could not be
read, nor once something was typed during that read; an agent that reports no state is not guarded.
Free listening sends nothing by itself once something was typed after its paste: the arrow stays for it.
`src/shared/holdRead.js` is that read, shared with dictation: the states could not be read when the
machine did not answer, and for a tab of the engine when the engine did not (every refusal but
`engine_required` and `engine_unusable`). Its tabs then show no state, so the store remembers which
tabs have reported one. `src/shared/useBarPresses.js` ignores for half a second a tap on the mic or
the arrow once they are drawn or after what is in the two places changed, never one on the square.
The keyboard is not opened. On a touch screen, a keyboard the user hides is muted again
(`whenKeyboardHides`, `src/shared/focus.js`): the terminal keeps the focus, and without this the
system could show the keyboard again at a later touch.

On a touch screen the tab strip shows the close button on the open tab only, and ignores it for half
a second after another tab opened. A side of the strip that still holds tabs fades, and the count of
tabs at its right opens `TabList.vue`: each tab with its state and its close button, and a new tab.
The count bears an amber dot when a waiting tab is out of view. `src/shared/useTabStrip.js` learns
what is in view from an `IntersectionObserver`; no scroll listener nor timer runs.

`src/shared/useDictation.js` calls the mic: `hush()` first, so that no on-screen keyboard opens,
then the backend's `dictate`, which says when it records. With the start sound on (the choices are
kept in `drover.sounds`, `src/shared/sounds.js`; the tones are in `src/shared/cues.js`), it is
played at that moment. With « Online », the microphone is first hushed for as long as the beep
lasts and 250 ms more (`listening_hush`), so that the beep is not taken for speech; on
« This phone » the phone's speech service listens and nothing of Drover's is sent. The square, a change of tab or
session, the pane going away and anything that covers it (the list of sessions on a narrow screen,
the list of tabs, a dialog, the settings: `src/shared/overlays.js`) stop the recording; the back
button and the closing of the tab cancel it. The text is pasted once, when the recording is over,
into the terminal of the tab where the mic was tapped, never followed by Enter: only the arrow or
the keyboard sends it. While that tab waits for an answer (its states are read again just before)
and its screen is not on the free-text answer of a question, its terminal is not attached or its screen refuses it, the text is kept in memory and pasted
afterwards. A text dictated for Claude Code or OpenCode is marked with that agent
(`src/shared/prompt.js`) and is never pasted while the tab runs anything else; words dictated
afterwards for what the tab runs then replace it. `KeptNotice.vue` says why a text waits, and
closing it drops the text. A speech service that heard nothing is an error of its own; one that
closes within a second without a result is reported as not answering, since nobody closes it that
fast.

A dictation has two limits of the user's (`drover.dictationLimits`,
`src/shared/dictationLimits.js`): the silence that ends it, 3, 6 (usual) or 10 seconds, and its
longest time, 2, 5 (usual) or 10 minutes. `dictation_start` receives both in seconds and the core
bounds them (`Limits`, `crates/drover-voice/src/speech.rs`) before either route. With « Online »,
Drover waits at least 6 seconds for a first word, and a server that refuses a long recording (HTTP
413) gives `voice_too_long`; the call may last 1830 seconds, the patience for ten minutes of sound.
Free listening keeps its own five minutes, and its own silence: 1, 1.5 (usual), 2 or 3 seconds,
`free` in milliseconds in the same entry, bounded in the core (`FreeSilence`) and applied at the
next opening of the microphone. Of the silence that ends a sentence of free listening, only 0.3 s is
sent; a dictation with the button is sent whole.

While the phone records, what it has understood so far is drawn in grey at the input, the one thing
of Drover's drawn over the program there. `Recording.kt` sends the finished segments followed by the
current partial result, each time they change, on a channel that `dictation_start` receives; a
speech service that gives no partial result sends nothing and no text is drawn.
`src/panes/dictationPreview.js` draws it from the cursor, on the cells of the terminal, three lines
at most: of a longer text only the end is drawn, behind « … » (`previewLines.js` wraps it, so that
nothing is measured on each drawing); the whole text is pasted. It is placed like the text an
on-screen keyboard composes (`placeComposition`), at most ten times a second; it listens to the
drawings of the terminal only while it has text, and neither writes to the terminal nor changes its
size. It draws nothing where the cursor is not at the input (`inputCursor`): history scrolled back,
no prompt of Claude Code or OpenCode on screen or the cursor outside it, a full-screen program in a
tab of the engine, the copy mode of `tmux`, a terminal that is not live, a tab that waits for an
answer elsewhere than on a free-text answer. A full-screen program in a tab of `tmux` cannot be told apart, and the text is drawn at its
cursor. The words are kept in memory while the recording lasts, and are neither logged nor sent to
the machine: the one paste at the end is unchanged.

On Android the recording is made inside Drover (`src/backend/dictation.js`,
`src-tauri/android/Recording.kt`): the phone's `SpeechRecognizer` listens, started again after a
pause, or kept in one segmented session from Android 13 where the service follows it. It ends on the
square, after the silence the user chose, after the longest time chosen (ten minutes at most), or
when Drover leaves the screen, and the text heard so far is kept. The chosen silence is given to the
service, and Drover's own timer counts it only once partial results have arrived: without them it
could cut someone speaking. The microphone permission is asked on the first tap. The phone's own
speech window is used instead where the permission was refused, the phone has no recogniser an
application may use, or the recogniser fails before it is ready; after a recording that failed with
nothing heard, the next tap opens it. Timers run only while a recording does, and no audio, text or
error detail is logged.

Free listening (`src/shared/useFreeListening.js`) keeps one tab of Claude Code or OpenCode listening
until the user taps the mic. A hold of two seconds on the mic, or on the dictation shortcut, starts
it, after a confirmation the first time for a destination, this phone or a server's host (`drover.listening`); one instance across the
panes owns the mode. With « Online » the core keeps the microphone open (`listening.rs`):
`listening_start` opens a session, a sentence is cut after the chosen silence, each one is
transcribed in turn, at most five wait, and the channel tells `transcribing`, `sentence`, `failed`
and `ended`. With « This phone », `FreeListening.kt` chains one `Recording` after the other with
that silence, sends the partial text, and gives up at the second failure in a row. Both sit
behind `listenFreely`, `listenFreelyStop` and `listenFreelyHush` of the backend
(`src/backend/listening.js`); `listenFreelyHush` keeps the microphone deaf while a sound of Drover's
plays.

While free listening is on, the connection to the transcription server, and to the speech server,
is kept between two calls: one idle connection each, for 60 seconds at most. A call that fails with
an input or output error on a kept connection is made once more on a fresh one, never after a
timeout. The connection closes when free listening ends and when the choice, the address or the key
changes; the check of the speakers keeps none.

The microphone is open only while the tab is on screen and does not wait for an answer; otherwise it
is closed and the halo of the mic stops. Each sentence goes through `accept` of `useDictation.js`,
as a dictation does, then is submitted through the same guard as the arrow: never to a tab that
waits for an answer or is not on screen, nor while its state cannot be read, its input is in shell
mode or already holds text, or the tab keeps a text that was not sent. A sentence heard while the
agent waits is dropped; another that cannot be sent is kept with its notice, and neither it nor what
is kept with it is pasted or sent later by itself. Words that end with « annule » are dropped
(`spokenCancel.js`), words that start with `!` or `/` are kept and not sent, and invisible format
characters are removed from every transcription. The mode ends on a tap on the mic, when Drover is
hidden or, on a computer, minimised (`watchMinimised` of the backend, listened to only while the
mode is on; another window in front does not end it), when the tab no longer runs Claude Code or
OpenCode, when the transcriber changes, after two failures in a row, or at once where the key or the
address is refused. It has no time limit. Each step has its sound (`cues.js`, WebAudio), and the tab
bears a mic mark. Audio is read in memory only; nothing of the sound is kept or logged.

Transcripts. `src/shared/transcripts.js` keeps the final texts of the last 24 hours on the device,
in the interface's local storage (`drover.transcripts`): 500 entries and 200,000 characters at most,
the oldest dropped first, each entry checked when it is read. One place feeds it, a wrapper that
`src/backend/index.js` puts around the chosen backend: the result of `dictate`, unless the dictation
was cancelled, and each sentence of `listenFreely`, so that a text refused, ended by « annule » or
never pasted is kept too; partial words are not. Old entries are removed at the first read, at each
new text, when the list opens and in the `resumed()` of the store; no timer runs. Nothing of it is
logged. `TranscriptsList.vue` lists, copies and erases them (Settings, Dictation).

The speech service is asked for the dictation language of the settings (`drover.dictation`,
`src/shared/dictationLanguage.js`) or, when that one is automatic, for a language chosen in Drover.
With both automatic, from Android 14, none is asked: the request, in the recording and in the speech
window, enables language detection and switching (high precision) among the phone's languages, plus
French and English where missing. The phone's on-device recogniser makes the recording only when it
says within a second that it has the phone's first language and at least one other of these
installed, and is then limited to the installed ones; Drover asks for no model download. A recording
that fails with this request starts again at once with the default recogniser and the plain request,
and a speech window that fails is opened again the same way. An attempt with detection that fails,
or two in a row that hear nothing, end detection until Drover restarts; one that returns words
starts that count again. Closing the speech window, stopping before any speech began and leaving
Drover before a word is heard do not count. Each recogniser has a listener of its own, deaf once
another has taken its place: from Android 15 a discarded one can still report.
`TerminalPane` shows the real program through xterm.js. A
future conversation view replaces the entry for a kind without touching the rest.

Links. `src/panes/links.js` gives xterm.js the handler of the hyperlinks a program declares
(OSC 8) and a provider of the plain `http` and `https` addresses of the buffer, which joins the rows
the terminal wrapped, and the rows a program broke itself when a row is full to its last column. It
reads the buffer only for the row under the pointer. xterm.js looks for a link only when the
pointer changes cell, so a tap or a Ctrl press first makes it look again. A link is activated by Ctrl+click, or by a tap
on a touch screen; the press of such a click is kept from the program that follows the mouse and
opens no on-screen keyboard. `src/shared/webAddress.js` refuses every other scheme, user names,
control, bidirectional and invisible characters and long addresses, and only the normalised address
is opened. An address the terminal wrapped itself is the text of its cells and opens directly. When it is not
(hidden target, rows joined across a line break, punycode),
`LinkDialog.vue` shows it with its host before anything opens. Rows joined across a line break are
a guess, so the dialog then also offers the address of the tapped line alone. An address also goes
through the dialog when a cell of it is concealed or has the colour of its background
(`src/panes/concealed.js`, from the theme's colours), when a program has set a colour of the tab's
terminal (the cells can then no longer be compared), or when it is longer than the rows that are
joined; the dialog's buttons ignore a tap for half a second. The system browser is opened by the
opener plugin, whose capability allows `http://*` and `https://*`: that check of the interface is
what narrows it.

What `TerminalPane` does for fluidity and for the processor:

- Size. `src/panes/paneGrid.js`: the visible pane fits its frame and records the grid in
  `src/panes/frameSize.js`. A hidden pane cannot measure itself, so it takes that grid and
  attaches with it: a tab is never attached at 80×24. Once attached, a hidden pane keeps its size
  and sends none, whatever the window does, so that a session in use on another device is not
  resized from behind. A pane that comes back on screen is fitted and its size is sent again,
  changed or not, since a tab of the engine has the size of the client used last
  ([The size of a tab](session-engine.md#the-size-of-a-tab)) and another device may have changed
  it meanwhile; for tmux an unchanged size changes nothing. While a pane stays on
  screen, a size goes to the machine only when it differs from the last one sent, and a change of
  the frame is applied after a pause of 100 ms. The WebGL renderer rounds a cell to whole device pixels, so the
  grid is fitted after it attaches and again if its context is lost, never before.
- Typing. Input goes through `src/shared/writeQueue.js`, one queue per terminal: the first key
  leaves at once; what is typed while a send is under way leaves together, in order, when it
  returns. Each `terminal_write` is a separate task on the Rust side, so two sent at once could
  otherwise swap. A large paste leaves in pieces of 32 KiB. A pane that goes away closes its terminal
  once the queue is empty, or once nothing has left for two seconds: a paste that is still leaving
  is not cut.
- Output. `terminal:data` is decoded with the engine's own base64 function when it has one.
- Drawing. `src/panes/gpuRenderer.js` loads the xterm.js WebGL renderer for the visible pane only
  and releases it when the pane is hidden. It is not used when the browser reports a slow context
  (`failIfMajorPerformanceCaveat`) or a software one by name; a lost context goes back to the
  DOM renderer, and a renderer that fails to start is not tried again. `terminal.renderer` (`auto`, `dom`) and `terminal.cursorBlink` in
  `config.json` are the manual switches.

At start, the interface is shown as soon as the machine list is read; each machine then reports its
sessions on its own, and the five-second poll starts at that moment.

## Spoken replies

Only during free listening, and off until a voice is chosen (`SpeechSettings.vue`, page « Spoken replies »):
the device's own voice or a speech server of the user's. `useSpokenReplies.js` arms the tab on
screen (`tab_reply`), and when that tab goes from working to finished, takes Claude Code's last
reply. An empty answer, a timeout or a lost connection is asked again three times, over about seven
seconds; a refusal of the engine is not. When the tab starts working, or reports working anew, the
interface takes what is kept before it arms again, which recovers an end that fell between two
listings. Claude Code stays working, with the same start, while a background task or agent runs,
although each of its turns ends and hands a reply: as long as the tab on screen works and the window
is visible, each new listing of its machine also takes, one take at a time, without a timer of its
own, and an empty answer changes nothing. A text once taken waits its turn to be read, and of two
that wait while another is spoken only the newest is: a tap on the speaker, leaving the tab or the
listening, changing the voice and a sentence sent by voice drop it too. An order refused because of
the machine (no engine, a `tmux` tab, an older daemon) stops the takes at listings until an arm
succeeds; a reading of the hooks that finds none does not. Once the Enter of a
sentence sent by voice has gone, without waiting for it, and on coming back from another tab or
session, not from a dialog, the settings or the menu, the interface arms again, so that the engine
forgets the reply that no longer counts. An arm that waited more than 2 s behind a take which has
answered since is not sent: that take emptied the engine, and the arm could erase a newer reply. If
the arm fails, nothing is taken while the tab works until one succeeds, and it is asked again at the
next listing. Once a reply has been read, a later turn that ends with
no text says that there is nothing to read: its reply had no letter or digit, or another device
listening to the same tab took it. `spokenText.js`
cleans the text: code blocks and tables are named, not read, marks are removed, it is cut at a
sentence end before 700 characters, and a text left without a letter or a digit is not read. Only the tab on screen speaks. A tab known to be waiting gets
one fixed sentence, never the question's text.

The microphone is closed while the voice speaks and opens again shortly after it ends, through the
same pause path as a dialog or another tab, so that the reply can never come back as a sentence for
the agent, unless the user turned on stopping the voice by speaking (below). A tap on the speaker
stops the voice. A sentence the user is saying, or one being
written or sent, comes first: the reply waits, and is dropped if the sentence is sent
(`hearing` on the listening channel says when speech starts and ends).

**Stopping the voice by speaking** is off until the user turns it on (`drover.interrupting`). Before
a reading, `useSpokenReplies.js` asks the core for the audio output (`voice_output`) and, on a
headset, or on speakers with echo cancellation and a check passed for that voice and output, opens a
watch (`listening_start` with `watch`), waits for it one second at most, then reads. The watch
listens on the device only (`speech.rs`, `Watch`), holds at most the last 1.5 seconds and tells the
best stretch of voice it heard. A confirmed voice stops the reading and drops what waits to be
read: with « Online » the held sound is sent with the sentence and free listening goes on; with the
phone's speech service the watch ends and free listening opens again, so the first words are lost.
The end of the reading, a failure, a tab left, waiting, covered or busy closes the watch; one that
cannot open leaves the reading as it is. The first sentence after an interruption is compared with
the text that was read (`echo.js`): an echo stays unsent on the tab, and readings are watched no
more until free listening restarts. The check of the speakers (`speakerCheck.js`) reads a fixed
sentence with a watch open, and passes only if nothing was heard until its end on the same output.
Windows takes the microphone through its echo canceller (`drover-winsys`, `capture.rs`), Android
through `AcousticEchoCanceler`. That canceller removes what the phone plays as a call, not as media.
So for a watched microphone on the phone's own speaker, and for nothing else,
`CommunicationAudio.kt` puts the phone in `MODE_IN_COMMUNICATION` and selects the speaker
(`setCommunicationDevice`, `setSpeakerphoneOn` before Android 12) before the microphone opens, never
over a telephone call, and the voice plays as `USAGE_VOICE_COMMUNICATION`: `TextToSpeech` for the
device's voice, a `MediaPlayer` reading the fetched bytes from memory (`playSound`, `speech_play`)
for the server's. All of it is given back when the voice ends or is stopped, when the watch closes
and no voice sounds, when another output is plugged in, and when the application is paused or
destroyed; a watch that closes during a reading leaves it until the voice ends, so that the rest is
not sent to the earpiece. Headsets, Bluetooth speakers included, stay on the media path. On speakers
the watch ignores the first second of the voice: the phone says when the voice begins (`voiced` on
the microphone channel) and that second starts again there. On desktop Linux, `drover-voice` (`linux.rs`) asks PulseAudio or
PipeWire for the default output, takes it for a headset when its active port is headphones or a
headset or its `device.form_factor` says so, and for speakers otherwise. Speakers plugged into a
headphone jack may therefore be taken for a headset: they are then neither checked nor echo
cancelled. On speakers, Drover cancels the echo itself (`cancel.rs`, the AEC3 of `sonora`): it
records the default source and the monitor of the output, only while that microphone is open for a
reading or the check, in memory only. Once a voice is confirmed, `Held::reading_over` closes the
monitor and passes the microphone through.
Where the output has no monitor, the settings say to use a headset or the button.

With « Online », `drover-voice` (`speaking.rs`) posts `{model, voice, input, response_format}` to
`<address>/audio/speech` over HTTPS with the user's key, follows no redirection, keeps at most 8 MiB
and gives up after 60 s; the bytes (mp3, wav on Linux) come to the interface and are played with
Web Audio, so the content security policy is unchanged. On a phone, during a watched reading on
speakers and the check, the interface hands each piece back to the core for the phone's own player
(`phonePlayer.js`), and falls back to Web Audio if the phone cannot open it. A reply is asked for in pieces cut at
sentence ends (`piecesOf`, `spokenText.js`), short first (a first sentence over 80 characters is
also cut at its first comma, semicolon or colon when both sides are long enough, and one over 160
in any case): one request at a time, at most one piece
waiting, the next one decoded while the current one plays. The first piece is prepared while a noise
delays the reading, the following ones once it plays; a device voice gets the whole text. Its
settings are in `speech.json` and its key in its own entry of the keychain. With the device's voice, Android speaks through `TextToSpeech`
(`Speaking.kt`) and Windows through the local voices of `speechSynthesis`; Linux has no usable voice
of its own and offers the server only.

The duration of each step of the last exchange is measured in the interface (`roundTrip.js`), kept
as numbers in `fleet.js` until free listening ends, and shown with the spoken replies settings.
When the tab's terminal reported `state=done`, Claude's turn ends there, and two more steps are
shown: how long Drover then took to notice that end, and, when more than one, the tries it took to
fetch the reply.

## Preview data

In a browser (`npm run dev`), `src/backend/mock.js` stands in for the machine. Query parameters:
`?key=missing`, `?key=locked`, `?storage=passphrase`, `?phone=lock` (a phone whose keys open with
its screen lock; with `?approve=off` the approval is refused, with `?approve=weak` it is given by a biometric
that does not open the keys, with `?move=fail` the key stays under its passphrase, with
`?pick=locked` the picked file has a passphrase), `?phone=nolock`, `?empty`, `?refused` (adds a machine that
refuses the key), `?windows` (adds a Windows machine), `?notmux` (adds a bare x86_64 server, where
the engine is to be installed), `?engine=<code>` (adds a machine with tmux sessions whose engine is
in that state, for instance `engine_required` or `engine_lost`), `?install=fail` (installing the
engine fails), `?lost` (adds a machine whose connection is lost after its first listing;
`?lost=back` brings it back), `?away=cut` (the terminals die while the window is hidden and say so
when it shows again), `?away=mute` (they say so only once the link is checked), `?away=hang`
(as `cut`, and the first reattachment never returns), `?attach=<ms>`
(how long an attached terminal takes to draw), `?busy` (adds a machine that is only slow), `?local=off` (this
computer is not offered), `?local=engine` and `?local=outdated` (this computer, once added, needs
its engine installed or updated), `?output=headset`, `?output=speakers` and `?output=uncancelled`
(the audio output; the last one is speakers whose echo is not cancelled), `?latency=<ms>`. A new machine whose host starts with `windows`,
`notmux` (`notmux-arm` stands for a system without the engine and without tmux), `refused` or
`down` behaves accordingly. `?password` adds a machine that signs in with a password
(`?password=refused` has it refused shortly after its first terminal is attached),
`?passwords=memory` is a device that cannot keep passwords, and with a password a host starting
with `refused`, `code`, `keyonly` or `expired` answers accordingly. Visual checks use it.

## Demonstration

While no machine is added, the first screen and the empty list offer a demonstration, and the
settings offer it at any time (General), in the built application as in a browser.
`src/shared/demo.js` writes a flag, with a copy of the settings, to `sessionStorage`, cancels a
recording, closes the terminals (`closeTerminals`: the open ones at once, one still opening as soon
as it answers, three seconds at most) and reloads the page. A terminal closed that way is only
detached: the session and what runs in it go on. An opening that answers after the reload has no
page left to take it: that terminal stays attached until Drover is closed, as nothing closes it at
start-up, and the interface keeps none of what it writes. The core stays as it was, with its
connections and the key it has opened, and the page asks it nothing until the demonstration ends;
`src/backend/index.js` then loads `src/backend/demo.js` instead of the core, so no state of the real
application is carried over and the demonstration ends with the window. It is the preview backend
with invented machines in `*.example.test` and a canned terminal: what is typed gets a prepared
answer, and no command is run. The views are those of the application, adding and editing a machine,
the engine's installation, the agents' states and the device key included, all of it simulated; the
keys shown are not well formed, no link is opened, and the banner takes the place of the entry that
opens the demonstration. `src/backend/demoScenes.js` holds what each tab shows. Its prompts are
drawn as the boxes of Claude Code and OpenCode, so that the send arrow appears as it does in a real
session. Two things happen by themselves, once: an agent finishes after 20 s, another asks for a
permission after 60 s. A laptop stops answering after its first listing until « Retry ».

What still reaches the device: « Paste » reads the clipboard, the core says whether the device has
a voice, full screen is the window's, left before quitting, and the microphone below. Spoken replies
are simulated, without sound.
`src/backend/index.js` asks the core `voiceGet` once, at opening, for the platform and the saved
transcriber; the settings changed in the demonstration stay in it. The three dictation calls
(`dictate`, `dictationStop`, `dictationCancel`) and the three of free listening (`listenFreely`,
`listenFreelyStop`, `listenFreelyHush`) reach the core only on a phone whose saved transcriber is
« This phone » while the one chosen in the demonstration is « This phone » too. Everywhere else the
preview backend simulates them and no sound is recorded: a computer shows a server set up, with
invented words. The dictated text goes to the canned terminal only. Leaving, by the banner or the
back button, cancels a recording first, waits at most a second for it, then reloads: the reload
alone would not stop Android's recording.

What the interface keeps on the device (`src/shared/storage.js`) stays in memory there, started
from `src/shared/demoKept.js`.

## Tests

- `tests/unit/` (Vitest): names, bytes, fingerprint comparison, store behaviour against the
  preview backend, translation keys.
- `crates/drover-core` unit tests: names and quoting, tmux and engine commands with shell
  characters in every value, the digest and the list of systems of an installation, the
  replacement of an engine run under `sh` (a refusal leaves the file as it was), state lines,
  the question to Claude Code run under `sh` with a stand-in `claude` (hostile folder and name,
  one-line answer, a hang, a `claude` deaf to the first signal, one that leaves a child, no
  `claude`, no `timeout`) and the states that follow from its answers,
  parsing, key storage, the
  authorisation command, editing a machine, the wait for the user after a refusal.
- `crates/drover-core/tests/ssh_integration.rs`, run by `scripts/test-ssh.sh` against a throw-away
  SSH server in a container: key authorisation, host key check, session creation, output, detach,
  reattach from a fresh process, refusal of an unknown device key and of a wrong host key, a key
  tried without saving anything, missing `tmux`, a single authentication for a refused machine, a
  server that hangs up at the first refused key, sign-in with a password by both methods and the
  engine installed over such a connection. The `tmux` scenarios run through a `Drover`
  that offers no engine, as on a system without one; one of them runs a stand-in `claude` in a
  tmux tab and reads its state, through a rename, with the number of questions counted. With the engine, on a user without `tmux`: a
  listing writes nothing and creation is refused, a wrong digest, a cut copy and another contract
  leave nothing behind, the engine is installed on request and keeps sessions, a flood in one tab is
  held back and does not delay another; on a user with `tmux`: tmux tabs stay usable before and
  after the installation, nothing new starts without the engine, and a removed file, installed
  again, gives its sessions back. Both end by the removal `docs/session-engine.md` gives.
- `crates/drover-core/tests/windows_ssh.rs`, run by hand in the `engine windows` workflow
  (`tests/windows/ssh-test.ps1`) against the OpenSSH server of a Windows runner and against a
  pinned Win32-OpenSSH, with cmd, Windows PowerShell and Git Bash as default shell, for an
  administrator and for a standard account; once as a static Linux program
  (`scripts/build-windows-ssh-test.sh`) in a WSL 1 system made from the base image of
  `tests/sshd`, once built for Windows. It covers: the check command of a Windows machine, a
  wrong host key refused before anything is sent, a listing that writes nothing, creation
  refused without the engine, an older engine replaced at the request and never by an older one,
  the three files and their SHA-256, a session, typed text and its output, a resize, states
  reported by a program, and a session found again with its history by a new process. The script
  then sets `EnableLUA` to 1, the value the runners used already have, so that Windows is told to
  separate the two levels, runs the administrator cases again with an engine that steps down, and has a session created by an elevated task listed and
  used over SSH, and the reverse. `drover-winsys` checks that a lowered child is at the medium
  level, without administrator rights, and is given its three standard streams only.
