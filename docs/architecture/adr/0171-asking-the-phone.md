# ADR-0171: The assistant asks the person's phone

- Status: Accepted (2026-12-25)
- Completes: ADR-0164 (a question that waits for the person), ADR-0128 (the phone app)

## Context

Some things are only on a phone: where the person is, the address book, calendars that no account shares with Bragnan. An
assistant that needs one of them asks for it in words, and the person copies it by hand from one app to the other.

The ways other apps take are to read all of it once for all, or to follow the phone in the background. Both give a server, and
the model behind it, far more than one request needs.

## Decision

### One thing at a time, and the person sends it

One tool, `my_phone`, asks for one of four things: where the phone is, one contact, the events of some days, or an event to add.
It says why in one sentence. The call waits as a question of a connected service does (ADR-0164): same table, same place in the app,
same notification, same day to answer. The phone app then:

1. shows what is asked and why, and reads nothing yet;
2. reads it when the person presses the button, and the phone asks for its own permission the first time;
3. shows all of what would be sent, and sends it only at a second press. An event to add has no second one: the person saves it
   in the window of the phone's own calendar.

Saying no lets the request go on without it. No mode of autonomy answers instead, and a yes never holds for later.

### No more than what was asked

- **A place is rounded** to about a kilometer, unless the exact one was asked for: by the app, then by the server, whatever the app sent.
- **A contact** is the one that the person picks in the phone's own list. The assistant says who it looks for, and does not search the
  address book. Its name, phone numbers, emails and addresses are sent, and nothing else that the phone knows of them.
- **Events** cover 62 days at most, with their title, time and place: no guests, no notes.
- What was answered is deleted from the question once the call was made, and stays in the steps of the request as any other result.
- Contacts and events are outside content (ADR-0039): an invitation is written by somebody else.

### Permissions of the app

The app asks for the position while it is used, for reading contacts and for reading calendars. They are written by hand in its
configuration, because what the packages add by themselves goes further: a position in the background, writing contacts,
writing calendars, reminders. The build refuses those. Adding an event opens the window of the phone, which needs no permission.

### On, with a switch

The feature `your_phone` (ADR-0157) is on: without a paired phone, or without the person's two presses, nothing happens. An
administrator can turn it off for everyone.

## What it does not do

- **Nothing while the app is closed**: no following, no place in the background, no "when I get home".
- **No answer from the web or a terminal**: they say that the phone is asked, and can say no.
- **The apps of Expo Go** have no calendar to give: the app has to be a built one.

## Considered

- **Sending the place with each message**: simple, and it would tell the model where the person is all day long.
- **Copying the address book to the instance**: the names and numbers of people who agreed to nothing. Contacts that an account shares
  are for a feature of their own.
- **A tool for each thing**: four descriptions in each request for what is one gesture.
