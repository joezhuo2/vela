# Changelog

## [0.1.0] - 2026-12-29

First release: a web browser for AI agents, on Windows.

- **Real Chrome** with its own profile, shared by an MCP server with six tools, a command line and a desktop window.
- **Checked steps.** Vela finds the element, checks that nothing covers it, acts, and tells the agent what changed or why it failed.
- **Few tokens.** In 15 web tasks it used 58% fewer tokens and about half the time of Claude in Chrome, with the same right answers. One run per task.
- **Approvals** before an agent buys, sends, deletes, types a password or uploads a file.
- **You take over** for sign-ins, second steps and human checks. Logins stay after a restart. Vela does not solve CAPTCHAs.
- **Parallel sessions**, optionally isolated from your logins, and **flows** that run saved steps again with new values.
