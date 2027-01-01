# Privacy

Vela has no account and no telemetry. It starts Chrome on your PC, and Chrome talks to the sites you and your agents open, and to Google for updates, safe browsing and, if you turn it on, sync.

What a page says goes to your agent, and so to the company that runs its model. That includes pages you are signed in to. Use an isolated session for work that should not see your logins.

## What is stored

Everything is in `%LOCALAPPDATA%\vela`, or in the folder set by `VELA_HOME`:

| Path | What it holds |
|---|---|
| `profile` | Vela's Chrome profile: cookies, logins, history and cache |
| `logs` | Every step per session, with addresses and typed text. Passwords, codes and card numbers are left out. Kept until you delete them |
| `flows` | Saved flows |
| `downloads` | Files that agents downloaded while your own browser was closed. Otherwise they go to Chrome's download folder |
| `browser.json` | The open tabs and window place of your own browser, and the domains you visited in it. Not from incognito tabs |
| `saved` | PDFs and network records that agents saved. Network records have no cookies, sign-in headers or bodies. Kept until you delete them |
| `secrets.json` | [Saved secrets](safety.md#saved-secrets), encrypted for your Windows account |
| `http.json` | The token for MCP over HTTP |
| `settings.json`, `window.json` | Your settings, and the size and place of the window |
| `hub.json`, `chrome.json` | How the parts of Vela find each other while running, with the connection token |

To remove everything, run `vela stop` and delete the folder.
