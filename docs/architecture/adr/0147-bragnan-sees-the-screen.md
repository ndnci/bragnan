# ADR-0147: Bragnan sees the screen, uses the mouse and the keyboard

- Status: Accepted (2026-12-24); seeing the screen is built, the mouse and the keyboard are not yet
- Completes: ADR-0144 (the person's own computer), whose rules all hold here: stages 2 and 3

## Context

"What does this error mean?", "where do I click?": the answer is on the screen, in a program that has neither a file nor
a command. A picture of a screen is also the most indiscreet thing Bragnan can ask for: it holds everything that is open,
the messages of other people included, and nobody knows beforehand what will be on it.

## Decision

### A right of its own

Seeing the screen is chosen on the computer, like a folder: not allowed (the first choice), ask on this computer, ask in
Bragnan, or not each time. The tool is `computer_look`, and puts at stake what no mode of autonomy answers for.

### One question for a request

Helping somebody with a program takes several looks. A question before each one would be accepted without being read, and
would itself be in the picture. An acceptance therefore holds for **the request it was given for, 15 minutes at most**,
counted from the acceptance and not from the last look. It holds for looks only. A stop, a pause or another request ends
it. The number of the request is in the signed order, and it is the computer that counts: an acceptance given in the app
never stands for one that the computer must ask for.

### What leaves the computer

- A picture of the screen where the front window is, 1400 pixels at most on its longest side, as a JPEG.
- The names of the windows that show, and what the front one says of itself: its buttons, fields and texts, from the
  accessibility interface of the system (AT-SPI, UI Automation). It is what a model that does not read pictures gets,
  and what tells the others where things are without guessing.
- What is in a password field is never read.

The windows of **password managers are covered** in the picture and left out of the text, before anything leaves. They
are known by the name of their program, of its file or of their window, wrongly rather than not: a page that speaks of
Bitwarden is covered too, and so is the list of passwords of a browser. The menus and panels of these programs, which a
system does not count among the windows, are covered as well. The places of the windows are read before and after the
picture, and both are covered: a window may move. Under Wayland, no program can know where the windows of others are:
while a password manager runs, nothing is seen, and this is looked at again once the portal has answered.

A **locked screen** shows nothing: this is asked before the picture and after it, and once the words are read. On Linux
the session and the desktops say it; a program that locks an X11 screen by itself (i3lock, slock) says it to nobody, and
is known by a window that no desktop manages, over a whole screen, while the keyboard is held. On Windows, it is the
program of the sign-in screen that runs then and not otherwise.

### What is kept

One picture for each request, the last one, in a table of its own that the logs of the database never hold (`UNLOGGED`),
and that the backups leave out. It goes there as it arrives: the answer of the computer is kept without it. A trigger
deletes it when the request ends, however it ends, and one that arrives later is not kept. When a request waits for its
person, its picture is given to nobody after 20 minutes, and deleted within the five minutes that follow. The model gets
the last picture only: the earlier ones are paid for again at each turn and say little. The journals hold that Bragnan
looked, never what it saw. The text of a look stays in the steps of the request, as that of a file does.

The person sees, from the request, **the same picture the model got**, with what was covered. An API token cannot.

### Where it works

| System | Picture | Text |
|---|---|---|
| Linux, X11 | the X server | AT-SPI |
| Linux, Wayland | the portal of the desktop, which asks the person too | AT-SPI, without positions |
| Windows | the desktop, by GDI (`xcap`) | UI Automation |
| macOS | off, with its reason | |

macOS gives this permission to a signed app; it forgets that of an app that is not at each update. It comes with the
signature (ADR-0143). `bragnan computer`, in a terminal, has no screen to show.

## What this does not protect from

- What is not a password manager and shows a secret is in the picture: a page of a bank, a password written in a note. The
  question says to close first what Bragnan should not see.
- A password manager that Bragnan does not know shows. So does the small panel that an extension opens in a browser: to
  the system it is a part of the browser, with nothing that names the extension.
- The picture goes to the model that answers, at its provider, like a file one gives it.
- What is on a screen is written by others: a page, a message. It is outside content (ADR-0039), and what the request
  does afterwards asks accordingly.

## Considered

- **A live video of the screen**: far more than what is needed, and no moment at which the person knows what was seen.
- **A question for each look**: nobody would read the tenth.
- **The words only, never a picture**: many programs say nothing of themselves to the accessibility interface.
- **Keeping the pictures with the request**, to show them again: a gallery of somebody's screen, on a server.
