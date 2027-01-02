# Configuration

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
- `theme` is `night` (when the key is absent), `day`, `ember`, `sage`, `paper` or `custom`; an
  unknown word means Night. The earlier words `modernDark`, `modernLight` and `solarizedLight` are
  read as `ember`, `sage` and `paper`. `customTheme` holds the colours of
  the custom theme: `base`, one of the five names above, then `ui` (15 colours) and `terminal`
  (21 colours, the names xterm.js uses), written in full by the settings window the first time
  « Custom » is chosen. A colour is `#rrggbb`, and `#rrggbbaa` for `overlay` only. One that is
  missing or badly written takes the value of `base`, and the colours panel lists it; such a
  value, or an unknown theme word, is dropped at the next change Drover writes to the file. A
  version before 0.14.0 refuses a file that has `theme` or `customTheme`: choose Night and
  remove `customTheme` before going back. A version from 0.14.0 to 0.26.0 does not know `ember`,
  `sage` and `paper`, and shows Night.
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
- A machine signs in with a key unless it holds `"signIn": "password"`. The password itself is never
  in this file: Drover asks for it and keeps it as
  [machines.md](machines.md#signing-in-with-a-password) says. A version before 0.35.0 refuses a
  file that has `signIn`: set such a machine back to a key before going back.
- Drover writes `"passwordRefused": true` beside a machine whose stored password must not be used
  again: after the machine refused it, or when a first host key is saved while the keychain does not
  answer. It removes it when it stores a new password, or when you set the machine back to a key and
  the old password could be erased. A version before 0.35.0 refuses a file that has it.
- An invalid file is reported and never overwritten. No private key, passphrase or password is
  stored in it.
