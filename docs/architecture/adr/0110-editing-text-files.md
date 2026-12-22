# ADR-0110: Text files edited in Files

Status: Accepted · Date: 2026-12-22

## Context
Files could be uploaded, downloaded, moved and shared, but not changed: correcting a line of a note
or of an `.env` meant downloading it, opening another program and uploading the result as a new
version. The assistant could read a text file and not write one, except from its workshop, which
many instances do not have.

People asked for an editor that suits each file and stays light. Bragnan is not a development
environment, and most people who open it never edit code.

## Decision
- **Texts only.** What the server detected as text can be edited, up to 1 MB (`MAX_EDIT_BYTES`), by
  whoever may write in its workspace. Pictures, films, PDF and office documents cannot. A file that
  is not UTF-8 is not opened for editing: saving it would damage it. Line ends and a byte order mark
  are given back as they were.
- **A save is a version.** There is no second way to write a file: the editor uploads a new version
  (ADR-0015), so quotas, scans, rights and the way back are the ones there were.
- **Nobody covers someone else's work without knowing.** An upload can say which version it was
  written from (`base`). When the file has another one by then, the server saves nothing and answers
  409 with the code `changed`, checked under a lock on the file. The person then takes the new
  version or saves theirs over it; both stay in the versions.
- **The editor adapts to the file** (`packages/client/src/edit.ts`): text; Markdown, with its result
  on the side; code, with colours, numbered lines and an indentation that follows the file's own.
  Name first, then type.
- **No editor library.** The field is the browser's own `textarea`, transparent, over the same text
  in colours by `lowlight`, which answers already use, loaded with the first file that has colours.
  Undo, search, spell checking, dictation, phone keyboards and screen readers work as in any field.
  CodeMirror and Monaco do much more, for a few hundred kilobytes to several megabytes, and replace
  all of this with their own. What is missing (folding, completion, several cursors) belongs to an
  editor on a computer.
- **Nothing typed is lost.** What is not saved stays in the tab until it is, through a reload or
  another screen, and signing out forgets it.
- **The assistant can do it too**, with `write_file`: a new file, the whole text of one, or passages
  replaced, each found exactly once. It changes the version it has just read, never a later one. A
  file with a live share link is refused: whoever holds the link would read what is written there,
  and a web page could have asked for it.
- **The phone** edits the plain text, with the same rules.

## Consequences
- An edit costs the size of the whole file in storage, as every version does. At 1 MB at most, the
  quota and the retention of versions are enough.
- Files on connected drives (ADR-0072) are not edited in place: they are copied to Files first.
- Two people do not write in one file at the same time; the second one to save is told.
- Past about 60,000 characters the colours are left out, so that typing stays immediate.
