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
page, an email, a file. A text written by somebody else must never be enough to change your computer. Several files
that go together are asked in one question.

## What it can do

- **Files**: list a folder, find files by their name, read a text file, bring a file into your Files, write a text
  file, copy one of your Files there, make a folder, move, rename. What it deletes goes to the bin of the computer.
- **Programs**: start one you allowed, with its arguments, and read what it answers. There is no command line. A
  program that runs what it is given (`bash`, `python`, `ssh`…) can do all that you can do: the computer warns you
  before you allow it.

It never opens the folders that hold keys and passwords (`.ssh`, `.gnupg`, those of browsers and password managers),
even inside a folder you allowed, and it refuses to run as an administrator.

## Stop it

- **On the computer**: `bragnan computer stop`, or **Stop everything** in the menu of the app. What is going on stops,
  and every new order is refused until you start it again, on the computer.
- **From anywhere**: **My Bragnan → My computers → Disconnect**, also in the settings of the phone app.

## See what it did

**My Bragnan → My computers** lists what was asked of each computer, and how it ended. The computer keeps a journal
of its own, which the instance can neither read nor change: `bragnan computer journal`. Each of its lines holds the
print of the one before: a line changed or removed shows.

## What this does not protect you from

An instance that somebody broke into, or whose administrator is hostile, can use what you allowed “not each time”,
and can write anything in a question it shows you. It cannot do more than what you allowed on the computer. Connect a
computer only to a Bragnan you trust, and allow only what you need.
