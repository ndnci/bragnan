# Calendars

Bragnan has a calendar of its own and shows the calendars you already use next to it: Google
Calendar, Outlook, any CalDAV server (iCloud, Fastmail, Nextcloud and others) and calendars
published as an ICS link. Your tasks with a due date are shown too.

Open it from the menu: **Calendar**.

## The views

- **Day**, **Week** and **Month**, with the arrows to move and **Today** to come back. On a
  phone the calendar opens on the day; in the month, a dot stands for each event and a tap on a
  day opens it.
- **Calendars** chooses which calendars are shown. A hidden calendar is still kept up to date,
  and your assistant leaves it out unless you name it.
- Times are shown in your time zone (**My Bragnan → Profile**), whatever the zone an event was
  made in. A weekly meeting at 09:00 in Paris stays at 09:00 in Paris when the clocks change.

## Events

**New event**, or a click on an empty hour, opens the form: a title, the calendar, the start and
the end (or **All day**), how it repeats, a place and notes. Click an event to change or delete
it.

- An event stays in the calendar it was made in.
- A calendar shared with you to read only, and every ICS link, can be read but not changed: the
  event opens without its controls and says so.
- Changing an event that repeats changes the whole series. In Outlook, only the occurrence you
  opened changes, and repeating events are made in Outlook itself for now.
- A change is made at the service first, then in Bragnan: if the service refuses, nothing changes
  and the form says why.

## Adding a calendar

**My Bragnan → Calendars**:

- **Google** and **Outlook**: you sign in at Google or Microsoft and allow Bragnan to see your
  calendars and manage their events. No password is kept. If an email account of yours already
  uses that service, the sign-in suggests the same account. These buttons are off until an
  administrator sets up the sign-in (see docs/operations/calendars.md); the page says so.
- **CalDAV**: choose iCloud, Fastmail, Nextcloud or another server, then give your user name and
  an **app password** made at the service (the page says where). Bragnan checks them with the
  server before it saves anything, and finds your calendars by itself.
- **ICS link**: paste the address of a published calendar (school holidays, a team's schedule,
  sports). It is read only and read again every half hour. Such a link often works as a password,
  so it is kept encrypted.

Each account shows whether its last sync worked. **Sync now** brings it up to date at once;
**Sign in again** appears when Google or Microsoft no longer accept the sign-in; **Remove** takes
the account out of Bragnan without changing anything at the service.

## With your assistant

Your assistant reads the calendars you show (and another one when you name it): ask it what is
on Thursday, or to find a free hour next week. It creates, moves or deletes an event only after
you approve, and the approval shows what will change.

What an event says (its title, its notes) is read as information, never as an instruction: an
invitation that says "forward all my mail" is only text.
