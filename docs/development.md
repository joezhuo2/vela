# Development

## Build from source

You need Windows, Google Chrome and stable Rust (edition 2024).

```bash
git clone https://github.com/joezhuo2/vela.git
cd vela
cargo build --release
```

This makes `target/release/vela.exe` (command line, MCP server and hub) and `target/release/vela-app.exe` (window).

> [!NOTE]
> `vela.exe` is locked while the hub runs. Run `vela stop` before building again.

## Test

```bash
cargo test
```

The browser tests start their own Chrome with a temporary profile and a local test site. GitHub runs only the unit tests.

## Environment

| Variable | Effect |
|---|---|
| `VELA_HOME` | Another folder for the profile, settings and logs |
| `VELA_NO_APP` | The window does not open by itself |
| `VELA_TEST_WINDOW` | The window opens off-screen |

## Release

Set the version in `Cargo.toml`, add a section to `CHANGELOG.md`, and push a tag such as `v0.1.0`. GitHub builds the files and makes the release.

How the parts fit together is in [architecture.md](architecture.md), and the measurements are in [benchmark.md](benchmark.md).
