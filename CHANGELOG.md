# Changelog

## [0.1.1] - 2027-01-01

Use Vela as your own browser while agents work beside you.

### Added

- **Your browser.** A new row in the window opens a normal Chrome window for you, and `vela browse [url]` does the same. Vela does not read or control your tabs, never closes them, and brings them back the next time you open it. Agents work in windows of their own.
- **Approval for your sites.** An agent needs your yes before it opens a site you have used in your own browser, also through a link, a redirect or a pop-up. "Always here" remembers it, and you can turn it off in Settings.

### Changed

- "Open a site" now opens it in your own browser instead of in a session.
- Chrome sync, Chrome's own updates of its parts, and page translation work again in Vela's Chrome.
- Blocked and allowed sites apply to agents, not to your own tabs.
- Agent windows that are out of sight no longer show in the taskbar or in Alt+Tab.
- While your browser is open, agents' downloads go to Chrome's own download folder too.

### Fixed

- A link, form or script that opened a new tab could show an agent a blocked site, or one outside the allowed list. New tabs are now checked before they load anything.
- Clicks are no longer lost in one agent while another opens a pop-up on the same site. Tabs of one site now run apart, which takes more memory when several are open.
- An approval no longer stays hidden behind the "Open a site" page.
- Agent windows left behind when Vela's background process was killed are closed when it starts again.

## [0.1.0] - 2026-12-29

First release: a web browser for AI agents, on Windows.

- **Real Chrome** with its own profile, shared by an MCP server with six tools, a command line and a desktop window.
- **Checked steps.** Vela finds the element, checks that nothing covers it, acts, and tells the agent what changed or why it failed.
- **Few tokens.** In 15 web tasks it used 58% fewer tokens and about half the time of Claude in Chrome, with the same right answers. One run per task.
- **Approvals** before an agent buys, sends, deletes, types a password or uploads a file.
- **You take over** for sign-ins, second steps and human checks. Logins stay after a restart. Vela does not solve CAPTCHAs.
- **Parallel sessions**, optionally isolated from your logins, and **flows** that run saved steps again with new values.
