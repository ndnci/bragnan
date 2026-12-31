<script setup>
import { withBase } from "vitepress";
</script>

# Pages

The home screen of Bragnan is a conversation. On its other side, you arrange pages of your own: what you want to see together, always up
to date.

<img :src="withBase('/screenshots/pages-light.png')" alt="A page with a clock, the weather, the day, a month, tasks and a countdown">

## Turn Bragnan over

Press the button with the squares at the top of the screen, beside the search, or **Alt+P**. The same button brings Bragnan back, where you
left it.

You see every page at once, each with a small picture of what is on it. From seven pages on, a search finds one by its name or by what it
holds.

<img :src="withBase('/screenshots/all-pages-light.png')" alt="Every page as a card with a small picture of it">

## Make a page

Press **New page**, and choose what it begins with:

- **Empty**: you put everything on it yourself.
- **My day**: a box to ask Bragnan something, your calendar, your tasks, what waits for you and the time.
- **At work**: your tasks, a note, what waits for you and your automations.

Give it a name, a symbol and a colour if you like.

## Open a page first

A page can take the place of the home screen when you come to Bragnan. In the list of your pages, open the menu of its card, then press
**Open this page first**. The phone app opens on it too.

The home screen stays one press away, with the same button at the top or **Alt+P**. To have it first again, press **Open the home screen first**
in the same menu, or choose it in **My Bragnan**, **Home screen**, under **What opens first**. If you delete the page, the home screen comes
back by itself.

## Put something on it

**Add a widget** shows what a page can hold:

| Widget | What it shows |
|---|---|
| Note | A text you write |
| Table | One of [your tables](tables.md), or one of its views, a chart for instance |
| App | The screen of an app you installed |
| Calendar | Today and the days after |
| Tasks | What you have to do, the closest day first |
| Waiting for you | What Bragnan asks you, and what you have not read |
| Automations | Those that are on, and when each one starts |
| Clock | The time here, or in another city |
| Ask Bragnan | The message box of the home screen, with your files and the [commands](commands.md), and the answer under your eyes |
| Last requests | What you asked last, to open it again |
| Recent files | The files added or changed last |
| Files and folders | [The explorer of your files](files.md), open on the folder you choose, or on the one you left last |
| Shortcut to a file | One file or one folder: a click opens it |
| Unread email | Who wrote to you and about what, from each of your inboxes |
| Reminders | The next ones, and when they come |
| Birthdays | Those of the people Bragnan knows |
| Goals | What Bragnan keeps working on for you |
| Month | A small calendar, with a dot under the days that hold something |
| Weather | Now and the days to come, in the city you choose |
| Shortcuts | The sites you open often |
| Countdown | The days left until a day that counts |
| Timer | Counts down the minutes you choose |
| Picture | One of your files, or one you bring |
| Spending | What the models cost this month, and how close your limits are |
| Health | Steps, sleep, heart and weight, when [a phone sends them](health-data.md) |
| Accounts | What is on your bank accounts, once a bank is connected |

What is off on your Bragnan is not in the list. Unread email reads your inboxes without marking anything as read.

**An answer of Bragnan** is pinned from under it: open the arrow beside **Copy**, then **Pin on a page**. You can pin the whole answer, or
one of its views only. It stays as it was, even if you delete the request; what it reads by itself goes on being read as long as the
request is there.

### Ask Bragnan without leaving the page

Type, paste or drop files in it, as on the home screen. The answer is written above the box, with the questions Bragnan asks you on the way.
**Open large** shows the conversation on the home screen, and **New question** clears the widget: the conversation stays in your requests.
On the phone app, this widget takes you to the message box of the home screen.

### The weather

It comes from [Open-Meteo](https://open-meteo.com/). Your server asks for it, never your browser nor your phone: only the city you look for,
then its position, leave the server, and nothing says who asks. The free service of Open-Meteo is for uses that are not commercial: an
administrator of a company [turns the weather off](../operations/settings.md), and its widget is no longer offered.

## Arrange it

Press **Arrange**:

- Hold the title of a widget to move it, and its corner to resize it. The others make room for it.
- With the keyboard, go to a widget, then use the arrows to move it, and Shift with the arrows to resize it.
- The pencil changes what a widget shows, its title and its colour; the cross takes it away.

On a phone the widgets are one under the other, and arrows change their order. Every change is saved at once, and appears on your other devices.

## Ask Bragnan to do it

"Make me a page for the move, with the table of the boxes and a note with the address." Bragnan makes the page, adds to it and changes what
is on it. "Open my page for the move first" works too. Asked to delete a page, it shows you its name and waits for your answer.

## In a terminal

```sh
bragnan pages                                   # all of them
bragnan pages show "My day"                     # what one holds
bragnan pages add "Move" --start blank
bragnan pages put "Move" note --with "text=12 boxes left"
bragnan pages put "Move" countdown --with "day=2027-03-01"
bragnan pages put "Move" weather --with "city=Lisbon"
bragnan pages take "Move" <widget>
bragnan pages first "Move"                      # opens when you come to Bragnan
bragnan pages first                             # the home screen does again
bragnan pages delete "Move"
```

## Who sees them

Only you. A table of a shared space is shown with your own rights: if you lose access to it, its widget says so.

An administrator can turn pages off for everyone ([settings](../operations/settings.md)). They are kept, and come back with the switch.
