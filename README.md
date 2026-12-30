<p align="center">
  <img src="assets/vela.png" alt="Vela" width="112">
</p>

<h1 align="center">Vela</h1>

<p align="center">
  <img src="https://img.shields.io/badge/platform-Windows-lightgrey" alt="platform: Windows">
  <img src="https://img.shields.io/badge/Rust-2024-DEA584?logo=rust&logoColor=white" alt="Rust 2024">
  <img src="https://img.shields.io/badge/MCP-6%20tools-6fd3c0" alt="MCP, 6 tools">
</p>

<p align="center">
  <a href="#install">Install</a> •
  <a href="#features">Features</a> •
  <a href="#benchmark">Benchmark</a> •
  <a href="#documentation">Documentation</a> •
  <a href="#development">Development</a> •
  <a href="#license">License</a>
</p>

> Vela is a web browser for AI agents. It drives real Chrome, shows pages to the agent as short lines of text, checks every step it takes, and asks you before it buys, sends or deletes anything.

<p align="center">
  <img src="assets/app.png" alt="The Vela window: a session list, a live view of the agent's page and the list of its steps" width="720">
</p>

## Install

You need Windows, Google Chrome and [Rust](https://rustup.rs).

```
cargo build --release
claude mcp add -s user vela -- "<path to vela>\target\release\vela.exe" mcp
```

Any MCP client works the same way. `vela-app.exe` opens the window, and it opens by itself when an agent needs you.

> [!IMPORTANT]
> Vela has its own Chrome profile, apart from your everyday one. Sign in to a
> site once from the Vela window and your agents stay signed in there.

## Features

| | What it does |
|---|---|
| **Checked steps** | Finds the element, checks nothing covers it, acts, and confirms the result. A failed step says why |
| **Few tokens** | Pages are short lines with refs like `e12`. After a step the agent gets only what changed |
| **Many steps per call** | A whole form, or "click until gone" for a Load more button, is one call |
| **Real browser** | Your Chrome, your connection, natural input and a pause between pages on the same site |
| **You take over** | Sign-ins, 2FA and human checks are handed to you, then the agent goes on |
| **[Approvals](docs/safety.md)** | Buying, sending, deleting, passwords and uploads wait for your yes |
| **Parallel sessions** | Each agent gets its own tabs. A session can also be isolated from your logins |
| **Flows** | Save the steps that worked under a name and run them again with new values |
| **Log** | Every step is shown in the window and saved, with secrets left out |

> [!NOTE]
> Vela does not solve CAPTCHAs or fake its identity. Some sites still turn
> agents away, and then it asks you.

## Benchmark

The same 15 web tasks with Claude Sonnet 5.6, run once each on December 29, 2026:

| | Vela | Claude in Chrome |
|---|---|---|
| Right answers | 15 of 15 | 15 of 15 |
| Time | 214 s | 412 s |
| Calls | 49 | 98 |
| Tokens | 1.41 M | 3.32 M |
| Cost | $0.54 | $1.49 |

11 of the tasks were also used to tune Vela. [How it was measured](docs/benchmark.md) has every task and the limits.

## Documentation

| | |
|---|---|
| [Tools and commands](docs/tools.md) | The six MCP tools, targets and the command line |
| [Safety](docs/safety.md) | Approvals, site rules, page text, and what Vela cannot protect you from |
| [Benchmark](docs/benchmark.md) | Tasks, numbers and how to run it |
| [Architecture](docs/architecture.md) | Processes, files and memory use |
| [App map](APP-MAP.md) | Every region of the window and its code |
| [Changelog](CHANGELOG.md) | What changed |

## Development

```
cargo test
```

The browser tests start their own Chrome with a temporary profile.

## License

[MIT](LICENSE). The Inter font is under the [OFL](assets/fonts/OFL-Inter.txt).
