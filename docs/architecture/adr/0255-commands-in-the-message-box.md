# ADR-0255: Commands in the message box, the same everywhere

- Status: accepted
- Date: 2026-12-30
- Uses: ADR-0098 (what a request is given), ADR-0111 (everything everywhere), ADR-0128 (one message box), ADR-0183 (commands of the chat apps)

## Context

What a message can be given (deep research, a check, private…) is behind two menus of the message box: two clicks for each. The
terminal had words for the same things, written after a slash, and the chat apps had others. Nothing kept the two lists together.

## Decision

- **A message that begins with a slash shows the commands**, on the web and on the phone: a sign, a name and what each does. Letters
  make the list shorter, and the name in the person's language finds a command too.
- **At the beginning only.** In the middle of a message a slash is a path, a fraction or a choice between two words.
- **Nothing is new behind them.** Each does what the "+" or the arrow of the send button does, shows the same chip, and is off for the
  same reason, written in its line.
- **A space after a command uses it**, and what follows is the message: `/deep compare these phones`, as in the chat apps.
- **What is not a command is a message**: `/etc/hosts` is sent as it is. Escape leaves the words of a command as they are.
- **One list**, `contracts/commands.json`, says which commands each place has. A word does the same thing wherever it exists and is the
  same in every language. Tests compare the list with the web, the terminal and the chat apps.
- The terminal gets what it lacked: `/budget`, and `--budget` and `--minutes`.

## Not done

- Commands made by the person: a skill already does it, asked for in words.
- Real-time talk by command on the phone, which does not have it.
