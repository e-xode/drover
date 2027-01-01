# Contributing

Bug reports, fixes, documentation and focused features are welcome. For a feature, open an issue
first: Drover aims to stay small.

## Setup

Node.js as written in `.nvmrc`, then:

```bash
npm ci
npm run dev
```

`npm run dev` shows the interface with preview data, without contacting any machine. The full
application needs Rust: see [docs/building.md](docs/building.md).

## Sending a change

1. Fork the repository and create a branch from `main`.
2. Run `./scripts/check.sh`, and `npm run test:browser` (it needs Google Chrome). CI runs both.
   Without a Rust toolchain the first one uses Docker.
3. Add a line to `CHANGELOG.md` under `## [Unreleased]` when the change is visible to users.
4. Open a pull request to `main`. It is merged once the `checks` job passes and a maintainer has
   approved it. On a first contribution, a maintainer starts the checks by hand.

## Rules

- Everything committed is in English. Interface texts go through `vue-i18n`, with the same keys in
  `src/i18n/en.json` and `fr.json`.
- No code comments in `.vue`, `.js`, `.scss` or `.rs`.
- Commands sent to a machine are built in `crates/drover-core`, never in the interface.
- No secret, no real host name, address or user name in code, tests or documentation: examples use
  `*.example.test`.

The architecture is described in [docs/architecture.md](docs/architecture.md).

## Security

Do not open a public issue for a vulnerability: see [SECURITY.md](.github/SECURITY.md).
