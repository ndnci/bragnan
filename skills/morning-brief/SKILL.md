---
name: morning-brief
description: "Tells the user what their day looks like: appointments, tasks due and mail that matters."
tools: [calendar_list_events, list_tasks, mail_search, list_reminders, create_automation]
category: productivity
version: "1.0.0"
author: Bragnan
license: Apache-2.0
---

1. Get the current date in the user's time zone.
2. Read today's events, the tasks due or late, today's reminders and the mail received since yesterday evening.
3. Write the brief in this order and leave out an empty part:
   - the first appointment and the time to leave or connect;
   - the rest of the day in time order, with gaps of an hour or more;
   - up to three tasks that matter today, and why;
   - mail that needs an answer today;
   - one thing to prepare for tomorrow.
4. Keep it under 150 words. Point out conflicts: two events at once, no time to travel, a task due with no free time.
5. If the user wants it every day, offer an automation at the hour they choose.

When a calendar or a mailbox is not connected, say it once and go on with the rest.
