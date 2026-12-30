# Contributing

Bug reports and pull requests are welcome.

## Reporting a bug

Open an issue with the bug report template. Include your Vela, Windows and Chrome versions, and the page it happened on if you can share it.

## Build and test

You need Windows 10 or 11 (x64), Google Chrome and Rust stable, edition 2024.

```bash
cargo build --release
cargo test
```

More is in [docs/development.md](docs/development.md).

## Pull requests

Branch from `main` and open a pull request back into `main`. Keep changes and commits small.

Before opening a PR:

- Run `cargo test`. The browser tests need Chrome and do not run on GitHub.
- Add an entry to `CHANGELOG.md` for anything a user would notice.
- Update `APP-MAP.md` if a region of the window is added, moved or removed.
- Make sure no secrets, tokens or personal paths are committed.

Changes that solve CAPTCHAs or fake the browser's identity will not be merged.

## Code style

- Do not add explanatory comments. Use a one-line comment only for a non-obvious why.
- New logic gets a small test.
