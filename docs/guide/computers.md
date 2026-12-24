# Bragnan working on your computer

Your assistant can work on your own computer: find a file, sort a folder of pictures, bring a document into your
Files, start a program and read what it answers. It does so only on a computer you connected, in the folders you
chose, with the programs you chose
([ADR-0144](../architecture/adr/0144-bragnan-on-your-own-computer.md)).

**What is allowed is chosen on the computer itself.** Bragnan shows it in **My Bragnan → My computers**, and nothing
there, nor anything the assistant writes, can change it.

## Connect a computer

There are two ways. Both can be used on the same computer.

| Way | For |
|---|---|
| [The app for computers](desktop.md) | A computer you sit at |
| `bragnan computer`, in [the terminal program](terminal.md#install-it) | A server, or a computer you use from a terminal |

### With the app

1. [Install the app and connect it](desktop.md#install-it) to your Bragnan.
2. Open **This computer** in the menu of the icon by the clock, and turn it on.
3. Add the folders and programs that your assistant may use.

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

For each folder and each program, you choose:

| Choice | What happens |
|---|---|
| Ask on this computer (the first choice) | The computer asks each time. Nothing answers for you |
| Ask in Bragnan | You approve in the app or on your phone, each time |
| Not each time | Bragnan goes on by itself, for exactly that folder or program |

With “not each time”, a change is still asked in Bragnan once the request has read something from outside: a web
page, an email, a file. This is known for one request at a time: when you go on from an answer that was made with a
page, look at what is asked. Several files that go together are asked in one question.

## What it can do

- **Files**: list a folder, find files by their name, read a text file, bring a file into your Files, write a text
  file, copy one of your Files there, make a folder, move, rename. What it deletes goes to the bin of the computer.
- **Programs**: start one you allowed, with its arguments, and read what it answers. There is no command line. When it
  ends, what it left running ends too.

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
