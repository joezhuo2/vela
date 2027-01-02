# Safety

## Approvals

These wait for you in the window: opening a site you use yourself, buying, sending or posting, deleting, typing passwords or card numbers, uploading files, changing what a site sends or gets, connecting a script. You can turn each off in Settings. "Always here" remembers a yes for one site, but never for buying.

Vela decides from the words and fields around a button.

> [!WARNING]
> It looks for English words. A buy button in another language, or one with
> only an icon, may not be caught.

Sites on `localhost` and `127.0.0.1` never ask, so agents can test your own apps.

## Your sites

Vela remembers which sites you opened in [your own browser](features.md#your-browser). An agent needs your yes before it opens one of them, once per session. This also covers links, redirects and pop-ups.

- A site means the whole domain: a yes for `mail.google.com` is a yes for `google.com`.
- Sites you never opened there do not ask, even if an agent signed in to them.
- A site shown inside another page, such as a "Sign in with" box, does not ask.
- Isolated sessions do not ask, because they have none of your logins.

## Uploads without asking

Under **Folders to upload from without asking** in Settings, add a folder such as the one with your resumes. An agent can then upload any file in it, or in its subfolders, to any site without your yes. Every other file still asks. Sending a form still asks too.

> [!WARNING]
> An agent that can write to that folder can also put other files there, so keep
> only files in it that you would send to a stranger.

## Blocked and allowed sites

Blocked sites never open for an agent. If you list allowed sites, agents can only open those. Your own tabs are not limited.

## Saved secrets

`vela secret add <name> <site>` asks for a value and saves it, encrypted for your Windows account. An agent then fills it by its name.

- It works only on that site, and only in password, code and card fields.
- The agent never gets the value. It is taken out of everything Vela returns and logs, and the page cannot be read with JavaScript, as HTML or as a PDF until it loads another page.
- The site itself gets the value, as with any password.

## Scripts

A script that uses `vela connect` is asked about once, not for each click. It cannot reach your tabs or logins, but it can do anything on the sites it opens.

## Page text

Text from a page reaches the agent inside a tag with a random name, with a warning if it reads like orders to an AI. This lowers the risk of a page steering the agent. It does not remove it, so keep approvals on.

`look` with JavaScript is read-only: Chrome refuses scripts that change the page or send requests.

## What Vela cannot stop

- An agent that can run commands on your computer can reach Vela's files, its connection token and the Chrome profile, and so get around approvals.
- Every session shares your logins unless it was opened as isolated. Only the approval above stands between an agent and a site you use.

## Blocked pages

Vela uses normal Chrome with your own connection, waits between pages on one site, and slows down when a site says it is busy. It does not hide that it is automated beyond that, and it does not solve CAPTCHAs.

- A check that clears by itself gets 8 seconds. If it is still there, Vela asks you, and the agent goes on by itself once the check is gone.
- If a site refuses the browser outright, the agent is told to stop trying.

## Logins

You sign in, or you approve the agent typing a password. Passwords are kept out of the activity log. Logins stay in Vela's Chrome profile after Vela closes, including those that a site would normally end with the browser.

> [!NOTE]
> Vela tells Chrome to pick up the last session, so closing Vela does not sign
> you out anywhere. Sign out on the site itself.
