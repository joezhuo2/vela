<p align="center">
  <img src="assets/vela.png" alt="Vela" width="112">
</p>

<h1 align="center">Vela</h1>

<p align="center">
  <a href="https://github.com/joezhuo2/vela/releases/latest"><img src="https://img.shields.io/github/v/release/joezhuo2/vela?logo=github&color=orange" alt="release"></a>
  <a href="https://github.com/joezhuo2/vela/releases"><img src="https://img.shields.io/github/downloads/joezhuo2/vela/total?logo=github&color=blue" alt="downloads"></a>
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
  <a href="#privacy">Privacy</a> •
  <a href="#license">License</a>
</p>

> Vela is a web browser for AI agents and for you, at the same time. It drives real Chrome, shows pages to the agent as short lines of text, checks every step it takes, and asks you before it buys, sends or deletes anything.

> [!IMPORTANT]
> Vela runs on Windows and needs Google Chrome. It has its own Chrome profile,
> apart from your everyday one.

## Install

Get the latest zip from
[Releases](https://github.com/joezhuo2/vela/releases/latest) and unpack it where
it can stay.

- Open `vela-app.exe`. It shows the command that connects Claude Code:

```bash
claude mcp add -s user vela -- "C:\path\to\vela.exe" mcp
```

- Other MCP clients work the same way: run `vela.exe` with `mcp`.
- Click **Your browser** to browse and sign in yourself. Agents share those logins, and ask before they open a site you use.

> [!NOTE]
> The files are not signed, so Windows may warn you the first time.

## Features

| | What it does |
|---|---|
| **[Your browser too](docs/features.md#your-browser)** | Browse in a normal Chrome window while agents work in theirs. Your tabs are never touched, and come back next time |
| **[Checked steps](docs/features.md#steps)** | Finds the element, checks that nothing covers it, acts, and confirms the result. A failed step says why |
| **[Few tokens](docs/features.md#reading-pages)** | Pages are short lines with refs like `e12`, and after a step the agent gets only what changed |
| **[Many steps per call](docs/tools.md#steps)** | A whole form, or "click until gone" for a Load more button, is one call |
| **[Real browser](docs/features.md#pace)** | Your Chrome, your connection, natural input and a pause between pages on the same site |
| **[You take over](docs/features.md#sign-ins-and-human-checks)** | Sign-ins, second steps and human checks are handed to you, then the agent goes on |
| **[Approvals](docs/safety.md)** | Opening a site you use, buying, sending, deleting, passwords, uploads and changing requests wait for your yes |
| **[Parallel sessions](docs/features.md#sessions)** | Each agent has its own tabs, and can be isolated from your logins |
| **[Other ways to read](docs/features.md#other-ways-to-read)** | Markdown, fields as JSON, links, forms, PDF, full-page pictures and network records |
| **[Requests under control](docs/features.md#requests-size-and-proxy)** | Block, change or answer requests, and set the window size or proxy, per session |
| **[Saved secrets](docs/safety.md#saved-secrets)** | An agent fills a password by its name and never sees it |
| **[Playwright and Puppeteer](docs/features.md#playwright-and-puppeteer)** | Connect your scripts to a session of their own, apart from your tabs |
| **[Flows](docs/features.md#flows)** | Save the steps that worked under a name and run them again with new values |
| **[The window](docs/features.md#the-window)** | Every session with a live view and a log of each step |

> [!NOTE]
> Vela does not solve CAPTCHAs or fake its identity. On 20 bot-protected sites it
> was let in exactly as often as plain Chrome: 19 of 20.

## Benchmark

32 web tasks with Claude Sonnet 5.6, five runs each in both browsers, January 1, 2027:

| | Vela | Claude in Chrome |
|---|---|---|
| Right, 8 hard tasks Vela was never tuned on | 40 of 40 | 33 of 40 |
| Right, the other 24 tasks | 120 of 120 | 120 of 120 |
| Mean time per run | 20 s | 54 s |
| Tokens, all runs | 19.1 M | 47.0 M |
| Cost, all runs | $7.43 | $19.95 |

Most of the lead in accuracy comes from one page that keeps moving. [How it was measured](docs/benchmark.md) has every task, the failures and the limits.

## Documentation

| File | What it covers |
|---|---|
| [docs/features.md](docs/features.md) | Every feature in detail |
| [docs/tools.md](docs/tools.md) | The six MCP tools, steps, targets and the command line |
| [docs/safety.md](docs/safety.md) | Approvals, site rules, logins, and what Vela cannot protect you from |
| [docs/privacy.md](docs/privacy.md) | What Vela stores and who sees your pages |
| [docs/benchmark.md](docs/benchmark.md) | Tasks, numbers, limits and how to run it |
| [docs/development.md](docs/development.md) | Building, testing and releasing |
| [docs/architecture.md](docs/architecture.md) | Processes, source files and memory use |
| [APP-MAP.md](APP-MAP.md) | Which code draws each part of the window |
| [CHANGELOG.md](CHANGELOG.md) | What changed in each release |

## Development

Vela is written in Rust, with egui for the window. You need stable Rust.

```bash
git clone https://github.com/joezhuo2/vela.git
cd vela
cargo build --release
cargo test
```

More is in [docs/development.md](docs/development.md).

## Privacy

Vela has no account and no telemetry. Pages go to your agent, and so to the
company that runs its model. [docs/privacy.md](docs/privacy.md) lists every file
it keeps.

## License

[MIT](LICENSE). The Inter font is under the [OFL](assets/fonts/OFL-Inter.txt).
