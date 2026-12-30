# Messages that never mix

An assistant that watches several things for you can bury you in one long stream: answers to
your job applications, a "back in stock" alert and the reminder to call the bank, one after the
other in the same chat, with nothing to say where each comes from or whether you have read it.
Bragnan keeps them apart.

## One subject per source

Everything Bragnan sends you belongs to a **subject**:
- each automation is its own subject, named after it ("Job applications", "Steam Deck back in
  stock");
- everything else goes to a theme: *Waiting for you* (approvals), *Reminders*, *Tasks*,
  *People*, *Files*, *Apps*, *Administration* and *Other*.

The inbox (the bell at the top right, or the Inbox tab on the phone) lists your subjects with
their unread count and latest message, the most recent first. Open one to read its messages,
mark them read, or open its automation. **Mark all read** clears everything at once.
What Bragnan writes there has its titles, its lists and its links, as in an answer, and in your chat apps too.

## How each subject reaches you

Open a subject and choose:
- **At once**: each message arrives as it comes, on your phone and chats too.
- **Daily digest**: one message a day at the hour you pick, with everything new, instead of one
  per event. Good for automations that find something several times a day.
- **Silent**: kept in the inbox only, no notification anywhere.

Your quiet hours (Your account → Notifications) still apply: nothing wakes you at night, and a
digest due during quiet hours arrives when they end.

A notification is read by itself once you answered it, or opened what it is about, wherever you did it:
in the app, on the phone, in the terminal or by asking your assistant. One that waits for your decision
stays unread until you decide. To read them all yourself, turn off **Mark them as read by themselves**
in My Bragnan → Notifications.

## What waits for you is said again

Some things stop until you decide: an approval, a request at its limit, a change Bragnan proposes. While you have not
answered, it tells you again, on your phone, by email and in your chats, as you chose for notifications: after 1 hour, 4 hours,
1 day and 3 days, then no more.

- Several things that wait make **one message**, even when they were asked an hour apart. Nothing goes during your quiet hours: it arrives when
  they end.
- When an **automation** waits, the message gives its name and what it stopped before. The link opens the request, where you answer. To
  be asked once and not at every run, choose **Allow at every run** on the card, or **Allow in all my automations**.
- Answering ends it, wherever you do it. Opening the notification does not: it still waits.
- In the inbox, **Stop reminding me** ends it for one thing. **Mark all read** ends it for all.
- In **My Bragnan → Notifications**, choose when the first one goes (15 minutes to 4 hours), how many there are (1 to 4), or turn
  them off. You can also ask Bragnan: "remind me sooner of what waits for me".
- A subject that is silent or in a daily digest has none.

Why it works this way: [ADR-0224](../architecture/adr/0224-reminders-of-what-waits.md) and
[ADR-0268](../architecture/adr/0268-what-an-automation-asks.md).

## On your phone and in your chats

Linking a chat app, and what each one can do: [Chat apps](chat-apps.md).

- **Phone app**: tapping a notification opens its subject. The notification itself only says that
  something is waiting; what it is stays on your instance.
- **Telegram**: when the bot has topics turned on, each subject gets its own topic in your chat
  with the bot, so job applications and alerts live in separate threads. Otherwise each message
  starts with its subject's name in bold.
- **WhatsApp**: messages of the same subject arrive together in one message, under the subject's
  name.

## Reminders and alerts

- **Reminders**: say it to Bragnan ("remind me Thursday at 9 to call the bank", "remind me every
  weekday at 8 to take my pills"), or use the alarm button in the inbox. Once, every day, every
  weekday, every week or every month. Coming reminders are listed under *Reminders*, where you can
  cancel them.
- **Alerts**: ask Bragnan to watch something for you ("tell me as soon as the Steam Deck is back
  in stock"). It writes a small program that checks by itself and asks you to approve it first
  ([automations that run a program](../architecture/adr/0066-automation-programs.md)). Its
  findings arrive under their own subject, marked as an alert.

## The morning brief

In **My Bragnan → Morning brief**, choose a time, the days and what Bragnan looks at: your calendar, your tasks,
your reminders, your email, and what you have not read in Bragnan. Add one thing more in your own words if you
like, such as the weather in your city. At that time it reads all of it and tells you, in a few lines, what
matters today.

- It is off until you turn it on. The first visit shows it; you can also ask Bragnan ("send me a brief every
  weekday at 7:30"), or use `bragnan brief` in a terminal.
- It only reads: it changes nothing, sends nothing and answers nobody.
- It arrives like the result of any automation: in your inbox, and on your phone and in your chats when they
  are connected. During your quiet hours it waits in the inbox without a sound.
- Each brief is a request to your model, and counts in your budget.
- **Send one now** shows what it looks like. Its past ones and its pause are in **Automations** too.

An administrator can turn it off for everyone in **Administration → Features**.

Why it works this way: [ADR-0159](../architecture/adr/0159-a-morning-brief.md) and [ADR-0068](../architecture/adr/0068-subjects-reminders-and-alerts.md).
