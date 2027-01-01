# Tools and commands

| Tool | What it does |
|---|---|
| `open` | Opens a page and returns it. Takes `size`, `proxy` and `rules` for the session |
| `act` | Runs steps in order, stops at the first that fails, returns what changed |
| `look` | Reads the page again: all, one element, lines with some words, [another form](#look), chosen fields, or the result of read-only JavaScript |
| `tabs` | Lists, switches and closes tabs |
| `user` | Hands the browser to you and waits |
| `flow` | Saves steps under a name and runs them again |

## Steps

`click`, `double_click`, `right_click`, `click_at`, `fill`, `type`, `select`, `check`, `uncheck`, `press`, `hover`, `scroll`, `drag`, `upload`, `wait`, `dialog`, `open`, `back`, `forward`, `reload`, `clear_cookies`.

- `click` with `to: "gone"` keeps clicking until the element disappears, at most 60 times.
- `scroll` takes `down`, `up`, `left`, `right`, `top`, `bottom`, a number of screens like `5`, or a place like `80%`. With `on` it scrolls that area, or at a position. `end` loads an endless list, at most 40 screens per step.
- `select` on a text editor selects the words in `text`, so the next click can make them bold.
- `type` writes at the cursor.
- `fill` with `secret: "name"` types a [saved secret](safety.md#saved-secrets).
- `clear_cookies` works only in isolated sessions.
- `fill` with `to: "enter"` submits after typing.

## Targets

| Form | Example |
|---|---|
| Ref from the page | `e12`, or `f2e12` inside a frame |
| Role and name | `button "Save"`; Vela waits up to 5 seconds for it to appear |
| Exact visible text | `Drop here` |
| CSS selector | `#cart`, or `tr:has-text("ACME") button` for a button in one row |
| Position | `300,120` |

If a name fits several elements, the step fails and lists their refs.

## Look

`look` with `as`:

| Value | Returns |
|---|---|
| `text`, `markdown`, `html` | The page, or the part in `on`. HTML leaves out field values |
| `links` | Every link once, with its address |
| `forms` | Forms and fields without their values |
| `meta` | Title, description, Open Graph and JSON-LD |
| `cookies` | Names, sites and expiry, never values |
| `screenshot`, `full_screenshot` | A picture of the view, or of the whole page |
| `pdf`, `har` | The path of a saved file |

`extract` returns fields as JSON. A field is a CSS selector, or an object with `selector`, `attr`, `all` and `fields`:

```json
{"title": "h1", "rows": {"selector": ".item", "all": true, "fields": {"name": "h3", "link": {"selector": "a", "attr": "href"}}}}
```

## Requests

`rules` on `open` holds for the whole session. `[]` clears them.

```json
[{"url": "*ads*", "block": true},
 {"url": "https://a.com/api/*", "answer": {"status": 200, "body": "{}"}},
 {"url": "https://a.com/*", "change": {"headers": {"X-Test": "1"}}}]
```

## MCP options

| Option | Effect |
|---|---|
| `vela mcp --tools open,act,look` | Offers only these tools |
| `vela mcp --http 8765` | Serves MCP at `http://127.0.0.1:8765/mcp`. It prints the token that clients send as `Authorization: Bearer …` |

## Command line

`vela help` lists the commands. `vela browse [url]` opens your own browser window. The others work in an agent session, like the MCP server:

```
vela --session work open news.ycombinator.com
vela --session work look --find "Show HN"
```

## Settings

| Variable | Meaning |
|---|---|
| `VELA_HOME` | Folder for the profile, settings, flows and logs. Default `%LOCALAPPDATA%\vela` |
| `VELA_NO_APP` | Set it to stop the window from opening by itself |
