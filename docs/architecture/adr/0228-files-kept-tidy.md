# 0228: Files kept tidy

- Status: Accepted
- Date: 2026-12-27
- Completes: [0015](0015-files-and-storage.md) (Files), [0134](0134-learning-from-corrections.md) (what people correct teaches)

## Context
Every file the assistant makes, and every file sent to it with a message, landed at the top of Files. Rules can sort them, but nobody
writes one before the mess is there. Deleting a file for good said nothing of where it was used, and what was left of it in a
conversation depended on the place: a file sent with a message disappeared without a trace, a created picture became a sentence
without a name.

## Decision
**Two folders, used last.** What Bragnan makes goes to one, what is sent to it with a message to the other. The person's rules come
first, then what they taught by moving files, then these folders.
- A folder is known by its **role** (`folders.role`: `made`, `sent`), not by its name: it is named in the person's language when it is
  first needed, and can be renamed or moved. A folder that already has that name is taken. Put in the trash, it loses its role, and
  another is made when it is needed.
- **Only in a person's own space.** How the files of a shared space are arranged is everyone's business.
- What a person puts in Files themselves stays where they put it. The upload says that it is for a message (`for_message`).
- Rules still sort what is in these two folders: a file is there only because nothing said better.
- On by default, and each person turns it off (`sort_files`). Files that were there before move only when the person asks for it.
- The tool tells the model the name the file has in the end, and the folder.

**A warning when it matters.** The trash can be undone: it says nothing more. Deleting for good and emptying the trash say in how many
of the person's conversations, rows of tables and robots the files are used. Only what the person can see is counted, so that the number tells them nothing
of the others. A button lists these places, the latest 50 of each kind, with a link to each: the request, the row, the robot. Following
one closes the question, and nothing is deleted. The words of a private request are not shown there.

**A conversation says what it lost.** When a file is deleted for good, however it is, a trigger writes its name, its type and the day in
`run_files_gone`, for the requests it was sent with and the one that made it. It goes with the request, and only the person whose
request it is reads it. The app shows the name and the day in the place of the file, the day as a badge, in the conversation, in the
answer and in Files, in a browser and on the phone.

## Alternatives
- *Rules made for everyone at first*: a rule needs a folder, is per workspace, and would have to be told apart from the person's own.
- *Keeping the row of the file without its bytes*: every query on files would have to leave those rows out, for good.
- *The day as plain text after the name*: it was tried first, and it did not stand out enough to say that the file is no longer there.
- *Asking before the trash*: what one click undoes is not asked (AGENTS.md, rule 15).

## Consequences
- The name of a file deleted for good is kept as long as the request. Deleting the request deletes it.
- The day shown is the one it was put in the trash: that is when the person deleted it.
- A file deleted for good before this version leaves what it left before.
