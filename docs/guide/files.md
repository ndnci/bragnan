<script setup>
import { withBase } from "vitepress";
</script>

# Files

Everything you send to Bragnan and everything it makes is in **Files**, in folders, with its earlier versions and a trash.

<img :src="withBase('/screenshots/files-light.png')" alt="The file explorer: folders, photos, a PDF and a 3D object">

## Finding your way

It works as the files of a computer do. At the start of the screen: your **favorites**, the **places** (recent, shared, trash), your **folders** and your drives. Fold the
parts you do not need, or hide them all.

**Show** says how files look: icons, a list or details, in which order, and with or without hidden files (those whose name begins with a dot). Each device
remembers its own choice.

To choose: click a file, Ctrl + click for one more, Shift + click for all those in between, or draw a frame around them with the mouse. Double-click to open. On a phone, press to
open and press longer to choose.

| To | Do this |
| --- | --- |
| move | drag onto a folder, or Ctrl + X then Ctrl + V |
| copy | hold Ctrl while you drag, or Ctrl + C then Ctrl + V |
| rename | F2 |
| put in the trash | Del |
| delete for good, once you have confirmed | Shift + Del |
| choose everything | Ctrl + A |
| go up one folder | Backspace, or Alt + ↑ |
| go back and forward | Alt + ← and Alt + → |
| see everything you can do | the right button of the mouse |

On a Mac, ⌘ takes the place of Ctrl, Alt (⌥) the one of Ctrl while you drag, and ⌘ + ⌫ puts in the trash. Files dragged from your computer are uploaded where you drop them.

When a name is already in the folder, Bragnan asks: **keep both**, **replace** (the one that was there goes to the trash) or **skip**.

## Choosing a file elsewhere

Wherever Bragnan asks for a file or a folder (the picture of a page, a cell of a table, the folder to move something to…), the same explorer opens in a window. Go to the file and double-click it, or select it
and press **Choose**. What cannot be chosen there is pale. **Upload** sends one from your computer into the folder that is open, and selects it.

What is only read, such as a bank statement, contacts, a table or a photo for your profile, has two ways:

- **From this computer**: it is sent as it is, and not kept in Files.
- **From your files**: one that is in Bragnan already. It stays where it is.

The passwords of another application, the key of a bank and the configuration of a VPN are only taken from your device: do not keep them in Files.

## Ask your assistant to tidy

"Put the invoices of my Documents folder in a folder for each year", "rename this file after what it says", "what is in Trips?": your
assistant looks in your folders, makes new ones, and renames, moves and copies files and folders, several at once. When a name is already there, it asks
you what to do. It also asks before it puts something in another space, whose people would see it. What it replaces goes to the trash.

## Files put away by themselves

In your own space, two folders fill by themselves:

- **Made by Bragnan**: the documents, pictures and other files it makes for you.
- **Sent in conversations**: what you attach to your messages.

They are made the first time they are needed, in your language. You can rename them or move them: Bragnan still finds them. What you
put in Files yourself stays where you put it, and nothing is put away in the spaces you share.

Something more precise always comes first:

1. **your sorting rules** (Files → Sorting): by name, type or origin;
2. **the folders you choose**: when you move the files Bragnan makes to the same folder more than once, it puts the next ones there.

To turn it off, or to put away the files that were there before: **Files → Sorting**. It is also in **My Bragnan → Assistant**, you
can ask Bragnan, or, in a terminal, `bragnan settings set sort-files false`.

## Deleting a file

A file you delete goes to the trash, where you can restore it. A conversation where it is still shows it. Bragnan can put files and folders in
the trash when you ask; only you empty it.

When you delete it for good, or empty the trash, Bragnan first says where it is used: in how many of your conversations, rows of your
tables, and robots. **See where** lists them, and a click opens the one you choose without deleting anything. Afterwards, the
conversation keeps the file's name in its place, with a badge that says the day you deleted it. That goes when you delete the request.

Why it works this way: [ADR-0228](../architecture/adr/0228-files-kept-tidy.md).
