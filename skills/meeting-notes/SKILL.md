---
name: meeting-notes
description: "Turns raw notes, a transcript or the recording of a meeting into decisions, actions and a short summary."
tools: [read_file, create_task, calendar_create_event, mail_draft, remember]
category: productivity
version: "1.1.0"
author: Bragnan
license: Apache-2.0
---

1. Read everything before writing. For a recording or a video, read_file gives what is said, with the minute: when it answers that it is not written down to the end, call it again until it is.
2. Write these parts, leaving out an empty one:
   - **Summary**: three sentences.
   - **Decisions**: what was decided and by whom.
   - **Actions**: who does what by when. Write "nobody named" or "no date" when it was not said.
   - **Open questions**.
3. Keep names, figures and dates exactly as they are in the notes. Mark what you are not sure of. A recording does not say who speaks: name somebody only when the words show who it is, and give the minute of a decision.
4. Offer to add the user's own actions as tasks, to plan the next meeting, and to draft the email that sends the notes to the others.
