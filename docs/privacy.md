# Drover privacy policy

Last updated: 2027-01-02. [Version française](#politique-de-confidentialité-de-drover) below.

Drover is published by **E-XODE**, which you can reach through <https://www.e-xode.net>. This policy
covers the Drover application on Android (`net.e_xode.drover`), Windows and Linux. It describes what
the code of the application does; the code is public, in this repository.

## In short

Drover has no account, no advertising and no analytics. E-XODE runs no server for Drover and
receives no data from the application. The application connects directly, over SSH, to the machines
you add and, only if you choose « Online », for voice to text or for spoken replies, over HTTPS
to the address you type. With the voice of your device for spoken replies, the text goes to the
text-to-speech service of the system, which on Android may send it to its publisher.

## What is kept on your device

- The SSH key of the device, created by the application, and the keys you import. On a computer
  they are kept in the system keychain. On Android they are kept in the application's private
  storage, encrypted with a key of the Android Keystore that only your fingerprint or the phone's
  code opens; Android erases that key, and the keys with it, if the screen lock is removed. Drover
  never sees your fingerprint or your code. A key file you import is chosen in the phone's file
  picker and read once; Drover keeps neither its address nor any access to it.
- On iPhone (test version), the key of the device and the passwords of your machines are kept in
  the system's Keychain, on this phone only and never synchronised to iCloud, and they open with
  Face ID, Touch ID or the passcode; iOS erases them if the passcode is removed. Drover never sees
  your face, your fingerprint or your passcode. The keys of your voice services are kept there
  too, and Drover reads them without asking for Face ID or the passcode. Without a passcode, the
  key of the device is kept in a file encrypted with your passphrase, as below, and a password stays in memory until Drover closes.
  No key file can be imported yet. Drover keeps its data folder (your machines, your settings,
  that file) out of the device's and iCloud backups, so that a restored iPhone starts from
  scratch. What the interface remembers, such as the state of the display, is outside that folder
  and can be part of a backup; the test version has no dictation, so no dictated text.
- Where Drover has neither (a computer sometimes; a phone without a screen lock, or before
  Android 11), the key of the device is kept in the file `device_key` of the application data
  folder, encrypted with your passphrase; the passphrase is never stored and cannot be recovered.
  On such a phone no key can be imported. Once the phone has a screen lock, that key moves under
  it the next time you type the passphrase, and the file is deleted at a later opening, once the
  key has been read back from the phone's storage.
- The password of a machine, if you chose to sign in with one: kept like the keys you import, never
  shown again, and erased when the machine refuses it, when you accept a changed host key, when you
  switch the machine back to a key or when you remove it. Where there is no protected storage, it
  stays in memory until Drover closes, and is asked for again at the next opening.
- The list of your machines: name, address, port, user, verified host key and the name of the key
  a machine uses. Beside it, in `shared.json`, what was last read of each machine's shared name and
  place, a change not yet sent to it, and what tells two entries of one account apart: the
  identifier of the machine and the home folder, or on Windows the name of the computer and the
  engine's folder.
- On « This computer », Drover writes that name and place by itself too, without being asked, in two
  small files of your account on that computer; nothing goes over the network for it.
- The settings: language, terminal and theme, with your custom colours. A copy of the colours of the
  last theme is also kept in the local storage of the application, to show it from start-up, and so
  are the dictation language (`drover.dictation`), the silence that ends a dictation, its longest time
  and the silence that sends a sentence in free listening (`drover.dictationLimits`), where you
  confirmed free listening, the phone or the host of the online service (`drover.listening`)
  and the keyboard shortcut that dictates (`drover.shortcuts`).
- The voice to text settings: who transcribes, the address and the model you typed, in the file
  `voice.json` of the application data folder. The key of that server is kept in the system keychain
  on a computer, and on Android in the application's private storage, encrypted with a key of the
  Android Keystore that does not ask for your fingerprint. Drover never shows it again.
- The spoken replies settings: who speaks, the address of your speech server, its model and voice,
  in `speech.json`; its key is kept like the key of voice to text.
  Whether your voice stops the reading, and the result of the speaker checks with the name of the
  audio output (`drover.interrupting`).
- The state of the display: whether you skipped the creation of the key, the machines you folded,
  the finished sessions you have already looked at, whether the row of keys is unfolded (`drover.keys`)
  and the width you gave the column (`drover.columnWidth`), in the local storage of the application.
  The states you want a notice for (`drover.notices`) and the machines you muted (`drover.quiet`) and
  the sounds you turned off (`drover.sounds`) are kept there too; the notices themselves are made on
  the device, from the state of your sessions, and are not kept. The names of the sessions you hid
  with an earlier version stay there (`drover.hidden`) until their machine has taken them; removing
  a machine, or changing its address or its account, erases them.
- The texts of your dictations and of free listening of the last 24 hours, with their time,
  including those that were not sent, in `drover.transcripts` in the local storage of the
  application, not encrypted by Drover. Beyond 500 texts or 200,000 characters, the oldest go first.
  Those older than 24 hours are removed when Drover opens, comes back to the front and at each new
  text. « Erase all » (Settings, Dictation, Transcripts) removes them all.

Terminal content is kept in memory only, while it is displayed. A dictated text that cannot be
inserted yet (the tab waits for your answer and the dictation was not started on the free-text
answer of a question, its connection is down, or the states of its agent cannot be read) is kept in memory until it is; it is also among the texts of the last 24 hours
described above. On Android, Drover keeps all of this out of the system backup and out of a transfer
to another device.

## What is sent, and to whom

To the machines you have added, over an encrypted SSH connection:

- your user name on the machine and, as you chose for it, either the public key and a signature
  (never the private key) or your password (only after its host key is checked);
- what you type or paste into a terminal;
- the images you paste into a terminal (10 MB at most), copied to `~/.cache/drover/images` on the
  machine; images older than a day are deleted there at the next paste;
- the commands that list, open, name, order, hide and close your sessions. Which sessions you hid
  from the column is kept on the machine, with their order (in the engine's list of your tabs, or on
  the `tmux` session), so that your other devices hide them too;
- the name and the place of each machine, without being asked: the machine keeps them
  in two small files of your account, so that your other devices show the same. A machine that holds
  none is given those of the first of your devices that reads it, and a rename or a move is written to
  it. Anyone who uses that account sees them and can change them. On a Windows machine its session
  engine, from version 0.34.0, writes them. Drover reads them each time it lists the machine, and only
  after its host key is checked;
- Drover's session engine, only when you ask for it to be installed or updated. It runs on the
  machine, does not listen on the network and does not write terminal content to disk. On the
  machine, the engine keeps a list of your open tabs (name, order, title, folder, agent and the
  identifier of its conversation) to reopen them after a restart. The list stays on that machine,
  readable by your account only, and holds no terminal content;
- when you ask for it, per machine and per agent, the order to write or remove a hook of
  Drover's in that agent's own settings on the machine: the file
  `~/.copilot/hooks/drover.json` for Copilot, `~/.grok/hooks/drover.json` for Grok, and
  `~/.claude/skills/drover/.claude-plugin/plugin.json` for Claude Code. The engine writes it there;
  nothing of the agent's settings comes back to your device, only whether the hook is there and,
  with spoken replies on, Claude's last reply.

If you give a machine by name, your device asks its usual DNS service for the address. Before a
machine is saved, Drover contacts the address you typed to read its host key, then logs in there
with the user name you gave and the key or the password you chose, to check that the machine
accepts it.

The « About » page of the settings has links: the source code, the contribution guide and the
release notes of your version on `github.com`, and the page of Drover on `www.e-xode.net`. A click
on one of them asks the system to open your browser at that fixed address, which carries no
identifier and no tracking parameter. Drover itself makes no request to these sites; the site then
receives what any site receives from your browser, under its own rules. Without a click, nothing
happens. The privacy policy and the licences shown on that page are read from the application itself.

A web link written in a terminal, by a program you run, opens in your browser only when you
Ctrl+click it (on a touch screen, tap it). It may be any `http` or `https` address, as that program
wrote it, parameters included: the site receives it as from any link you follow. Drover shows you the
full address and its host first whenever it is not written that way on screen (a link whose target is
hidden, an address the program broke over several lines or partly concealed, a name in another
alphabet, and any link of a tab where a program changed the terminal's colours), and refuses other
schemes, a user name in the address and invisible characters. An address a program broke inside a
margin or a frame is not recognised as one: the part you touch opens as written. Addresses of your
own computer or network open like any other. Drover itself requests nothing from
that address.

On a touch screen, Drover reads the clipboard only when you tap « Paste » in the bar that a long
press on the terminal opens: its text is put in that terminal, so it reaches that machine, and
nothing of it is kept. Android may show its own notice that the clipboard was read.

Voice to text is off on a computer until you choose it; a phone starts with its own speech service.
Off, Drover shows no microphone and opens none.

With « This phone », on Android, when you tap the microphone under the terminal, Drover asks the
phone's speech service to listen, until you tap the red square, leave Drover or stay silent, and for
the longest time you chose, ten minutes at most. In free listening, described below, it listens
again after each sentence, until you stop it. That service may send the audio to its publisher,
under its own rules and your settings. From Android 14, when Drover's language and the dictation
language are both automatic, the speech service also receives the phone's preferred languages plus
French and English, to tell which one is spoken. Drover receives the text only: it neither receives
nor keeps the audio, except while it reads a reply with « Stop when I speak » on. While you speak,
what is understood so far is shown in grey at the input, on the phone only: those words in progress
are not kept and not sent to your machine.

With « Online », on a computer or a phone, Drover reads the microphone itself, after you tap it
or press the dictation shortcut, and until you stop, you stay silent or the longest time you chose,
ten minutes at most, has passed; in free listening, for as long as it is on. The sound is kept in
memory, never written to disk, and sent over HTTPS to the address you typed, with your key, the
model name if you typed one and, when you chose French or English, that language. The text comes back. A recording where no speech is
heard is not sent, Drover follows no redirection, and « Test » sends one second of silence. Drover
leaves its own beeps out of what it records; with an audio output that is very late, a Bluetooth one
for instance, a beep can still get in. Who runs that server, and what it keeps, is between you and
them.

An HTTP proxy of the system, named by its environment variables (`ALL_PROXY`, `HTTPS_PROXY`,
`HTTP_PROXY`, with `NO_PROXY` for the exceptions), is used for this call: it learns the host and
port of that server, while the sound and the key stay encrypted between Drover and the server. A
proxy set only in the settings of Windows or of the phone is not read. A SOCKS proxy is not
supported: where those variables name one, Drover sends nothing and says the server cannot be
reached.

Either way, Drover puts the text in the terminal of the tab where you dictated, so the text reaches
that machine as soon as it is inserted. For a dictation, Drover presses no Enter by itself: the
program there acts on it when you confirm, with the arrow that appears under the terminal of Claude
Code or OpenCode, or with your keyboard. A program that does not take pasted text as one block (a
pager, a yes or no question in one key) acts on it as on typing.

Free listening is turned on by holding the mic, or the dictation shortcut, for two seconds on a tab
of Claude Code or OpenCode; the first time, and again when your words would go somewhere else, Drover asks you to confirm. While it is on
and that tab is on screen, the transcription you chose listens without a keyword, until you tap the
mic. Everything said near the device can be heard: with « This phone », by the phone's speech
service; with « Online », every sentence is sent to the address you typed. While free listening is
on, the connection to your servers may stay open between two calls, unused for one minute at most.
After the silence you chose, 1, 1.5, 2 or 3 seconds, 1.5 unless you change it, Drover sends the words
to the agent of that tab and presses Enter by itself, unless you end with « annule ». The microphone is closed while the agent is known to wait for an answer, and while another tab or a
dialog is in front. Drover sends nothing while the agent is known to wait (an agent that reports no state is not), when its state cannot be read or
when its input is in shell mode, nor words that start with « ! » or « / ». A sentence not sent yet
when the agent starts to wait is dropped; other words Drover cannot send stay on the tab, in memory,
until you send or discard them. Those words, the dropped sentences and those you end with « annule »
are also among the texts of the last 24 hours that the device keeps. Drover does not recognise your
voice: anyone near the device can send words to that agent, and nobody reviews them before they are
sent. With « Online », whatever text the server returns is typed and sent. A server that is
compromised, or a voice near the device, can therefore give the agent orders, with the rights that
agent has on the machine. Free listening stops when Drover is hidden, which locking a phone does,
or, on a computer, when the window is minimised. Locking the session of a computer may not stop it: tap the mic before you leave. It has no time limit, and silence does not end it.
On a computer, switching to another window does not stop it: the microphone keeps listening.

Spoken replies are off until you choose a voice. During free listening, when Claude finishes in the
tab on screen, the engine on that machine gives its last reply to Drover, which speaks it without
its code blocks and tables, up to 700 characters. While that tab still shows Claude at work, for
instance with a background task running, Drover also asks the engine at each refresh and reads the
reply of a turn that has ended. While a tab is working, a reply from a Claude Code started inside it
may be read before the tab's own, and with « Online » its text goes to your speech server. The
engine and Drover keep that text in memory only. With « This phone » or « This computer », the voice
of your system speaks; on Android that service may send the text to its publisher, under its own
rules. With « Online », the text is sent over HTTPS to the address you typed, with your key, and the
sound comes back. With « Online », the text is sent in several parts, and a reply that is ready may
be sent without being read in the end. The microphone is closed while the voice speaks, unless you turned on « Stop when
I speak »: Drover then listens during the reading, on the device only, to notice that someone
speaks. It keeps at most the last 1.5 seconds in memory and sends nothing until it hears a voice;
the voice then stops and what is said is handled as in free listening. With « Online », those held
1.5 seconds are then sent with the sentence; they may hold some of the reply being read, or nothing
but the reply when what was heard was its echo. A first sentence that sounds like the reply stays on
the tab, unsent, and is not kept among the texts of the last 24 hours. « Check the speakers » also
opens the microphone, while a fixed sentence is read, to hear whether Drover picks up its own voice:
this happens on the device, and nothing the microphone hears is sent or kept. On Linux with
speakers, to remove its own voice from the microphone, Drover reads what the computer plays, other
applications included, while it listens during a reading or « Check the speakers ». That recording
stays in memory and is never sent. Drover keeps the duration of each step of the last exchange in
memory, without a word or a sound, until free listening ends.

In the demonstration, the microphone opens only on Android, when your setting and the one chosen in
the demonstration are both « This phone »; otherwise dictation there is simulated and no sound is
recorded. The text stays in Drover and reaches no machine. « Paste » there reads the clipboard the
same way, into the demonstration only.

The programs you run on your machines, a coding agent for instance, follow the rules of their own
publishers.

## Sharing

E-XODE sells, rents and shares no data: it receives none. The store that delivered the application
(Google Play, for instance) and the system of the device may process data about its installation
and operation under their own rules and your settings; E-XODE can see the statistics and error
reports that the store provides to publishers.

## Permissions on Android

Internet access, to reach your machines, and the use of the fingerprint reader
(`USE_BIOMETRIC`, and its older name `USE_FINGERPRINT`), to show the system sheet that asks for your fingerprint or the phone's code. No
storage permission: only the file you choose in the phone's file picker is read. The microphone
(`RECORD_AUDIO`), for dictation and free listening only, asked the first time you tap the mic. You can
refuse: with « This phone », dictation then uses the phone's own speech window; with « Online »
there is no dictation; free listening does not start. Audio settings (`MODIFY_AUDIO_SETTINGS`,
granted at installation without a question), so that, with « Stop when I speak » on, a reply read on
the phone's speaker and the check of that speaker play as call audio, which the phone can remove
from what its microphone hears; Drover puts the settings back when the reading ends or when you
leave the application.

## Retention and deletion

The data stays on the device for as long as you keep it, except the texts of your dictations,
removed after 24 hours as said above. Removing a machine in Drover erases its record, and its password,
on the device; its sessions go on on the machine. On Android, clearing the application's data or uninstalling it
deletes everything kept on the device, key included. On iPhone (test version), uninstalling Drover
leaves in the system's Keychain what it kept there (the key of the device, the passwords of your
machines, the keys of your voice services): Drover erases it at its first launch after it is
installed again, or after the phone is restored from a backup. Without that, it stays there. On a
computer, the machines and the settings
are in the file `~/.drover/config.json`, what was read of the shared names and places in
`~/.drover/shared.json`, the keys and the passwords of machines in the system keychain (entries of
`dev.exode.drover`, the name Drover has kept there since its first versions) and, where the key is
protected by a passphrase, in the application data folder: `~/.local/share/net.e-xode.drover` on
Linux, `%APPDATA%\net.e-xode.drover` on Windows. What the interface remembers (folded machines,
the texts of the last 24 hours) is in that folder on Linux and in
`%LOCALAPPDATA%\net.e-xode.drover` on Windows. The voice to text settings are in `voice.json` of the
application data folder, those of spoken replies in `speech.json` beside it, and the keys of your
voice servers in the system keychain, under
`net.e-xode.drover`. Delete them to remove everything.

On your machines, you delete what is there yourself: Drover's line in `~/.ssh/authorized_keys`, the
folder `~/.cache/drover`, the shared name and place (`~/.local/share/drover/machine`, or
`machine.name` and `machine.rank` in `%LOCALAPPDATA%\drover-engine`; a device that still has the
machine writes them again, until you remove the machine from it), the hooks you asked for (« Remove » in the window of the machine, or
delete `~/.copilot/hooks/drover.json`, `~/.grok/hooks/drover.json` and
`~/.claude/skills/drover`) and, if it is installed, the
engine ([session-engine.md](session-engine.md#removing-the-engine) says how). The engine's list of
your tabs is kept until you close or delete them, or stop the engine: it is in
`~/.local/share/drover/sessions` on a Linux machine and in `%LOCALAPPDATA%\drover-engine` on a
Windows one.

## Children

Drover is a tool for people who administer servers. It is not directed at children.

## Your rights

As E-XODE holds no data from the application, it has nothing to show, correct or erase: everything
is on your device and on your machines.

## Changes

A change to this policy is published on this page with a new date; the history of the page is
public.

---

# Politique de confidentialité de Drover

Dernière mise à jour : 2027-01-02.

Drover est édité par **E-XODE**, que vous pouvez joindre par <https://www.e-xode.net>. Cette
politique porte sur l'application Drover pour Android (`net.e_xode.drover`), Windows et Linux. Elle
décrit ce que fait le code de l'application ; ce code est public, dans ce dépôt.

## En bref

Drover n'a ni compte, ni publicité, ni mesure d'audience. E-XODE n'exploite aucun serveur pour
Drover et ne reçoit aucune donnée de l'application. L'application se connecte directement, en SSH,
aux machines que vous ajoutez et, seulement si vous choisissez « En ligne », pour la dictée ou
pour les réponses parlées, en HTTPS à l'adresse que vous saisissez. Avec la voix de votre appareil pour les réponses parlées, le
texte va au service de synthèse vocale du système, qui sur Android peut l'envoyer à son éditeur.

## Ce qui est gardé sur votre appareil

- La clé SSH de l'appareil, créée par l'application, et les clés que vous importez. Sur un
  ordinateur, elles sont gardées dans le trousseau du système. Sur Android, elles sont gardées dans
  le stockage privé de l'application, chiffrées par une clé du Keystore d'Android que seuls votre
  empreinte ou le code du téléphone ouvrent ; Android efface cette clé, et les clés avec elle, si
  le verrouillage de l'écran est retiré. Drover ne voit jamais votre empreinte ni votre code. Un
  fichier de clé que vous importez est choisi dans le sélecteur du téléphone et lu une fois ;
  Drover n'en garde ni l'adresse ni un accès.
- Sur iPhone (version d'essai), la clé de l'appareil et les mots de passe de vos machines sont
  gardés dans le trousseau du système, sur ce seul téléphone et jamais synchronisés avec iCloud,
  et ils s'ouvrent avec Face ID, Touch ID ou le code ; iOS les efface si le code est retiré. Drover
  ne voit jamais votre visage, votre empreinte ni votre code. Les clés de vos services vocaux y
  sont gardées aussi, et Drover les lit sans demander Face ID ni le code. Sans code sur le
  téléphone, la clé de l'appareil est gardée dans un fichier chiffré par votre phrase de passe, comme ci-dessous, et un mot de passe
  reste en mémoire jusqu'à la fermeture de Drover. Aucun fichier de clé ne peut encore être
  importé. Drover tient son dossier de données (vos machines, vos réglages, ce fichier) hors des
  sauvegardes de l'appareil et d'iCloud, pour qu'un iPhone restauré reparte de zéro. Ce que
  l'interface retient, comme l'état de l'affichage, est hors de ce dossier et peut faire partie
  d'une sauvegarde ; la version d'essai n'a pas de dictée, donc aucun texte dicté.
- Là où Drover n'a ni l'un ni l'autre (parfois sur un ordinateur ; sur un téléphone sans
  verrouillage d'écran, ou avant Android 11), la clé de l'appareil est gardée dans le fichier
  `device_key` du dossier de données de l'application, chiffrée par votre phrase de passe ; la
  phrase de passe n'est jamais enregistrée et ne peut pas être retrouvée. Sur un tel téléphone,
  aucune clé ne peut être importée. Dès que le téléphone a un verrouillage d'écran, cette clé
  passe sous sa protection à la prochaine saisie de la phrase de passe, et le fichier est supprimé
  à une ouverture suivante, une fois la clé relue depuis le stockage du téléphone.
- Le mot de passe d'une machine, si vous avez choisi ce mode : gardé comme les clés que vous
  importez, jamais réaffiché, et effacé quand la machine le refuse, quand vous acceptez une clé
  d'hôte qui a changé, quand vous revenez à une clé pour cette machine ou quand vous la retirez.
  Sans stockage protégé, il reste en mémoire jusqu'à la fermeture de Drover, et il est redemandé
  à l'ouverture suivante.
- La liste de vos machines : nom, adresse, port, utilisateur, clé d'hôte vérifiée et le nom de la
  clé qu'une machine utilise. À côté, dans `shared.json`, ce qui a été lu en dernier du nom et de la
  place partagés de chaque machine, un changement pas encore envoyé, et ce qui distingue deux
  entrées d'un même compte : l'identifiant de la machine et le dossier personnel, ou sous Windows le
  nom de l'ordinateur et le dossier du moteur.
- Sur « Cet ordinateur », Drover écrit aussi de lui-même ce nom et cette place, sans que vous le
  demandiez, dans deux petits fichiers de votre compte sur cet ordinateur ; rien ne passe par le
  réseau pour cela.
- Les réglages : langue, terminal et thème, avec vos couleurs personnalisées. Une copie des couleurs
  du dernier thème est aussi gardée dans le stockage local de l'application, pour l'afficher dès le
  démarrage, de même que la langue de dictée (`drover.dictation`), le silence qui termine une dictée,
  sa durée maximum et le silence qui envoie une phrase en écoute libre (`drover.dictationLimits`),
  l'endroit où vous avez confirmé l'écoute libre, le téléphone ou l'hôte du service en ligne
  (`drover.listening`) et le raccourci clavier qui dicte (`drover.shortcuts`).
- Les réglages de la dictée vocale : qui transcrit, l'adresse et le modèle que vous avez saisis, dans le fichier
  `voice.json` du dossier de données de l'application. La clé de ce serveur est gardée dans le
  trousseau du système sur un ordinateur, et sur Android dans le stockage privé de l'application,
  chiffrée par une clé du Keystore d'Android qui ne demande pas votre empreinte. Drover ne la
  réaffiche jamais.
- Les réglages des réponses parlées : qui parle, l'adresse du service vocal, son modèle et sa
  voix, dans `speech.json` ; sa clé est gardée comme celle de la dictée.
  Si votre voix arrête la lecture, et le résultat des vérifications des haut-parleurs avec le nom de
  la sortie audio (`drover.interrupting`).
- L'état de l'affichage : le fait d'avoir passé la création de la clé, les machines repliées, les
  sessions terminées déjà consultées, la ligne de touches dépliée ou non (`drover.keys`), les sons
  que vous avez coupés (`drover.sounds`) et la largeur donnée à la colonne (`drover.columnWidth`),
  dans le stockage local de l'application. Les états pour lesquels vous voulez un
  avis (`drover.notices`) et les machines mises en silence (`drover.quiet`) y sont aussi gardés ;
  les avis eux-mêmes sont faits sur l'appareil, d'après l'état de vos sessions, et ne sont pas
  gardés. Le nom des sessions que vous avez masquées avec une version antérieure y reste
  (`drover.hidden`) jusqu'à ce que leur machine les ait reprises ; retirer une machine, ou changer
  son adresse ou son compte, les efface.
- Les textes de vos dictées et de l'écoute libre des dernières 24 heures, avec leur heure, y compris
  ceux qui ne sont pas partis, dans `drover.transcripts`, dans le stockage local de l'application,
  sans chiffrement de la part de Drover. Au-delà de 500 textes ou de 200 000 caractères, les plus
  anciens partent d'abord. Ceux de plus de 24 heures sont retirés à l'ouverture de Drover, à son
  retour au premier plan et à chaque nouveau texte. « Tout effacer » (Réglages, Dictée,
  Transcriptions) les retire tous.

Le contenu des terminaux n'est gardé qu'en mémoire, le temps de l'affichage. Un texte dicté qui ne
peut pas encore être inséré est gardé en mémoire jusqu'à son insertion ; il figure aussi parmi les
textes des dernières 24 heures décrits ci-dessus. Sur Android, Drover tient tout cela hors de la
sauvegarde du système et hors d'un transfert vers un autre appareil.

## Ce qui est envoyé, et à qui

Aux machines que vous avez ajoutées, par une connexion SSH chiffrée :

- votre nom d'utilisateur sur la machine et, selon votre choix pour elle, soit la clé publique et
  une signature (jamais la clé privée), soit votre mot de passe (seulement après la vérification de
  sa clé d'hôte) ;
- ce que vous tapez ou collez dans un terminal ;
- les images que vous collez dans un terminal (10 Mo au plus), copiées dans
  `~/.cache/drover/images` sur la machine ; les images de plus d'un jour y sont supprimées au
  collage suivant ;
- les commandes qui listent, ouvrent, nomment, ordonnent, masquent et ferment vos sessions. Quelles
  sessions vous avez masquées de la colonne est gardé sur la machine, avec leur ordre (dans la liste
  de vos onglets que tient le moteur, ou sur la session `tmux`), pour que vos autres appareils les
  masquent aussi ;
- le nom et la place de chaque machine, sans que vous le demandiez : la machine les
  garde dans deux petits fichiers de votre compte, pour que vos autres appareils affichent les mêmes.
  Une machine qui n'en a pas reçoit ceux du premier de vos appareils qui la lit, et un renommage ou un
  déplacement y est écrit. Toute personne qui utilise ce compte les voit et peut les changer. Drover
  les lit à chaque fois qu'il liste la machine, et seulement après la vérification de sa clé d'hôte.
  Sur une machine Windows, c'est son moteur de sessions, à partir de la version 0.34.0, qui les
  écrit ;
- le moteur de sessions de Drover, seulement quand vous demandez son installation ou sa mise à
  jour. Il fonctionne sur la machine, n'écoute pas sur le réseau et n'écrit pas le contenu des
  terminaux sur le disque. Sur la machine, le moteur garde la liste de vos onglets ouverts (nom,
  ordre, titre, dossier, agent et identifiant de sa conversation) pour les rouvrir après un
  redémarrage. La liste reste sur cette machine, lisible par votre seul compte, et ne contient rien
  de ce qu'affichent les terminaux ;
- quand vous le demandez, par machine et par agent, l'ordre d'écrire ou de retirer un hook de
  Drover dans les réglages de cet agent sur la machine : le fichier
  `~/.copilot/hooks/drover.json` pour Copilot, `~/.grok/hooks/drover.json` pour Grok, et
  `~/.claude/skills/drover/.claude-plugin/plugin.json` pour Claude Code. Le moteur l'écrit sur
  place ; rien des réglages de l'agent ne revient sur votre appareil, seulement la présence du hook
  et, avec les réponses parlées, la dernière réponse de Claude.

Si vous désignez une machine par un nom, votre appareil demande son adresse à son service DNS
habituel. Avant l'enregistrement d'une machine, Drover contacte l'adresse que vous avez saisie pour
lire sa clé d'hôte, puis s'y connecte avec le nom d'utilisateur donné et la clé ou le mot de passe
choisi, pour vérifier que la machine l'accepte.

La page « À propos » des réglages comporte des liens : le code source, le guide de contribution et
les nouveautés de votre version sur `github.com`, et la page de Drover sur `www.e-xode.net`. Un clic
sur l'un d'eux demande au système d'ouvrir votre navigateur à cette adresse fixe, qui ne porte ni
identifiant ni paramètre de suivi. Drover lui-même n'adresse aucune requête à ces sites ; le site reçoit alors ce que tout site reçoit de votre
navigateur, selon ses propres règles. Sans clic, il ne se passe rien. La politique de
confidentialité et les licences affichées sur cette page sont lues dans l'application elle-même.

Un lien web écrit dans un terminal, par un programme que vous lancez, s'ouvre dans votre navigateur
seulement quand vous faites Ctrl+clic dessus (sur un écran tactile, quand vous le touchez). Ce peut
être n'importe quelle adresse `http` ou `https`, telle que ce programme l'a écrite, paramètres
compris : le site la reçoit comme pour tout lien que vous suivez. Drover vous montre d'abord
l'adresse complète et son hôte quand elle n'est pas écrite ainsi à l'écran (lien dont la cible est
cachée, adresse que le programme a coupée sur plusieurs lignes ou en partie masquée, nom dans un
autre alphabet, et tout lien d'un onglet où un programme a changé les couleurs du terminal), et
refuse les autres protocoles, un nom d'utilisateur dans l'adresse et les caractères invisibles.
Une adresse qu'un programme a coupée avec une marge ou dans un cadre n'est pas reconnue d'un seul
tenant : la partie que vous touchez s'ouvre telle qu'elle est écrite. Les adresses de votre propre
ordinateur ou réseau s'ouvrent comme les autres.
Drover lui-même ne demande rien à cette adresse.

Sur un écran tactile, Drover ne lit le presse-papiers que lorsque vous touchez « Coller » dans la
barre qu'ouvre un appui long sur le terminal : son texte est placé dans ce terminal, il atteint
donc cette machine, et rien n'en est gardé. Android peut afficher son propre avis indiquant que le
presse-papiers a été lu.

La dictée vocale est désactivée sur un ordinateur tant que vous ne la choisissez pas ; un téléphone
commence avec son propre service vocal. Désactivée, Drover n'affiche aucun micro et n'en ouvre
aucun.

Avec « Ce téléphone », sur Android, quand vous touchez le micro affiché sous le terminal, Drover
demande au service vocal du téléphone d'écouter, jusqu'à ce que vous touchiez le carré rouge,
quittiez Drover ou gardiez le silence, et pendant la durée maximum que vous avez choisie, dix
minutes au plus. En écoute libre, décrite plus bas, il écoute de nouveau après chaque phrase,
jusqu'à ce que vous l'arrêtiez. Ce service peut envoyer le son à son éditeur, selon ses propres
règles et vos réglages. À partir d'Android 14, quand la langue de Drover et la langue de dictée sont
toutes deux automatiques, le service vocal reçoit aussi les langues préférées du téléphone, ainsi
que le français et l'anglais, pour reconnaître celle qui est parlée. Drover ne reçoit que le texte :
il ne reçoit ni ne garde le son, sauf pendant la lecture d'une réponse quand « S'arrêter quand je
parle » est activé. Pendant que vous parlez, ce qui est compris jusque-là s’affiche en gris à
l’endroit de la saisie, sur le téléphone seulement : ces mots en cours ne sont ni conservés ni
envoyés à votre machine.

Avec « En ligne », sur un ordinateur ou un téléphone, Drover lit lui-même le micro, après que
vous l'avez touché ou fait le raccourci de dictée, et jusqu'à ce que vous l'arrêtiez, que vous
gardiez le silence ou que la durée maximum choisie, dix minutes au plus, soit passée ; en écoute
libre, tant qu'elle est active. Le son est gardé en mémoire, jamais écrit sur le disque, et envoyé
en HTTPS à l'adresse que vous avez saisie, avec votre clé, le nom du modèle si vous en avez saisi un
et, si vous avez choisi le français ou l'anglais, cette langue. Le texte revient. Un enregistrement où aucune parole n'est entendue n'est
pas envoyé, Drover ne suit aucune redirection, et « Tester » envoie une seconde de silence. Drover
écarte ses propres bips de ce qu'il enregistre ; avec une sortie audio très en retard, en Bluetooth
par exemple, un bip peut encore y entrer. Qui exploite ce serveur, et ce qu'il en garde, se décide
entre vous et lui.

Un proxy HTTP du système, désigné par ses variables d'environnement (`ALL_PROXY`, `HTTPS_PROXY`,
`HTTP_PROXY`, avec `NO_PROXY` pour les exceptions), est utilisé pour cet appel : il apprend le nom
d'hôte et le port de ce serveur, tandis que le son et la clé restent chiffrés entre Drover et le
serveur. Un proxy réglé seulement dans les paramètres de Windows ou du téléphone n'est pas lu. Un
proxy SOCKS n'est pas pris en charge : quand ces variables en désignent un, Drover n'envoie rien et
indique que le serveur est injoignable.

Dans les deux cas, Drover place le texte dans le terminal de l'onglet où vous avez dicté : le texte
atteint donc cette machine dès qu'il est inséré. Pour une dictée, Drover n'appuie pas sur Entrée de
lui-même : le programme agit quand vous validez, avec la flèche affichée sous le terminal de Claude
Code ou d'OpenCode, ou avec votre clavier. Un programme qui ne reçoit pas un texte collé d'un seul
bloc (un pageur, une question à une touche) agit dessus comme sur une frappe.

L'écoute libre s'active en maintenant le micro, ou le raccourci de dictée, pendant deux secondes sur
un onglet de Claude Code ou d'OpenCode ; la première fois, puis dès que vos paroles iraient ailleurs, Drover demande une confirmation. Tant qu'elle est active et que cet onglet est à l'écran, la transcription que vous
avez choisie écoute sans mot-clé, jusqu'à ce que vous touchiez le micro. Tout ce qui est dit près de
l'appareil peut être entendu : avec « Ce téléphone », par le service vocal du téléphone ; avec « En
ligne », chaque phrase est envoyée à l'adresse que vous avez saisie. Pendant l'écoute libre, la
connexion à vos serveurs peut rester ouverte entre deux appels, une minute au plus sans servir. Après
le silence que vous avez choisi, 1, 1,5, 2 ou 3 secondes, 1,5 sans réglage de votre part, Drover
envoie les mots à l'agent de cet onglet et appuie de lui-même sur Entrée, sauf si vous terminez par
« annule ». Le micro est fermé tant que l'on sait que l'agent attend une réponse, et quand un autre onglet ou une
fenêtre de dialogue est devant. Drover n'envoie rien tant que l'on sait que l'agent attend (on ne le sait pas d'un agent qui ne donne aucun état), quand son état ne peut
pas être lu ou quand sa saisie est en mode shell, ni des mots qui commencent par « ! » ou « / ». Une
phrase pas encore envoyée quand l'agent se met à attendre est abandonnée ; les autres mots que
Drover ne peut pas envoyer restent sur l'onglet, en mémoire, jusqu'à ce que vous les envoyiez ou les
abandonniez. Ces mots, les phrases abandonnées et celles que vous terminez par « annule » figurent
aussi parmi les textes des dernières 24 heures que l'appareil garde. Drover ne reconnaît pas votre
voix : toute personne près de l'appareil peut envoyer des mots à cet agent, et personne ne les relit
avant leur envoi. Avec « En ligne », tout texte que le serveur renvoie est saisi et envoyé. Un
serveur compromis, ou une voix près de l'appareil, peut donc donner des ordres à l'agent, avec les
droits de cet agent sur la machine. L'écoute libre s'arrête quand Drover est masqué, ce que fait le
verrouillage d'un téléphone, ou, sur un ordinateur, quand la fenêtre est réduite. Verrouiller la session d'un ordinateur peut ne pas l'arrêter : touchez le micro avant de vous éloigner. Elle n'a pas de
limite de durée et le silence ne l'arrête pas. Sur un ordinateur, passer à une autre fenêtre ne
l'arrête pas : le micro continue d'écouter.

Les réponses parlées sont désactivées tant que vous n'avez pas choisi de voix. Pendant l'écoute
libre, quand Claude termine dans l'onglet affiché, le moteur de cette machine donne sa dernière
réponse à Drover, qui la lit sans les blocs de code ni les tableaux, jusqu'à 700 caractères. Tant
que cet onglet montre encore Claude au travail, par exemple avec une tâche en arrière-plan, Drover
interroge aussi le moteur à chaque actualisation et lit la réponse d'un tour terminé. Tant qu'un
onglet travaille, la réponse d'un Claude Code lancé à l'intérieur peut être lue avant celle de
l'onglet, et avec « En ligne » son texte part vers votre serveur vocal. Le moteur et Drover ne
gardent ce texte qu'en mémoire. Avec « Ce téléphone » ou « Cet ordinateur », la voix du système
parle ; sur Android, ce service peut envoyer le texte à son éditeur, selon ses propres règles. Avec
« En ligne », le texte est envoyé en HTTPS à l'adresse que vous avez saisie, avec votre clé, et le
son revient. Avec « En ligne », le texte part en plusieurs morceaux, et une réponse prête peut
être envoyée sans être lue finalement. Le micro est fermé pendant que la voix parle, sauf si vous avez activé « S'arrêter
quand je parle » : Drover écoute alors pendant la lecture, sur l'appareil seulement, pour remarquer
que quelqu'un parle. Il garde au plus la dernière seconde et demie en mémoire et n'envoie rien tant
qu'il n'entend pas de voix ; la voix s'arrête alors et ce qui est dit est traité comme en écoute
libre. Avec « En ligne », cette dernière seconde et demie part alors avec la phrase ; elle peut
contenir un peu de la réponse lue, ou n'être que la réponse quand ce qui a été entendu était son
écho. Une première phrase qui ressemble à la réponse reste sur l'onglet, sans être envoyée, et n'est
pas gardée parmi les textes des dernières 24 heures. « Vérifier les haut-parleurs » ouvre aussi le
micro, pendant la lecture d'une phrase fixe, pour savoir si Drover capte sa propre voix : cela se
passe sur l'appareil, et rien de ce que le micro entend n'est envoyé ni gardé. Sous Linux avec des
haut-parleurs, pour retirer sa propre voix du micro, Drover lit ce que l'ordinateur joue, autres
applications comprises, pendant qu'il écoute durant une lecture ou « Vérifier les haut-parleurs ».
Cet enregistrement reste en mémoire et n'est jamais envoyé. Drover garde en mémoire la durée de
chaque étape du dernier échange, sans aucun mot ni son, jusqu'à la fin de l'écoute libre.

Dans la démonstration, le micro ne s'ouvre que sur Android, quand votre réglage et celui choisi
dans la démonstration sont tous deux « Ce téléphone » ; sinon la dictée y est simulée et aucun son
n'est enregistré. Le texte reste dans Drover et n'atteint aucune machine. « Coller » y lit le
presse-papiers de la même façon, pour la démonstration seulement.

Les programmes que vous lancez sur vos machines, un agent de code par exemple, suivent les règles
de leurs propres éditeurs.

## Partage

E-XODE ne vend, ne loue et ne partage aucune donnée : elle n'en reçoit pas. La boutique qui a
fourni l'application (Google Play, par exemple) et le système de l'appareil peuvent traiter des
données sur son installation et son fonctionnement, selon leurs propres règles et vos réglages ;
E-XODE peut voir les statistiques et les rapports d'erreurs que la boutique fournit aux éditeurs.

## Autorisations sur Android

L'accès à Internet, pour joindre vos machines, et l'usage du lecteur d'empreinte
(`USE_BIOMETRIC`, et son ancien nom `USE_FINGERPRINT`), pour afficher la fenêtre du système qui demande votre empreinte ou le code du
téléphone. Aucune autorisation de stockage : seul le fichier que vous choisissez dans le sélecteur
du téléphone est lu. L'accès au micro (`RECORD_AUDIO`), pour la dictée et l'écoute libre
seulement, demandé la première fois que vous touchez le micro. Vous pouvez refuser : avec « Ce
téléphone », la dictée passe alors par la fenêtre vocale du téléphone ; avec « En ligne », il n'y a
pas de dictée ; l'écoute libre ne démarre pas. Les réglages audio (`MODIFY_AUDIO_SETTINGS`, accordés
à l'installation sans question), pour que, avec « S'arrêter quand je parle » activé, une réponse lue sur
le haut-parleur du téléphone et la vérification de ce haut-parleur passent par le son d'un appel, que
le téléphone sait retirer de ce qu'entend son micro ; Drover remet les réglages en place à la fin de
la lecture ou quand vous quittez l'application.

## Conservation et suppression

Les données restent sur l'appareil tant que vous les gardez, sauf les textes de vos dictées, retirés
après 24 heures comme dit plus haut. Retirer une machine dans Drover efface son enregistrement, et
son mot de passe, sur l'appareil ; ses sessions continuent sur la machine. Sur Android, effacer les données de
l'application ou la désinstaller supprime tout ce qui est gardé sur l'appareil, clé comprise. Sur
iPhone (version d'essai), désinstaller Drover laisse dans le trousseau du système ce qu'il y
gardait (la clé de l'appareil, les mots de passe de vos machines, les clés de vos services
vocaux) : Drover l'efface à son premier lancement après une réinstallation, ou après la
restauration du téléphone depuis une sauvegarde. Sans cela, ces éléments y restent. Sur un
ordinateur, les machines et les réglages sont dans le fichier `~/.drover/config.json`, ce qui a été
lu des noms et des places partagés dans `~/.drover/shared.json`, les clés et les mots de passe des
machines dans le trousseau du système (entrées de `dev.exode.drover`, le nom que Drover y garde depuis ses
premières versions) et, quand la clé est protégée par une phrase de passe, dans le dossier de
données de l'application : `~/.local/share/net.e-xode.drover` sous Linux,
`%APPDATA%\net.e-xode.drover` sous Windows. Ce que l'interface retient (machines repliées,
textes des dernières 24 heures) est dans ce dossier sous Linux et dans
`%LOCALAPPDATA%\net.e-xode.drover` sous Windows. Les réglages de la dictée vocale sont dans
`voice.json` du dossier de données de l'application, ceux des réponses parlées dans `speech.json` à
côté, et les clés de vos serveurs vocaux dans le trousseau du système, sous `net.e-xode.drover`. Supprimez-les pour tout retirer.

Sur vos machines, vous supprimez vous-même ce qui s'y trouve : la ligne de Drover dans
`~/.ssh/authorized_keys`, le dossier `~/.cache/drover`, le nom et la place partagés
(`~/.local/share/drover/machine`, ou `machine.name` et `machine.rank` dans
`%LOCALAPPDATA%\drover-engine` ; un appareil qui a encore la machine les écrit à nouveau, tant que
vous n'y retirez pas la machine), les hooks que vous avez demandés
(« Retirer » dans la fenêtre de la machine, ou supprimez `~/.copilot/hooks/drover.json`,
`~/.grok/hooks/drover.json` et `~/.claude/skills/drover`) et, s'il est installé, le moteur (la marche à suivre est dans
[session-engine.md](session-engine.md#removing-the-engine)). La liste de vos onglets tenue par le
moteur est gardée jusqu'à ce que vous les fermiez ou les supprimiez, ou que vous arrêtiez le
moteur : elle est dans `~/.local/share/drover/sessions` sur une machine Linux et dans
`%LOCALAPPDATA%\drover-engine` sur une machine Windows.

## Enfants

Drover est un outil pour les personnes qui administrent des serveurs. Il ne s'adresse pas aux
enfants.

## Vos droits

E-XODE ne détenant aucune donnée issue de l'application, elle n'a rien à montrer, à rectifier ni à
effacer : tout est sur votre appareil et sur vos machines.

## Modifications

Toute modification de cette politique est publiée sur cette page avec une nouvelle date ;
l'historique de la page est public.
