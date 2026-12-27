# ADR-0224: What waits for a decision is said again, a few times

Status: Accepted · Date: 2026-12-27 · Completes [ADR-0068](0068-subjects-reminders-and-alerts.md), [ADR-0171](0171-asking-the-phone.md)

## Context
Bragnan can work alone for a long time, but some things need the person: an approval, a request at its limit, a change it
proposes. It said so once. A message missed on a phone left the work stopped until the person came back by chance, and the
notification could even be read without an answer: opening it marks it read.

Saying it again and again would be worse than saying it once: people turn off what nags them, and lose the first message with it.

## Decision
- **Only what waits for a decision is said again**: the kinds of notification that an answer settles (`Follow::Settled` in
  `crates/notify/src/follow.rs`). A result, a birthday or a finished task is said once.
- **A few times, later each time, then never**: 1, 4, 24 and 72 hours after the notification. The person chooses the first wait
  (15 minutes to 4 hours) and how many times (1 to 4); the others follow, within a week. The list of waits is an array of
  four: there is no way to write a longer one in the settings.
- **It ends when it is decided, not when it is read.** Every way of answering already told the inbox that the matter is settled:
  the same code stops the reminders (`notifications.settled`), even when the answer comes before the first message, and also for someone who marks their notifications as read by themselves.
  Opening the notification stops nothing. "Mark all read" stops them all: the person says that they know.
- **One message for all that waits.** What is due within 15 minutes goes together, in one message per channel, and on a device a
  reminder takes the place of the one before it.
- **Same channels, same choices.** A kind turned off for a channel is not said again there. A silent subject and one in a daily digest have no
  reminder. Someone who chose one email a day gets no other. Quiet hours put reminders off to their end, all in one message.
- **Nothing new in the inbox**: the notification is still there. It says when it is said again, with a button to stop it for this one, and to
  take that back.
- **The date of the following one is written before the message goes.** A worker that stops at the wrong moment loses one message; it
  can never send the same one in a loop (ADR-0127). A channel that fails is not tried again: the following reminder is the retry.
- **On by default**, off with one switch in My Bragnan, Notifications, or by asking the assistant. Turning it off stops those already planned.

## Consequences
- The desktop app shows a notification once: it asks for what is new, and a reminder is not. The other channels carry reminders.
- Three columns on `notifications` and three on `notification_settings`; the job that delivers notifications every minute
  looks at one more index.
- Notifications sent before this version have no reminder.
