# Bragnan working on your computer

Your assistant can work on your own computer: find a file, sort a folder of pictures, bring a document into your
Files, start a program and read what it answers, look at your screen to help you with what you have open, and use the mouse
and the keyboard there. It does so only
on a computer you connected, in the folders you chose, with the programs you chose
([ADR-0144](../architecture/adr/0144-bragnan-on-your-own-computer.md)).

**What is allowed is chosen on the computer itself.** Bragnan shows it in **My Bragnan → My computers**, and nothing
there, nor anything the assistant writes, can change it.

## Connect a computer

There are two ways. Both can be used on the same computer.

| Way | For |
|---|---|
| [The app for computers](desktop.md) | A computer you sit at |
| `bragnan computer`, in [the terminal program](terminal.md#install-it) | A server, or a computer you use from a terminal |

For the sites you use in your browser, and nothing else of the computer, see [Your own browser](browser.md).

### With the app

1. [Install the app and connect it](desktop.md#install-it) to your Bragnan.
2. The app asks whether your assistant may work on this computer: say yes. Later, it is **This computer** in the menu of the icon by
   the clock.
3. Add the folders and programs that your assistant may use, and choose whether it may see your screen, and use the mouse and
   the keyboard.

Connecting the app opens your Bragnan on that computer, and allows nothing else. Until you say yes, **My Bragnan → My computers** shows the
computer as **Not turned on**.

The computer you are looking from has the mark **This computer** in that list, in the app's own window and in the browser that connected
the app: you see at once that there is nothing left to install there. Only that browser keeps it in mind.

### Without a window

In **My Bragnan → My computers → Connect a computer**, choose **Without a window** and create a code. On the
computer, run the command it shows, then:

```sh
bragnan computer allow ~/Documents                  # read what is in this folder
bragnan computer allow ~/Pictures --write           # also change it
bragnan computer allow /usr/bin/git --ask app       # start this program, with your approval in Bragnan
bragnan computer serve                              # wait for what Bragnan asks, until Ctrl+C
```

A computer that is paired already (`bragnan pair`) needs no code: `bragnan computer connect` is enough.

## Who asks you, and when

For each folder, each program, each coding agent and the screen, you choose:

| Choice | What happens |
|---|---|
| Ask on this computer (the first choice) | The computer asks each time. Nothing answers for you |
| Ask in Bragnan | You approve in the app or on your phone, each time |
| Not each time | Bragnan goes on by itself, for exactly that folder or program |

With “not each time”, a change is still asked in Bragnan once the request has read something from outside: a web
page, an email, a file. This is known for one request at a time: when you go on from an answer that was made with a
page, look at what is asked. Several files that go together are asked in one question.

For the screen, one yes holds for the request you gave it for, 15 minutes at most: helping you often takes several looks. It is
the same for the mouse and the keyboard, where “not each time” does not exist: you are always asked. When the
screen is asked for on the computer, so are they: each step shows the screen.

## What it can do

- **Files**: list a folder, find files by their name, read a text file, bring a file into your Files, write a text
  file, copy one of your Files there, make a folder, move, rename. What it deletes goes to the bin of the computer.
- **Programs**: start one you allowed, with its arguments, and read what it answers. There is no command line. When it
  ends, what it left running ends too.
- **Coding agents**: give work on a project to Claude Code, Codex or another one that you installed there.
  [Coding agents](coding-agents.md) says how.
- **Screen**: see what it shows, when you ask for help with it. [Your screen](#your-screen) says how.
- **Mouse and keyboard**: press, fill in, write and scroll on what the screen shows.
  [The mouse and the keyboard](#the-mouse-and-the-keyboard) says how.

**A program is not held inside your folders.** It opens whatever you can open, as when you start it yourself. Many
also run other commands when they are asked to: `bash` and `python`, but also `git`, `make` or `npm`. The computer
warns you about those it knows before you allow them. For a program, “ask on this computer” is the careful choice.

Even inside a folder you allowed, some things stay closed:

- what holds keys and passwords (`.ssh`, `.gnupg`, `.env`, key files), and what starts by itself (`.bashrc`, the hooks
  of a repository…), which it cannot write. This is a list of what is known, not a guarantee: do not allow a folder
  where you keep secrets of another kind;
- the settings of your programs, in the hidden folders of your own folder, `AppData` or `Library`. Browsers keep there
  what signs you in. To let Bragnan in one of them, allow that very folder;
- the programs you allowed: it can start them, not replace them;
- what Bragnan keeps for itself on this computer.

It refuses to run as an administrator.

## Your screen

Ask “what does this error mean?” or “where do I click to export this?”: your assistant looks at your screen, if you
allowed it under **This computer → Screen**. It is off at first.

- It gets **one picture** of the screen as it is at that moment, made smaller, with the names of the windows and the words,
  buttons and fields of the one in front. It never films.
- The windows of **password managers are covered** before the picture leaves your computer, and what is in a password field is
  never read. Bragnan knows them by their names (1Password, Bitwarden, KeePassXC and others): one it does not know, or a password
  written in a note, shows. **Close first what it should not see.** The whole place of such a window is covered, even what is
  in front of it: minimize it if it hides what you want to show.
- A password manager is recognized by its name. The small panel that an **extension** opens in your browser is not: close it
  before Bragnan looks.
- When your screen is **locked**, it sees nothing.
- While it works, **See what it saw of my screen**, on the request, shows the very picture it got. It is deleted when the
  request ends. The words it read stay in the steps of the request, like those of a file.
- The picture goes to the model that answers you. A model that cannot see pictures gets the words only.

| Your computer | |
|---|---|
| Linux, X11 | Works |
| Linux, Wayland | Your desktop also asks you. While a password manager runs, nothing can be seen: its window cannot be covered there |
| Windows | Works |
| macOS | Not yet: macOS forgets this permission at each update of an app that is not signed |

It needs [the app](desktop.md): `bragnan computer` has no screen to show.

## The mouse and the keyboard

Ask “fill in this form with my address” or “export this as a PDF”: your assistant does it in the window you have in front, if
you allowed it under **This computer → Mouse and keyboard**. It is off at first, and needs the screen to be allowed.

1. It looks at the screen, then asks you. The question says what it does first.
2. Your yes holds for that request, 15 minutes at most, and covers all it does there for it.
3. It does one thing at a time, and looks at the screen after each one.

**Stay at your computer while it works.** In an open program it can do what you can: send, buy, delete. A page may also try to
mislead it. A band at the top of the screen says that it works, and you stop it with:

- the **Stop** button of the band;
- **Ctrl+Alt+B**, from any program (not on Wayland);
- the mouse: as soon as you move it, Bragnan stops, and asks you again before it goes on (not on Wayland, where no program
  knows that you move it).

What it never does:

- write in a password field: it asks you to do it;
- touch a password manager, a terminal, the menu or the search that start programs, a question of your system (such as the one
  for your administrator password), or
  Bragnan itself, where you approve things. To use the mouse in a browser, put another page than Bragnan in front;
- press the keys of your system: its menu, Alt+Tab, Ctrl+Alt with another key;
- write in a program that does not say where its cursor is: it could be a password field;
- take your yes from a chat app: it may be open on that very screen. Answer in Bragnan, or on the computer.

An editor or a file manager can change files that your computer starts later. Lend the mouse for what you ask, in the programs
you have open for it, and watch what it does.

Ctrl+V pastes what you copied last: copy nothing secret before you let it work.

| Your computer | |
|---|---|
| Linux, X11 | Works |
| Linux, Wayland | On trial: it presses and fills in what programs offer to screen readers. It cannot move the mouse or type freely, and the band may be under other windows: stop it from the icon by the clock |
| Windows | Works |
| macOS | Not yet, like the screen |

## Stop it

- **On the computer**: `bragnan computer stop`, or **Stop everything** in the menu of the app. What is going on stops,
  and every new order is refused until you start it again, on the computer.
- **From anywhere**: **My Bragnan → My computers → Disconnect**, also in the settings of the phone app.

## See what it did

**My Bragnan → My computers** lists what was asked of each computer, and how it ended. The computer keeps a journal
of its own, which the instance can neither read nor change: `bragnan computer journal`. Each of its lines holds the
print of the one before, and the end is kept apart: a line changed or removed shows. Refused orders that are too many
are counted instead of written one by one. When the journal gets too long, its oldest lines go, and it says how many.

## What this does not protect you from

An instance that somebody broke into, or whose administrator is hostile, can use what you allowed “not each time”,
and can write anything in a question it shows you. It cannot do more than what you allowed on the computer. Connect a
computer only to a Bragnan you trust, and allow only what you need.
