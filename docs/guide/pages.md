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

Press **New page**. The quickest is to say what you want to see on it, under **Ask Bragnan to make it**: "a page for my garden, with what to
do this week, the weather and the list of my plants". The request is written in the message box, on the web and on the phone; you read it,
change it and send it, and the assistant chooses the widgets and arranges them.

Or make it yourself, and choose what it begins with:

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
| Data | Numbers, dates, places and choices that the other widgets follow: see [below](#data-that-widgets-share) |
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
| Server | For administrators: the processor, the memory and the disk of the server, and what its checks found |
| Terminal | For administrators: a terminal of the server, once **Terminal** is on in Administration. On the phone app, a button opens it whole |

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

The name, the symbol and the colour of the page are in **Settings**, beside **Arrange**, with its data and who sees it.

On a phone the widgets are one under the other, and arrows change their order. Every change is saved at once, and appears on your other devices.

## Data that widgets share

A page for a party has a note with the shopping, a countdown and the weather. All of them depend on the same few things: how many guests, which day, which town.
Write each of these once, and every widget follows it.

Press **Settings** at the top of the page, open **Data**, then **New data**. Give it a name and say what it is:

| What it is | For example |
|---|---|
| Number | Guests, a budget, a price, with a unit; with a least and a most, it is a slider |
| Text | The name of the contact |
| Date | The day of the party |
| Choice | A menu: fish, meat, vegetables |
| Yes or no | Outside |
| Place | The town, for the weather |
| List of places | The stops of a trip, in order, each with a day and a note |

A number, a date and a yes-or-no can also **come from a formula**, such as `guests * price + 120` or `party_day - today`, or a number **from a table**: how many rows it
has, or what a column adds up to. These change by themselves and are not typed.

### Use it in a widget

- **Data**: a widget that shows the ones you choose, with a slider, a list or a calendar to change them.
- **A note, or the title of a widget**: press the name of the data under the text. `{{guests}}` is put there, and people read what it is worth.
- **The weather and a countdown**: choose **Data of the page** instead of a city or a day.
- **A table**: under **Only the rows that match**, choose a column and the data it follows. Change the data, and other rows are shown.
- **A pinned answer**: under **Data that its numbers follow**. A formula or a slider of the answer that has the same name takes its value from there, and the slider changes
  it for every widget.

Change it in one place, and every widget follows at once, on this page, on your others, and on your other devices. Ask Bragnan too: "we will be 30 at the party" changes the
number, and not one widget after the other.

### Which pages can use it

Data is on all your pages, unless you turn **On all your pages** off and choose some. When you share a page, the people who see it get only the data that this page uses. Those who may
change the page can change what it is worth; you alone rename it, change its formula or delete it. Visitors of a page on the web read it, and change nothing.

## A picture behind it

In **Settings**, at the top of the page or in the menu of its card, choose one of the photos that come with Bragnan, a picture of your files, or bring
one: PNG, JPEG or WebP. The small page beside the choices shows how it will be.

- **How it is placed**: it fills the page, is seen whole, or is repeated.
- **How much it fades**: the more it fades, the calmer the page. The widgets and the name of the page keep a surface of their own, so they are read over any picture,
  in light and in dark.
- **Blurred**: for a photo with many details.

The photos that come with Bragnan are in the public domain: [who took them, and where they come from](https://github.com/ndnci/bragnan/blob/main/apps/web/public/backgrounds/README.md).

Of a picture of yours, Bragnan keeps a light copy with the page. Those who see the page see the picture, on the web too, and never get the file. If the file is deleted, the page has its
colour again and says why; put the file back from the trash, and the picture is back.

## Ask Bragnan to do it

"We will be 30 at the party" changes the number of guests wherever it is shown. "Make me a page for the move, with the table of the boxes and a note with the address." Bragnan makes the page, adds to it and changes what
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
bragnan pages data                              # what the widgets share, with what each is worth
bragnan pages set Guests 30 --kind number --min 10 --max 60
bragnan pages set Total --kind number --unit EUR --formula "guests * 18 + 120"
bragnan pages set Guests 32                     # every widget that uses it follows
bragnan pages put "Party" values --with data=guests,total
bragnan pages put "Party" countdown --with data=party_day
bragnan pages forget Guests
bragnan pages first "Move"                      # opens when you come to Bragnan
bragnan pages first                             # the home screen does again
bragnan pages picture "Move" "new house.jpg" --veil strong --blur on
bragnan pages picture "Move" --ready sea         # a photo that comes with Bragnan
bragnan pages picture "Move" none               # its colour again
bragnan pages delete "Move"
bragnan pages share "Move"                      # who sees it, and who it can be shared with
bragnan pages share "Move" Nora --change
bragnan pages share "Move" Nora --stop
bragnan pages web "Move" --password --until 2027-07-14
bragnan pages web                               # those on the web
bragnan pages web "Move" --domain trip.example.org  # at a domain kept for pages
bragnan pages web "Move" --stop
```

## Share a page with people

Only you see a page, until you share it. Press **Share** at its top, choose a person or a whole [shared space](profile-and-spaces.md), and what they can do:

- **See**: they look at the page and use its widgets.
- **Change**: they also add, move and remove widgets.

The people you can choose are those of your shared spaces: invite somebody to one first if they are not in the list. The page appears beside
their own, with your name.

A widget such as "Tasks" or "Unread email" shows each person **their own**, never yours. A table, an app or a picture shows to those who may open it:
sharing a page does not share the table. What you write on the page, in a note or a pinned answer, is read by everyone.

You alone share the page, put it on the web and delete it. The others take it off their list from its menu.

## Put a page on the web

An administrator turns this on first, in **Administration → Features**: **Pages on the web**. Then, in **Share**, open **On the web**. The page gets an
address, with a QR code, that anyone opens without an account.

Before you publish, the window says what visitors will see and what stays out. Notes, pinned answers, tables, pictures, the weather, shortcuts, clocks,
countdowns and timers are shown, and so is the picture behind the page. What is yours alone, such as your tasks, your emails, your calendar or your spending, never is, and neither is the box to
ask Bragnan.

You choose:

- **Follow my changes**: visitors see each change soon after you make it, new rows of a table included. Off, they see the page as it was, until you press
  **Show the new version**.
- **Ask for a password**: give it to your visitors with the address.
- **Last day on the web**: the address opens nothing after it. Without a day, the page stays.
- **Let search engines list it**: off, they are told not to.
- **Address**: the page opens on the domain of Bragnan, or on a domain of its own, such as `trip.example.org`, when an administrator
  [keeps one for a page](../operations/domains.md#a-domain-for-one-page). One page for each domain; one that another page has is shown as taken.

Take it off at any time, in the same window or in **My Bragnan → Devices**, where all your pages on the web are listed. Its address then opens nothing.

## What administrators decide

An administrator can turn pages off for everyone, or pages on the web alone ([settings](../operations/settings.md)). Those people made are kept, and come
back with the switch.
