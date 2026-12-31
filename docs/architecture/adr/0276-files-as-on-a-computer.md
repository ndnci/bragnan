# ADR-0276: Files are handled as on a computer

- Status: accepted
- Date: 2026-12-30
- Completes: ADR-0228 (files kept tidy), ADR-0275 (the right-click menu)

## Context

**Files** was a list with buttons at the end of each line. Moving ten files was ten windows, nothing could be copied, and none of what people do without thinking on
Windows or a Mac worked: choosing several, dragging into a folder, Ctrl+C, Ctrl+X and Ctrl+V, F2, the right button.

The server handled one file at a time. Doing ten of them from the browser, one request after the other, stops in the middle when one is refused, and leaves
people to find out which ones went.

## Decision

- **One explorer** (`apps/web/src/components/explorer/`): places, favorites and the tree of folders at the start, the path above, the files in icons, a list or details, and a line that counts them.
  Every screen that shows a folder uses it.
- **It chooses first and acts next.** A click chooses, a double-click opens; with a finger, a press opens and a long press chooses. The bar, the right-click and the keyboard all
  act on what is chosen, with the same functions.
- **One request for several files and folders**: `POST /files/arrange` moves, copies, puts in the trash, takes out of it or deletes for good. All of it is done or none of it, except a
  copy, whose bytes are written file after file: what could not be copied is named in the answer. At most `filesAtOnce` at a time (`contracts/limits.json`), what is in the folders included.
- **A name that is already there is asked about**: the server changes nothing and says which names. People keep both, replace, or skip. What is replaced goes to the
  trash: no choice in this window loses a file.
- **Copying is a real copy**, not a link to the first: it counts in the storage of the space it goes to. Moving to another space copies there, then puts the first in the trash.
  A folder never goes into itself.
- **Folders can be favorites**, one choice per person, as files can.
- **How files are shown is kept on the device** (`bragnan.files.look`), not with the account: a large screen and a phone do not want the same.
- **Hidden files are shown** unless somebody turns them off, and the explorer always says how many it is not showing. Bragnan imports folders of servers, where such files matter.
- **It follows what others do**: a file or a folder that changes says so to its space (ADR-0189), and every explorer open on it is read again.
- **The assistant tidies with the same request** (`look_in_folder`, `arrange_files`): it makes folders, renames, moves, copies and restores without asking, since each can be undone, and
  what is replaced goes to the trash. To another space, the call names the space: the people there see what arrives, so the person answers first.
- **The same explorer is a widget of a page** (ADR-0260), open on a folder one chooses, or on the last one: which one is kept on the device, by widget. Another widget is a
  shortcut to one file or one folder. Both are read with the rights of who looks: what is gone, or not theirs, is said to be no longer there.
- **The rules without a screen are apart** (`logic.ts`): order, ranges, where an arrow goes.

## Consequences

- The clipboard is the one of the page: Ctrl+C on files does not put them in the clipboard of the computer, which a web page cannot fill with files. Files copied on the computer are uploaded by dropping
  them.
- Drives of others (ADR-0072) keep their own screens: they are in the side of the explorer, and open there.
- On the phone, the widget shows the first things of a folder and goes into those it holds; the whole folder opens in Files.
- The phone app has the same favorites and the same recent files; it keeps its sheets, without dragging.
