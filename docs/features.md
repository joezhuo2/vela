# Features

## Reading pages

A page reaches the agent as short lines of text. Everything it can use has a ref:

```
# Sign in
form:
 [e1 textbox User]
 [e2 password Password]
 [e3 button Sign in]
```

- After a step, the agent gets only the lines that changed.
- Long pages come one screen at a time.
- Frames, shadow DOM, hover menus and open dialogs are read too.
- `look` can also return one element, lines with some words, plain text, a picture, or the result of read-only JavaScript.

## Steps

Before a click, Vela scrolls to the element, waits until it stops moving and checks that nothing covers it. After typing, it checks what the field now holds. A step that fails stops the rest and says why.

One call can hold many steps, such as a whole form. All steps and targets are in [tools.md](tools.md).

## The window

`vela-app.exe` shows every session, a live view of its page and the list of its steps. It opens by itself when an agent needs you.

- **Take control** puts the real Chrome window in front of you. Hand it back when you are done.
- **Approvals** wait under the page title. See [safety.md](safety.md).
- **Settings** has approvals, blocked and allowed sites, and ad blocking.

`Ctrl+T` opens a site yourself, and `Ctrl+,` opens the settings.

## Sign-ins and human checks

Open a site from the window and sign in once. Agents stay signed in there, also after a restart.

When a page wants a sign-in, the agent is told to ask you. A human check that does not clear by itself is handed to you, and the agent goes on once it is gone. Vela never solves one.

## Sessions

Each agent gets its own session with its own tabs. Sessions share your logins. An isolated session starts with none and forgets everything at the end.

## Flows

When a job worked, the agent can save its steps under a name. Running the flow again needs one call and can take new values.

## Pace

Vela waits a moment between pages on the same site and slows down when a site says it is busy.
