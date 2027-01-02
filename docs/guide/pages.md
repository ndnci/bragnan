<script setup>
import { withBase } from "vitepress";
</script>

# Pages

The home screen of Bragnan is a conversation. On its other side, you arrange pages of your own: what you want to see together, always up
to date.

<img :src="withBase('/screenshots/pages-light.png')" alt="A page with the weather, the day, two charts, currencies, a timeline and a countdown">

## Turn Bragnan over

Press the button with the squares at the top of the screen, beside the search, or **Alt+P**. The same button brings Bragnan back, where you
left it.

You see every page at once, each with a small picture of what is on it. From seven pages on, a search finds one by its name or by what it
holds.

<img :src="withBase('/screenshots/all-pages-light.png')" alt="Every page as a card with a small picture of it">

## Make a page

Press **New page**, and choose what it begins with. The next step gives it a name, a symbol and a colour: **Create the page** is there already.
**Add a picture** goes on to what is behind it, a free photo or one of yours; press the photo you chose again to take it off.

**Ask Bragnan** is the first choice: say what you want to see on it, such as "a page for my garden, with what to do this week, the weather and
the list of my plants". The request is written in the message box, on the web and on the phone; you read it, change it and send it, and the
assistant chooses the widgets and arranges them.

Or begin with one of these:

- **Empty**: you put everything on it yourself.
- **My day**: a box to ask Bragnan something, your calendar, your tasks of the day, the month, your reminders, what waits for you, the time, and
  the weather once you chose your city.
- **At work**: your tasks, a note, what waits for you, your automations, your last requests, your goals and a timer.
- **A trip**: the destination, the day you leave, the nights, the travellers and the budget. The weather, the map, the days left, the sums and the
  currencies follow them.
- **A budget**: a table of expenses. What is spent, what is left and two charts come from it, and change with each line you add.
- **An event**: a button for one more guest, and what to buy and what it costs follow. With a poll for the day and a list of what to prepare.
- **A project**: a table of its steps, seen in time and by state, with what is still to decide and your recent files.
- **The home**: the shopping, the month, the birthdays, the reminders, the tasks of the week and what is good to know.
- **An open-source project**: its latest version, its stars and its open issues, read on GitHub without an account. It begins with Bragnan; for
  another one, open **Settings**, then **Data**, and write its address in the place of `ndnci/bragnan`.

The last six come with examples: replace them with yours. Each page has [data](#data-that-widgets-share) of its own, so two trips never mix. A page
that needs a part of Bragnan that is off here is not offered, and the last one needs the right to connect an API.

## Open a page first

A page can take the place of the home screen when you come to Bragnan. In the list of your pages, open the menu of its card, then press
**Open this page first**. The phone app opens on it too.

The home screen stays one press away, with the same button at the top or **Alt+P**. To have it first again, press **Open the home screen first**
in the same menu, or choose it in **My Bragnan**, **Home screen**, under **What opens first**. If you delete the page, the home screen comes
back by itself.

## Put something on it

**Add a widget** shows what a page can hold, in sections: what you have, write and decide, data, files and media, time and places, web and apps,
and the server for its administrators. Rest the pointer on a widget to see it as it will be, with made-up content; **Full screen** opens the same example large, and adds
the widget from there. On a phone, press the eye of a widget.

| Widget | What it shows |
|---|---|
| Note | A text you write |
| Table | One of [your tables](tables.md), or one of its views: a chart, or cards that you move from one column to another: see [below](#cards-to-move) |
| Form | The columns you choose of one of your tables: fill them in, press the button, and the row is added: see [below](#a-form) |
| Chart | The rows of one of your tables, counted or added up, in ten kinds of charts: see [below](#a-chart) |
| Data | Numbers, dates, places and choices that the other widgets follow, and a number drawn as a gauge: see [below](#data-that-widgets-share) |
| Map | Places of your own or of your data, the way between them, and where you are: see [below](#a-map) |
| Timeline | What happens, day after day: steps you write, the days of your data, the rows of a table that has a date, or your calendar: see [below](#a-timeline) |
| Checklist | Things to do or to bring. Tick a line, add one or take it away on the page itself |
| Poll | A question with choices. Each person who sees the page votes, and everyone sees who chose what |
| Habits | What you want to do each day, or some days of a week, and the days you did it: see [below](#habits) |
| Whose turn | Who does what, each in turn: every week, every month, or once it is done: see [below](#whose-turn-it-is) |
| Buttons | One press changes data, opens another page, runs an automation or prepares a question for Bragnan |
| Album | The pictures of one of your folders, the last one first |
| On this day | Your pictures taken on this day in earlier years: see [below](#on-this-day) |
| App | The screen of an app you installed |
| Calendar | Today and the days after, or only today or tomorrow |
| Tasks | What you have to do, the closest day first: all of it, or only what is for today, for tomorrow or for the next seven days. "Today" also has what is late |
| Waiting for you | What Bragnan asks you, and what you have not read |
| Automations | Those that are on, and when each one starts |
| Morning brief | What Bragnan told you this morning, and when the next one comes: see [below](#the-morning-brief) |
| Conversation of a space | What the members of a shared space say to Bragnan together: see [below](#the-conversations-of-a-space) |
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
| Currencies | An amount in the currencies you choose, with the rates of the day |
| Shortcuts | The sites you open often |
| QR code | An address or some words, to read with a phone |
| Countdown | The days left until a day that counts |
| Timer | Counts down the minutes you choose |
| Picture | One of your files, or one you bring |
| Video or music | One of your files, or the page of a video, a song or a playlist: see [below](#a-video-or-music) |
| 3D object | A `.glb` or `.stl` model of your files, or a scene that Bragnan made, to turn around: see [below](#a-3d-object) |
| News | The last articles of the sites you choose, in one list: see [below](#news) |
| Text kept up to date | Words that Bragnan writes again as often as you say, within what you let it cost: see [below](#a-text-kept-up-to-date) |
| Connected home | The lights, the shutters, the heating and the sensors of your Home Assistant, with their buttons: see [below](#a-connected-home) |
| Website | The page of another site, inside yours: see [below](#a-site-or-your-own-code) |
| HTML | Code you write, or the code a site gives to paste: see [below](#a-site-or-your-own-code) |
| Spending | What the models cost this month, and how close your limits are |
| Health | Steps, sleep, heart and weight, when [a phone sends them](health-data.md) |
| Accounts | What is on your bank accounts, once a bank is connected |
| Server | For administrators: the processor, the memory and the disk of the server, and what its checks found |
| Terminal | For administrators: a terminal of the server, once **Terminal** is on in Administration. On the phone app, a button opens it whole |

What is off on your Bragnan is not in the list. Unread email reads your inboxes without marking anything as read.

**An answer of Bragnan** is pinned from under it: open the arrow beside **Copy**, then **Pin on a page**. You can pin the whole answer, or
one of its views only. It stays as it was, even if you delete the request; what it reads by itself goes on being read as long as the
request is there.

### Cards to move

A [view of a table](tables.md#look-at-it) whose rows are shown as **Cards**, with one column for each state for instance, looks the same on a page. Take a card to another column: its row changes in the table, and so do the charts and
the data that count it. With a finger or the keyboard, and in the phone app, press the arrows of a card and choose where it goes. Only those who may change the table can move a card.

### A form

To write down an expense, a visit or an idea without opening the table. Choose the table, then the columns to fill in and their order: a column that the table requires is always asked for.
The button says what you want, "Add" otherwise. The row is in the table at once, and the widgets that count it follow.

On a page you share, the form adds rows for those who may change this table, and tells the others that they can only read it. It stays out of [pages on the web](#put-a-page-on-the-web).

### Habits

Write what you want to do, and how often: every day, or so many days a week. The widget shows the seven days of this week for each habit. Press a day to tick it, and press it again to take it back; a day you forgot can still be ticked while it
is in this week. Beside the name, you read how many days in a row you did it, or how many weeks in a row reached their number.

On a page you share, everyone ticks their own days. **Nobody sees yours**, not even the owner of the page. To be reminded of a habit, ask Bragnan: "remind me to read every evening at nine".

### Whose turn it is

The bins, the plants, the notes of the weekly meeting: write what there is to do and who takes turns: a name, then Enter. Drag a name to change its place, or press it. Anyone can be in it, with an account or without. The turn goes to the next person after some days, weeks or months, or once
you press **Done**. Under **Whose turn it is now** and **Since**, you say where the order begins.

- **Skip**: the next person takes this turn, and the order goes on from them.
- **Swap**: somebody else takes this turn and gives theirs in exchange. The others keep theirs.
- **Undo**, under the buttons, puts everything back as it was before your press.

Those who may change the page press these buttons; the others see whose turn it is. You can also ask Bragnan: "whose turn is it to water the plants?", "Nora swaps with Elias".

#### Who takes part

- **Names**, one per line: a child, a neighbour, a team.
- **People who have an account here**: type `@` and choose them in the list, which shows those who can open the page, then those of your shared spaces. Bragnan tells them when it is their turn. Somebody whose account is closed, or who can no longer open the page, turns grey and takes no turn; if they come back, so does their place.
- **Whole groups**: everyone who can open this page, or everyone in a shared space. Whoever joins later takes part too, after the others, and whoever leaves no longer does. The turn stays with the same person. The names you wrote come first.

Everyone who can open the page sees these names. At most 50 people take part in one widget.

When your turn begins, Bragnan tells you in the morning, or at once when somebody skips or swaps and it becomes yours. The bell of the widget turns that off (**Stop telling me**) for this widget, and on again (**Tell me**). For all of them, choose where **Your turn** reaches you
in **My Bragnan → Notifications**.

### On this day

The pictures of your files that were taken today one, two or ten years ago, the last year first. When there are none for this very day, you see those of the days around it, and the widget says so.

The day comes from what the camera wrote in the picture, otherwise from the name that the phone gave it, such as `IMG_20240131_101203.jpg`. Bragnan reads it on your server, once, a minute or two after the picture arrives, and keeps nothing else of
it: not the place, for instance. A picture that says no day is not shown, and neither is a screenshot.

### A QR code

An address, the name of the Wi-Fi network, a few words: the code is drawn on your device, and nothing is sent anywhere. Whoever reads it sees what you wrote, so do not put a password in it. The words can hold
[data of the page](#data-that-widgets-share).

### A map

Add places one after the other: type a city, or an address or the name of a museum, then press **Search addresses and places** at the end of the list. Give each a day and a note if you like,
and choose how you go from one to the next. A list of places of [the data](#data-that-widgets-share) can be on the map too: change it once, and the map follows.

The map is the one of Bragnan's answers: drawn by Bragnan at first, with streets once you ask for them, and each place or the whole way opens in Google Maps, Apple Maps, Waze or OpenStreetMap.

With **Show where I am**, a button on the map asks your browser or your phone for your position, then a blue dot follows you while the page is open. Each person sees their own, on their
own device: it is not sent to Bragnan, nor to the others. A browser only gives it to a site whose address starts with `https`.

### A timeline

It puts in one order what is written in several places:

- **Steps** you write: what happens, its day, its time and a note. A step without a day comes last.
- **Dates of the data**: a date, or a list of places that have a day, of [the data](#data-that-widgets-share). Change one there, and the timeline follows.
- **Rows of a table**: choose [a table](tables.md) or one of its views, the column with the day, and the ones that say what happens. A new row comes by itself, and pressing one opens it.
- **My calendar**: your events, with those of the calendars you connected to Bragnan. On a page you share, each person sees their own, and visitors on the web see none.

Today stands out, and what is behind folds under one line that you open when you want it. **Only what is to come** leaves it out. A page you share shows the rows of a table only to
those who can see this table.

### A chart

Choose [a table](tables.md), or one of its views to count only its rows. Then say what the rows are put together by, such as a choice, a person or a date, and what is counted: how many rows there are,
or the sum, the average, the least or the most of a column of numbers. Dates are put together by day, week, month or year.

| Drawn as | Good for |
|---|---|
| Bars | Comparing amounts |
| Stacked bars | Comparing totals, and what each one is made of |
| Line, Area | How something changes with time |
| Pie, Donut | The share of each in the whole |
| Radar | The profile of several things, on the same axes |
| Funnel | What is left at each step |
| Heat map | Two columns crossed: the stronger the colour, the larger the amount |
| Cloud of points | One point for each row, between two columns of numbers |

**Split by** takes a second column: the amount of each month, for instance, with a colour for each person. Bars, lines, areas, radars and heat maps have it. Past twelve colours, the smallest are put together.

The chart is drawn in the window while you choose, and follows the table afterwards. It can show only the rows that go with [the data](#data-that-widgets-share) of the page, as the Table widget does.

### A video or music

Choose one of your files, or paste the address of a page of YouTube, Spotify, SoundCloud, Vimeo or Dailymotion, or of a PeerTube site that
[your administrator named](../operations/settings.md).

- **A file** plays from your Bragnan. On a page you share, it plays for those who may open this file.
- **A page of another site** has its player on your page at once, and plays when you press it. The site receives the address of everyone who opens your page. When an administrator turned these players off, or when the
  site has none here, the widget opens the page of the site instead.

This widget stays out of [pages on the web](#put-a-page-on-the-web).

### A 3D object

Choose a `.glb` or `.stl` model of your files, or bring one. Turn it with the pointer, a finger or the arrow keys, and bring it closer or further with the buttons under it. A scene that Bragnan
made in an answer is in your files too: when something moves in it, **Play** starts it. Nothing has to be installed on the server for this, and no
[science kit](../operations/kits.md) is needed.

On the phone app, a scene plays in the widget, and a model opens in another app of the phone. This widget stays out of [pages on the web](#put-a-page-on-the-web).

### A symbol before the time

A clock, a countdown and a timer can have a symbol before their figure: in the settings of the widget, turn on **Show a symbol**, then keep the one of the widget or choose
another, a plane for a trip for instance. It has the colour of the widget.

### A site, or your own code

**Website** shows the page of another site inside yours: a map, a form, a dashboard, a calendar. Paste its address, or the code that the site gives to show it elsewhere, often under "Share" or "Embed". Many sites refuse to be
shown inside another page: the window says so when it can tell, and the **Shortcuts** widget opens them in one click instead.

**HTML** holds code, with its styles and its scripts: a counter, a badge, a small tool you wrote or asked Bragnan to write. The window shows what it makes while you type.

Both are kept apart from your account:

- **The code sees nothing of yours.** It can read neither the rest of the page, nor your files, nor your conversations, and it keeps nothing between two visits.
- **The code is alone at first.** It loads nothing from elsewhere. When it needs a picture, a script or figures of another site, turn on **Let it reach other sites**.
- **What Bragnan adds waits for you.** You can ask Bragnan for either one. A site it chose is not opened before you press **Show this site**, and its code stays alone until you decide otherwise.
- **A site sees who visits.** It receives the address of everyone who opens your page, as when they visit it.

Both stay out of [pages on the web](#put-a-page-on-the-web).

### Buttons

Give each button a name, and choose what it does:

- **Change data**: "One more guest" adds 1 to the guests, and every widget that uses them follows.
- **Open a page**: go from the page of the trip to the page of its budget.
- **Run an automation**: at once, whatever its schedule.
- **Ask Bragnan**: the question you wrote is put in the message box. Nothing is sent before you press **Send**.

What a button does is said when you point at it. On a page you share, a button only does what the person who presses it may do.

### Ask Bragnan without leaving the page

Type, paste or drop files in it, as on the home screen. The answer is written above the box, with the questions Bragnan asks you on the way.
**Open large** shows the conversation on the home screen, and **New question** clears the widget: the conversation stays in your requests.
On the phone app, this widget takes you to the message box of the home screen.

### The morning brief

The widget keeps the last [brief](inbox-subjects.md#the-morning-brief) in sight, with its day, and says when another one comes. Without a brief yet, **Set up my morning brief** opens its settings. On a page you share, each person sees their own.

### The conversations of a space

Choose one of your [shared spaces](profile-and-spaces.md), then **All its conversations** or always the same one. Press a conversation to read it in the widget, and write in the box: everybody in the space reads your message and the answer. On the phone app, writing opens the
conversation whole.

Sharing the page does not share the space: somebody who is not in it sees only that they are not. A conversation counts as read once you open it or touch it, not because the page is open.

### News

Type the address of each site, up to 12: the home page of a newspaper or of a blog is enough, Bragnan finds its feed (RSS or Atom). Under the address, the window says which site it found, or that this one publishes nothing Bragnan can read.

- **The last article comes first**, whatever its site, with its first words. A press opens it on its site, in another tab.
- **Your server reads the sites**, at most twice an hour for each, and keeps nothing for good. They do not learn who looks at your page. Their pictures are left out for the same reason.
- **What Bragnan adds waits for you.** You can ask Bragnan for the news of some sites. It reads none of them before you look at their addresses and press **Read these sites**.

### A connected home

Your lights, sockets, shutters, locks, heating, music, scenes and sensors, on a page, if you have [Home Assistant](https://www.home-assistant.io/).

1. In **My Bragnan → APIs**, connect **Home Assistant**: its address, and a key that you make in your profile there. The key stays in your vault.
2. To command your devices from your pages, and not only see them, let this connection change things.
3. On a page, add **Connected home** and choose up to 30 devices. They keep the names they have in Home Assistant, in the order you choose them.

What you can do with it:

- **Press a light, a socket, a lock or a scene** to use it. A slider sets how bright a light is or how far a shutter is open, and two buttons set the heating.
- **Unlocking, and opening a garage, a door or a gate, asks you first**, every time. A lock that wants a code is commanded in Home Assistant.
- **Nothing happens without a press.** Bragnan never commands a device by itself from a page.
- **Only you see your home.** On a page you share, the others read that these devices are somebody else's.

The widget looks at your home every few seconds while the page is open, and not at all otherwise.

### A text kept up to date

What is on in town this week, where a project stands, what the press says of a subject: you say what to write, and Bragnan writes it again by itself. Each new text takes the place of the one before.

1. Add **Text kept up to date** and say what to write, in your own words.
2. Choose how often: every few hours, or at a time on the days you choose.
3. Choose **the most it may cost in a month**. Each text uses your models, so there is always a limit. Under the text, the widget says what this month cost so far.

The first text is written as soon as you save, and the button under the text writes another one at once. Then:

- **Bragnan does not write for nobody.** When you have not looked at the last three texts, it stops. It writes a new one when you come back to the page, and goes on from there. A text that no page shows any more is paused.
- **Once the limit of the month is spent**, it says so and waits for the next month, or for a higher limit.
- **You are not notified** of a new text: it is on your page.
- **Only you see it**, even on a page you share: the others read that it is somebody else's.
- While it writes, Bragnan has the same permissions as in your other automations, and its history is in **Automations** with theirs.

With **One of my automations**, the widget shows what an automation you already have last answered. Its schedule and its messages stay as they are.

### The weather

It comes from [Open-Meteo](https://open-meteo.com/). Your server asks for it, never your browser nor your phone: only the city you look for,
then its position, leave the server, and nothing says who asks. The free service of Open-Meteo is for uses that are not commercial: an
administrator of a company [turns the weather off](../operations/settings.md), and its widget is no longer offered.

### Currencies

Type an amount, and read it in up to 12 other currencies. Choose another currency in the widget to go the other way. The amount can be [data of the page](#data-that-widgets-share): the price of
an order from abroad, for example, in your own money.

The rates are the reference rates of the [European Central Bank](https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/), published each working day in the afternoon,
for 30 currencies. They are given for information: your bank uses its own. Your server reads them; the amounts you type stay on your Bragnan.

## Arrange it

Press **Arrange**:

- Hold the title of a widget to move it, and its corner to resize it. The others make room for it.
- With the keyboard, go to a widget, then use the arrows to move it, and Shift with the arrows to resize it.
- The pencil changes what a widget shows, its title and its colour; the cross takes it away.

The name, the symbol and the colour of the page are in **Settings**, beside **Arrange**, with its data and who sees it.

On a phone the widgets are one under the other, and arrows change their order. Every change is saved at once, and appears on your other devices.

## Go back to what a page was

You do not like a change? When the assistant changed a page, the page says so at its top for a day: **Put it back as it was** takes back
everything that this request changed, in one press.

For the rest, open **Settings** then **History**. Every change is there, by you or by the assistant, with what it did and a small picture of the
page just before it. **Go back to before** puts back the name, the looks and the widgets, with their texts. What is ticked in a list stays ticked,
and going back can be taken back in the same place. You can also say it: "put my garden page back as it was".

The last 30 changes are kept, for 90 days. The rows of a table, your tasks and the data that widgets share are not part of a page: they do not
change when you go back. Somebody you share a page with, who may change it, only sees what they changed themselves.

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

### Data from an API

A number, a text, a date, a choice or a yes-or-no can also be **read in an API**: the temperature of a room, the level of a river, the tickets sold so far. Connect the API first, in
**My Bragnan → APIs** ([how](apis.md)). Then, in **New data**, under **Where it comes from**:

1. Choose **From an API**, then which one.
2. Type the address to ask, for example `/v1/stations/12?units=metric`, and press **Try it**.
3. Choose the value you want among what the API answered.
4. Choose how often it is read again.

It is read with your key, and only while you have a page open that shows it, on your computer or your phone. The other people who see the page, and its visitors on the web, get what was read
last: they never ask the API, and do not see which one it is. **Settings → Data** says when each one was read, with **Read now**.

When the API does not answer, the last value stays, with the reason. After three failures Bragnan stops asking until you press **Read now**.

Bragnan can prepare it for you: "show the temperature of the greenhouse on my page". If you chose to be asked before it reads an API, press **Read now** once to agree to the address it wrote.

A value in a list is found by its position. If the API puts another item first, the page shows that one: choose an address that answers about one thing only when there is one.
To be told when a value changes while no page is open, make an [automation](features.md#tasks-and-automations) instead.

### Use it in a widget

- **Data**: a widget that shows the ones you choose, with a slider, a list or a calendar to change them. A number can be **drawn as a gauge**, a half ring that fills up until what it should reach: an amount you type, or
  another number of the page, such as what is spent out of the budget.
- **A note, or the title of a widget**: press the name of the data under the text. `{{guests}}` is put there, and people read what it is worth.
- **A map**: choose the place or the list of places under **Places of the data**.
- **A button**: it adds to a number, takes away from it, or sets another value.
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

Press **Ask Bragnan** at the top of a page and say what should change on it: "only keep the tasks of today", "add the weather in Porto beside the calendar". The request is written in the
message box with the name of the page: you read it, change it and send it. What the assistant changed is said at the top of the page for a day, with **Put it back as it was**.

You can also say it anywhere else. "We will be 30 at the party" changes the number of guests wherever it is shown. "Make me a page for the move, with the table of the boxes and a note with the address." Bragnan makes the page, adds to it and changes what
is on it. "Open my page for the move first" works too. Asked to delete a page, it shows you its name and waits for your answer.

## In a terminal

```sh
bragnan pages                                   # all of them
bragnan pages show "My day"                     # what one holds
bragnan pages add "Move" --start blank
bragnan pages put "Move" note --with "text=12 boxes left"
bragnan pages put "Move" countdown --with "day=2027-03-01"
bragnan pages put "Move" weather --with "city=Lisbon"
bragnan pages put "My day" tasks --with when=today  # or tomorrow, or week; agenda takes them too
bragnan pages put "Move" clock --with symbol=home
bragnan pages take "Move" <widget>
bragnan pages history "Move"                    # what it was before each change
bragnan pages back "Move"                       # as before the last one; a number goes further back
bragnan pages data                              # what the widgets share, with what each is worth
bragnan pages set Guests 30 --kind number --min 10 --max 60
bragnan pages set Total --kind number --unit EUR --formula "guests * 18 + 120"
bragnan pages set Guests 32                     # every widget that uses it follows
bragnan pages put "Party" values --with data=guests,total
bragnan pages put "Party" countdown --with data=party_day
bragnan pages put "Party" checklist --with "item=Chairs" --with "item=Bread"
bragnan pages tick "Party" <widget> Bread       # or --off, --new, --remove
bragnan pages put "Party" buttons --with "button=One more guest=data:guests+1"
bragnan pages put "Trip" timeline --with "step=2027-05-01 09:30 Train to Porto" --with "step=2027-05-02 Tower"
bragnan pages put "Work" timeline --with "table=Projects" --with "when=Deadline" --with coming=yes
bragnan pages put "Week" timeline --with calendar=yes --with coming=yes
bragnan pages put "Work" chart --with "table=Projects" --with "by=State" --with "measure=sum:Budget" --with chart=donut
bragnan pages put "Work" chart --with "table=Projects" --with "by=Deadline" --with "split=State" --with chart=stacked
bragnan pages put "Work" media --with "url=https://vimeo.com/76979871"
bragnan pages put "Work" site --with "url=https://status.example.org"
bragnan pages put "Morning" news --with feed=example.org --with feed=blog.example.com/rss
bragnan pages put "Morning" brief
bragnan pages put "Morning" space --with "space=Home"
bragnan pages put "Morning" written --with "ask=What is on in town this week" --with every=6h --with cap=1
bragnan pages put "Work" written --with "ask=Where the project stands" --with at=08:30 --with on=MO,TH --with cap=2
bragnan pages put "Work" written --with "automation=Weekly report"   # what it last answered
bragnan pages put "Evening" devices --with "device=Living room lamp" --with device=lock.front_door
bragnan pages press "Evening" <widget> "Living room lamp" off    # or 40%, 20.5 degrees, open, lock…
bragnan pages put "Work" html --with html=counter.html   # --with outside=yes lets it reach other sites
bragnan pages put "Trip" map --with "city=Porto" --with "city=Lisbon" --with way=transit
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

Before you publish, the window says what visitors will see and what stays out. Notes, pinned answers, tables, charts, pictures, maps, timelines, checklists, the weather, shortcuts, QR codes, clocks,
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

An administrator can turn pages off for everyone, pages on the web alone, the **News** widget alone, the **Text kept up to date** widget alone, or the **Website** and **HTML** widgets alone ([settings](../operations/settings.md)). Those people made are kept, and come
back with the switch.
