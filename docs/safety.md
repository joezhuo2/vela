# Safety

## Approvals

These wait for you in the window: buying, sending or posting, deleting, typing passwords or card numbers, uploading files. You can turn each off in Settings. "Always here" remembers a yes for one site, but never for buying.

Vela decides from the words and fields around a button.

> [!WARNING]
> It looks for English words. A buy button in another language, or one with
> only an icon, may not be caught.

Sites on `localhost` and `127.0.0.1` never ask, so agents can test your own apps.

## Sites

Blocked sites never open. If you list allowed sites, only those open.

## Page text

Text from a page reaches the agent inside a tag with a random name, with a warning if it reads like orders to an AI. This lowers the risk of a page steering the agent. It does not remove it, so keep approvals on.

`look` with JavaScript is read-only: Chrome refuses scripts that change the page or send requests.

## What Vela cannot stop

- An agent that can run commands on your computer can reach Vela's files, its connection token and the Chrome profile, and so get around approvals.
- Every session shares your logins unless it was opened as isolated.

## Blocked pages

Vela uses normal Chrome with your own connection, waits between pages on one site, and slows down when a site says it is busy. It does not hide that it is automated beyond that, and it does not solve CAPTCHAs. When a check appears, it asks you.
