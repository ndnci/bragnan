# ADR-0300: One way to choose a file

Status: Accepted · Date: 2027-01-01 · Completes [ADR-0276](0276-files-as-on-a-computer.md)

## Context
A file was asked for in some thirty places, in four ways: a list searched by name, a list of folders by their paths, a button that opened the window of the computer, and both side by side. A list shows no picture and no folder, so one had to
know the name of the file. Most imports took a file of the computer only: one that was already in Bragnan had to be downloaded first, then sent again.

## Decision
- **Files has one explorer, and it also chooses**: `Explorer` takes `picking` (a file, several, or a folder). Nothing is moved, renamed nor deleted meanwhile; what does not suit is there, pale, with the reason; the trash, the drives and the
  sorting rules are not. A file of the computer can be sent from it, and is then chosen. Another space can be opened when the field allows any of them.
- **A file that stays in Files** (the picture of a page, a cell of a table, a folder to move to…) is a field that says what is chosen and opens that window: `ChooseFile`, `ChooseFiles`, `ChooseFolder`.
- **A file that is only read** (an import, a photo, a skill…) is a button with two ways: from this computer, sent as it is and **never kept in Files**, or from the files of Bragnan, read then given to the same import. It is `GiveFile`, with the
  button of Mantine's `FileButton`.
- **The phone does the same** with `ChooseSheet` and its fields, made of the same rows as its Files screen, and `GiveSheet`.
- **Secrets stay apart**: the passwords of another application, the private key of a bank and the configuration of a VPN are taken from the device only. Offering Files would invite people to keep them there.
- **Guards**: a test on the web and one in the phone app refuse any other field that asks for a file, and any other list of files or folders, unless it is named there with its reason.

The server now answers a folder asked by its id alone with the space it is in. It took the personal space for granted, and said that a folder of a shared space did not exist.

## Considered
- **Better lists** (pictures, paths): still a second way to look for a file, without the folders, the sorting nor the sending.
- **Storing every imported file**: simpler, one way only, but a bank statement or an archive would stay in Files without anybody asking for it.
- **A menu of the computer's own on every field**: two buttons beside each field, which is what there was.
