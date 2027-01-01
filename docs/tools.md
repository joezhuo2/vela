# Tools and commands

| Tool | What it does |
|---|---|
| `open` | Opens a page and returns it |
| `act` | Runs steps in order, stops at the first that fails, returns what changed |
| `look` | Reads the page again: all, one element, lines with some words, plain text, a picture, or the result of read-only JavaScript |
| `tabs` | Lists, switches and closes tabs |
| `user` | Hands the browser to you and waits |
| `flow` | Saves steps under a name and runs them again |

## Steps

`click`, `double_click`, `right_click`, `click_at`, `fill`, `select`, `check`, `uncheck`, `press`, `hover`, `scroll`, `drag`, `upload`, `wait`, `dialog`, `open`, `back`, `forward`, `reload`.

- `click` with `to: "gone"` keeps clicking until the element disappears, at most 60 times.
- `scroll` with `text: "end"` loads an endless list, at most 40 screens per step.
- `fill` with `to: "enter"` submits after typing.

## Targets

| Form | Example |
|---|---|
| Ref from the page | `e12`, or `f2e12` inside a frame |
| Role and name | `button "Save"`; Vela waits up to 5 seconds for it to appear |
| Exact visible text | `Drop here` |
| CSS selector | `#cart` |
| Position | `300,120` |

If a name fits several elements, the step fails and lists their refs.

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
