# Architecture

```
agent ── vela mcp ─┐
shell ── vela … ───┼── hub ── Chrome (DevTools protocol)
you ──── vela-app ─┤
script ─ connect ──┘
```

The hub starts when something needs it, owns Chrome and all sessions, and quits 20 seconds after the last one ends. Clients talk to it over a local socket with a token.

| File | Job |
|---|---|
| `src/hub.rs` | Sessions, steps, approvals, flows, log |
| `src/hub/endpoint.rs` | The address for Playwright and Puppeteer, and what it lets through |
| `src/browser.rs` | Starting Chrome, tabs, frames, input, waiting |
| `src/cdp.rs` | Connection to Chrome |
| `src/win.rs` | Chrome's windows: bringing yours to the front, keeping agents' out of the taskbar |
| `src/page.js` | Runs in each page: reads it, finds elements, checks clicks |
| `src/view.rs` | Page text and what changed |
| `src/safety.rs`, `src/config.rs` | Risk rules, site rules, settings |
| `src/net.rs`, `src/secrets.rs` | Request rules and network records, saved secrets |
| `src/wire.rs`, `src/codec.rs` | HTTP and WebSocket, base64 and dates |
| `src/mcp.rs`, `src/cli.rs`, `src/ipc.rs` | MCP server, command line, socket |
| `src/app.rs` | The window |

## Memory and CPU

Measured on one Windows laptop with one page open and nothing happening:

| | Private memory | CPU |
|---|---|---|
| Hub | 1 MB | 0% |
| Window | 74 MB | 0% |
| Chrome | 303 MB | 0.02% |

About 165 MB of Chrome's share is its graphics process, whatever the page. To keep it down:

- Ads and trackers are not loaded.
- A tab is frozen after 2 minutes without use.
- An agent's tabs close 2 minutes after the agent leaves, others after 30 minutes without use.
- Chrome closes 20 seconds after the last tab. Your own tabs count, and are never frozen or closed.
