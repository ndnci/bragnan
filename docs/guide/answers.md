# Answers you can see and use

<script setup>
import { withBase } from "vitepress";
</script>

Your assistant chooses how to show what it says: a chart for a year of spending, cards for three hotels,
a map for a route, two buttons for a question. You can also ask: "as a chart", "in a table", "make it a
quiz".

## What an answer can show

### Numbers

| | |
| --- | --- |
| **Chart** | Lines, bars, areas, a pie, points, a radar, a heat map or a funnel. One button shows its numbers as a table |
| **Table** | Rows to sort by a press on a title, to search, and to save as a file for a spreadsheet |
| **Key figures** | A number, its change and its small curve |
| **Progress** | Bars, rings or gauges |

### Things to follow

| | |
| --- | --- |
| **Steps** | What is done, where you are, what is left |
| **Timeline** | What happens, in order |
| **Calendar** | A month and its events |
| **Columns of cards** | To do, doing, done |
| **Checklist** | Boxes you tick yourself |

### Things to compare and explore

| | |
| --- | --- |
| **Cards** | Things to choose, buy or compare: a small or a large picture, buttons, and how many of each with **- 2 +** |
| **Document** | A page to keep (an invoice, a quote, a list) that follows what you change, to print or save as PDF |
| **For and against** | Two lists |
| **Facts** | What is known of one thing, a line each |
| **Tabs** | Several versions, one at a time |
| **Folded details** | Opened when you want them |
| **Note** | One thing not to miss |
| **Tree** | What is inside what |

### Pictures

| | |
| --- | --- |
| **Diagram** | Boxes and arrows: a process, a decision, a system |
| **Map** | Places on the world, or countries coloured by a value |
| **Gallery** | Pictures of your Files, larger with a press; a video plays there |
| **Video or sound** | One of YouTube, Vimeo, Dailymotion, SoundCloud or Spotify, played there [after a click](#videos-and-sounds-of-other-sites) |
| **3D scene** | A part, a robot or a simulation to turn around, bring closer and play back |
| **Colours** | A palette; a press copies a colour |
| **Changes** | What changed between two texts |
| **Sources** | Where what is said comes from |

### Things that answer

| | |
| --- | --- |
| **Values to move** | Sliders, numbers, switches and lists that change the rest of the answer at once |
| **Form** | Questions; your answers leave as your next message, or go to an API you connected |
| **Choices** | One question, with answers to press |
| **Quiz** | Questions to learn with, checked at once |
| **Advice** | One better way to go on, such as thinking longer, when it would help ([Advice](features.md#advice)) |

## While it works

You see what your assistant does as it does it, above the answer: what it thinks, a sentence that says what it looks for and why, and each action
with what came out of it. The time it has worked is written at the top. What you write meanwhile stays there too, at its place.

Once the answer is there, all of it folds under **Worked for 2 minutes**. Press it to read it again. The time you took to answer a question or to
allow something does not count.

The actions and what came out of them are in your language. What it thinks comes from the model, when its provider gives it: some models show all
of it, some a summary, some nothing. Many think in English whatever your language: such a thought is one line, **Thought about it, in another language**,
that opens with a press. It is not always right: the answer is what counts. It costs nothing more. An administrator can turn it off in
**Administration → Features → What Bragnan thinks**; what it says and does stays.

## Check before answering

Models make mistakes, above all when a request has many conditions: a menu for a month without pork, and there is ham on the second Tuesday. For such a
request, choose **Check before answering** in the **+** beside your message:

1. Bragnan writes down what your request asks for, in a few points: thirty days, no pork, two people, under 200 euros.
2. It writes its answer with these points in mind. You do not see this first answer yet.
3. It goes over it point by point, as somebody who did not write it. What does not fit is corrected, then all the points are checked again, three
   times at most.
4. You get the answer, with **Checked: 4 of 4 points respected** above it. Press it to read them.

While it works, a line above the steps says that the answer is checked before you see it: press it to read the points and follow them. When something is still not right in the end, it is said above the answer, with the reason: you never have
to guess.

It is slower, since nothing shows before the check is over, and it costs more: a request usually uses the model three times instead of once. It is made for what can be
said right or wrong. It does not know whether a fact of the world is true: for that, ask for sources or a [deep research](deep-research.md).

Bragnan proposes it by itself, under an answer to a request with many conditions. An administrator can turn it off in **Administration →
Features → Checking before it answers**. ([ADR-0237](../architecture/adr/0237-an-answer-checked-before-it-is-given.md))

## When you do not like an answer

Press the thumb down under it. Say why with a press (not what you asked, something is wrong or missing, too long, too short, hard to understand), add your own words if
you like, then choose **Answer again**, or **Answer again and check**. It becomes your next message, in the same conversation. Nothing else is kept of
it, and nobody else sees it.

## Launch a request again

You never have to write "go on" or send the same message twice. The round arrow at the top of an answer, and **Launch again** in the menu of your
message, do it:

- a request that failed, or that you stopped, **goes on** with what it had already found;
- one that was answered gets **another answer** from the beginning. The first one stays: the arrows under your message (2 of 3) go from
  one to the other. It costs as much as a new request.

For a request that failed or was stopped, the menu also has **Launch again from the beginning**. In a chat app it is `/retry`, in a terminal
`bragnan requests retry`, with `--anew` to begin again. What was already done, such as a file or a message sent, is not undone.

An administrator can turn the versions of a message off (**Features**, Changing a message): a request that was answered is then sent a second time.

## Videos and sounds of other sites

A link to YouTube, Vimeo, Dailymotion, SoundCloud or Spotify, alone on its line in an answer, has a **Play here** button. PeerTube has it
too, on the servers an administrator names in **Administration → Network and trust**.

- **Nothing is asked of the site before you press.** It then receives your internet address and the address of your Bragnan, as if you
  had opened its page. **Close the player** removes it.
- Any other link stays a link, and so does a sound or video file on another site: ask Bragnan to save it in Files to play it there.
- In a chat app, in an email and in an answer you share, it is a link.
- An administrator turns this off for everyone in **Administration → Features**.

## Previews of links

- Stay on a link with the pointer: a card shows the picture, the title and a few words of its page, and the site it really leads to.
- Several links one after another are cards, two on a line on a computer, one on a phone.

**The sites do not know that you read the answer.** Your Bragnan reads each page once, by your
[way out](ways-out.md) if you chose one for pages, and your device asks nothing of them before you press. It only reads the addresses that a search, a page or
you gave in the conversation. For any other, it reads the home page of the site alone, and the card says only which site it is.

In a chat app, in an email and in an answer you share, a link is a plain link. An administrator turns the previews off for everyone in **Administration → Features**.

## Where an answer comes from

Open the details of a request, from the button above its answer. **Sources** lists the pages it opened, then the other results of its searches, those of its
helpers included. The list comes from what was really read, not from what the answer says. On the phone, touch the steps of the request. In the
terminal: `bragnan requests sources`, or `/sources` in a conversation.

## Play with the numbers

Ask for something you can adjust: "How much would the trip cost, depending on how many we are?" The answer
comes with sliders. Move one, and its figures, tables, charts and sentences follow at once. This is
calculated on your device: nothing is sent, and no model is used. **Back to the first values** undoes
your changes.

## Turn it around, play it back

A 3D scene turns with the pointer, a finger or the arrow keys. When something moves in it, **Play** starts it, and
the slider goes to the moment you want. It never starts by itself.

Ask for a part ("a bracket for a 25 mm tube") or for something that moves ("does a ball roll further on this
slope if it is heavier?"). Simulations use the [Physics and robots kit](../operations/kits.md), which an
administrator installs. The scene is kept in your Files, where it opens the same way, like any `.glb` or `.stl`
file you put there.

A simulation is only as true as what it assumes: your assistant tells you what that is.

## Answer with a press

A form or a choice sends what you picked as your next message, in the same conversation. You see it
written like any other message. When your assistant advises one of the answers, it comes first and says
**Recommended**; when another answer is possible, **Another answer…** takes your own words. It only answers the
question: what needs your approval still asks
for it, with its own buttons.

## Data that stays up to date, buttons that send

When you have [connected an API](apis.md), an answer can show what it says **now**: "Show me the open orders of my
shop, and keep them up to date." A table, a chart, figures or cards then read the API again when you open the
answer. Under the view, you see where the data comes from and how old it is.

At the top right of such a view:

- **Read it again now** asks the API at once;
- the gear sets how long what was read is kept (opening the answer again within that time asks nothing), and
  whether the view is read again by itself while it is on screen. Your assistant sets both to begin with.

An answer can also hold buttons and forms that **send** to one of your APIs: a booking, a new contact, an order
marked as sent. You press them, never your assistant. The first time, a window says where it goes and which of your
answers leave; after that, the button works at once. Deleting is asked every time. Only what you filled in and what
the button says is sent, nothing else about you, and every sending is written in the audit log.

In both cases:

- your server makes the call: your key never reaches the page, your browser or your phone;
- a view can only read. A button only changes something when you allowed changes for that API;
- what you decided in **Permissions** counts here too: if you want to be asked before an API is read, the view waits
  for your press;
- an API that stops answering is left alone longer and longer. The view keeps showing what it read last, and says so.

## On the phone, in a chat, by email

| Where | What you get |
| --- | --- |
| Web app | Everything |
| Phone app | Everything, laid out for a small screen. A table is shared as a file with your other apps. A very detailed 3D model opens in another app |
| [Chat apps](chat-apps.md) | Charts and 3D scenes as pictures where the app shows them (Telegram, WhatsApp, Discord, Slack, Teams, Signal and others), otherwise as text; choices as buttons where the app has them, otherwise numbered; the rest in the app's own formatting |
| ntfy, Gotify, Pushover, webhooks | Notifications only, as text |
| Emails and notifications | Text |
| Read aloud | The words; of a chart or a map, only its title |

What a view reads from an API arrives in a chat or an email as it was when the answer was written. A form that sends to an
API is filled in in the app.

In a chat, sliders cannot move: you get the result for the values they start with, and you can ask for
others. Charts with Chinese, Japanese or Korean text arrive as tables.

Maps are drawn by Bragnan itself, with no map service. **Open in OpenStreetMap** opens that site, and
only when you press it.

## Share an answer

The arrow beside **Copy** has **Share by link…**. It makes a link that shows this answer, or its whole conversation, to anyone who
has it, without an account.

- **It is a copy**, made at that moment: what you ask later is not in it. Charts, tables and formulas are there; files,
  pictures and what your connected services show are replaced by their name or description.
- **It ends** after 1, 7, 30 or 90 days, or when you stop it: in the same window, or in **My Bragnan → Devices**, which lists
  the links that still work and how many times each was opened. The copy is then deleted.
- **It is shown once.** Copy it before you close the window. If you lose it, stop that link and make another.
- A private conversation is never shared.

In a terminal: `bragnan requests share`, with `--whole` for the conversation and `--days 30`; `bragnan requests links` lists them, and
`--stop` ends one. Your role must allow sharing by link, and an administrator can turn this off for everyone in
**Administration → Features**.

## How it is written

You never need this to use Bragnan. It is for those who write [skills](features.md), apps or clients.

An answer is Markdown. What it shows is a fenced block named `view:` and the name of the view, whose body
is one JSON object. A block that does not fit its description is shown as code. The complete description is
[`contracts/answer-views.json`](https://github.com/ndnci/bragnan/blob/main/contracts/answer-views.json)
([why it is so](../architecture/adr/0093-views-of-an-answer.md)).

Where a number is expected, a formula may be written instead, such as `"= price * people"`. In any text,
`{= price * people | EUR}` shows its result with a unit. The names are those of the `controls` of the same
answer. Formulas know `+ - * / % ^`, comparisons, `&&`, `||`, `test ? yes : no`, and the functions
`min max sum avg round floor ceil abs sqrt pow mod exp ln log sin cos tan if pmt` (`pmt` is the payment of a
loan: rate per period, number of periods, amount).

### `view:chart`

Lines, bars, areas, pie, scatter, radar, heatmap, funnel.

````text
```view:chart
{
  "type": "line",
  "title": "Savings",
  "labels": ["2026", "2027", "2028"],
  "series": [
    {
      "name": "With interest",
      "values": [1000, 1030, 1061]
    },
    {
      "name": "Without",
      "values": [1000, 1000, 1000]
    }
  ],
  "unit": "EUR"
}
```
````

### `view:table`

Rows people sort, search and export.

````text
```view:table
{
  "title": "Trains to Lisbon",
  "columns": [
    { "label": "Train" },
    { "label": "Leaves" },
    { "label": "Price", "type": "number", "unit": "EUR" }
  ],
  "rows": [
    ["Fast", "9:12", 34],
    ["Regional", "11:40", 19]
  ],
  "total": false
}
```
````

### `view:stats`

Key figures, each with its change and its small curve.

````text
```view:stats
{
  "items": [
    {
      "label": "Spent in December",
      "value": 412.5,
      "unit": "EUR",
      "change": -8,
      "change_unit": "%",
      "better": "down",
      "trend": [480, 455, 448, 412.5]
    }
  ]
}
```
````

### `view:progress`

Bars, rings or gauges of how far something is.

````text
```view:progress
{
  "style": "bars",
  "items": [
    { "label": "Thesis", "value": 62, "max": 100, "unit": "%" }
  ]
}
```
````

### `view:steps`

A way to follow, step by step.

````text
```view:steps
{
  "items": [
    { "title": "Book the train", "status": "done" },
    { "title": "Pay the hotel", "text": "Before Friday.", "status": "now" },
    { "title": "Pack", "status": "todo" }
  ]
}
```
````

### `view:timeline`

What happens or happened, in order.

````text
```view:timeline
{
  "items": [
    { "when": "9:12", "title": "Train leaves", "text": "Platform 4." },
    { "when": "12:24", "title": "Arrival" }
  ]
}
```
````

### `view:calendar`

A month with its events.

````text
```view:calendar
{
  "month": "2027-05",
  "events": [
    { "date": "2027-05-12", "until": "2027-05-16", "title": "Lisbon" },
    { "date": "2027-05-20", "time": "18:00", "title": "Call with Sam" }
  ]
}
```
````

### `view:board`

Cards in columns, such as to do, doing, done.

````text
```view:board
{
  "columns": [
    {
      "title": "To do",
      "items": [
        { "title": "Pay the hotel", "badge": "Friday" }
      ]
    },
    {
      "title": "Done",
      "items": [
        { "title": "Book the train" }
      ]
    }
  ]
}
```
````

### `view:checklist`

Things people tick themselves.

````text
```view:checklist
{
  "title": "To pack",
  "items": [
    { "text": "Passport", "done": true },
    { "text": "Coat" }
  ]
}
```
````

### `view:cards`

Options side by side, with their facts.

````text
```view:cards
{
  "items": [
    {
      "title": "Hotel Alfama",
      "badge": "Best value",
      "text": "Old town, quiet street.",
      "facts": [
        { "label": "Night", "value": "72 €" },
        { "label": "Walk to the station", "value": "8 min" }
      ]
    },
    {
      "title": "Hotel Baixa",
      "facts": [
        { "label": "Night", "value": "95 €" }
      ]
    }
  ]
}
```
````

With a quantity, a card has **- 2 +** at its end: the total, and every formula of the answer, follow at once.
**Send my choice** sends what you chose as your next message. `layout` is `list` (one per line, small picture), `grid`
(two per line) or `large` (the picture on top). `image` is a picture of a page the assistant read: your server
fetches it once and keeps it with the request, so your browser never calls the site. A button (`actions`) opens a page
(`url`), opens a file (`file`) or says a sentence for you (`say`).

````text
```view:cards
{
  "title": "Shopping",
  "layout": "list",
  "items": [
    { "title": "Milk", "text": "1 litre, 1.20 €", "quantity": { "name": "milk", "value": 2, "max": 12 } },
    {
      "title": "Flour",
      "text": "2 € a kilo",
      "quantity": { "name": "flour", "value": 1, "step": 0.5, "unit": "kg" },
      "actions": [{ "label": "Another brand", "say": "Suggest another brand of flour" }]
    }
  ],
  "total": { "value": "= milk * 1.2 + flour * 2", "unit": "EUR" }
}
```
````

### `view:document`

A page to keep, in Markdown. Its formulas follow the quantities and the values of the same answer.

````text
```view:document
{
  "title": "Shopping list",
  "text": "| What | How many | Price |\n| --- | ---: | ---: |\n| Milk | {= milk} | {= milk * 1.2 | EUR} |"
}
```
````

<img :src="withBase('/screenshots/document-light.png')" alt="Quantities to change, and below them the order they fill, to save as a PDF">

### `view:proscons`

For and against.

````text
```view:proscons
{
  "title": "The night train",
  "pros": ["Cheaper"],
  "cons": ["Arrives at 6:40", "No refund"]
}
```
````

### `view:facts`

What is known of one thing, name and value.

````text
```view:facts
{
  "title": "Booking",
  "items": [
    { "label": "Reference", "value": "K7Q2" },
    { "label": "Seats", "value": "12A, 12B" }
  ]
}
```
````

### `view:tabs`

Several versions of a thing, one at a time.

````text
```view:tabs
{
  "items": [
    { "title": "By train", "text": "Three hours, **34 €**." },
    { "title": "By car", "text": "Five hours, 60 €." }
  ]
}
```
````

### `view:accordion`

Details people open when they want them.

````text
```view:accordion
{
  "items": [
    {
      "title": "Why not the night train?",
      "text": "It arrives at 6:40, before the hotel opens."
    }
  ]
}
```
````

### `view:callout`

One thing not to miss.

````text
```view:callout
{
  "tone": "warning",
  "title": "Before you pay",
  "text": "The fast train is not refunded."
}
```
````

### `view:tree`

What is inside what.

````text
```view:tree
{
  "items": [
    {
      "label": "Trip",
      "items": [
        { "label": "Tickets" },
        { "label": "Hotel", "note": "to pay" }
      ]
    }
  ]
}
```
````

### `view:diagram`

Boxes and arrows: processes, decisions, systems.

````text
```view:diagram
{
  "direction": "down",
  "nodes": [
    { "id": "ask", "label": "Is it raining?", "kind": "choice" },
    { "id": "bus", "label": "Take the bus" },
    { "id": "walk", "label": "Walk" }
  ],
  "links": [
    { "from": "ask", "to": "bus", "label": "Yes" },
    { "from": "ask", "to": "walk", "label": "No" }
  ]
}
```
````

### `view:map`

Places on a map, the stops of a way, or countries coloured by value.

````text
```view:map
{
  "points": [
    {
      "lat": 38.71165,
      "lng": -9.13344,
      "label": "Castle of São Jorge",
      "text": "Opens at 9:00",
      "address": "1100-129 Lisbon, Portugal"
    },
    { "lat": 38.71045, "lng": -9.13306, "label": "Cathedral", "rating": 4.5 }
  ],
  "way": "walk"
}
```
````

The positions come from `find_places` ([the search of places](../operations/web-search.md#places)) or from the person, never from the
memory of a model. `way` (`walk`, `bike`, `car` or `transit`) makes the points, in their order, the stops of one way. Instead of
points, `countries` colours countries: `{ "code": "PT", "value": 12 }`.

The map is first a drawing, for which nobody outside is asked. **See the streets** shows a real map, to move and to zoom, and the
device remembers it. Its streets come from [OpenFreeMap](https://openfreemap.org), from data of
[OpenStreetMap](https://www.openstreetmap.org/copyright): this free service then sees the address of your connection and the area that is
shown, never your request.

Each place opens in Google Maps, Apple Maps, Waze or OpenStreetMap, and a way in those that take all its stops: they work out the streets to
follow. Between two stops, Bragnan draws a straight line, and says so of the distance.

An administrator turns maps and the search of places off in **Administration → Features → Maps and places**: a map is then a drawing.

### `view:gallery`

Pictures of the person's Files, or of pages the assistant read. `layout` is `grid` (all at a glance, when left out)
or `carousel` (one after the other). `image` is the address of a picture exactly as `web_read` or `web_search` gave it:
the server fetches it, checks that it is one, and makes it again; the browser never asks that address for
anything. Any other address shows nothing. `link` is the page it comes from.

````text
```view:gallery
{
  "layout": "carousel",
  "items": [
    { "file": "0190b5a0-0000-7000-8000-000000000001", "caption": "The station" },
    { "image": "https://example.org/tram.jpg", "caption": "Tram 28", "link": "https://example.org/lisbon" }
  ]
}
```
````

### `view:media`

A video or a sound of another site ([where it plays](#videos-and-sounds-of-other-sites)). `url` is its page: a video, a short, a track, an
album, a playlist or an episode; with a moment (`t=90`) on YouTube, it starts there. `image` is as in the gallery.

````text
```view:media
{
  "title": "How the tram climbs",
  "url": "https://www.youtube.com/watch?v=M7lc1UVf-VE&t=90",
  "text": "From 1:30, the steepest street."
}
```
````

### `view:scene`

Bodies in space, still or moving: metres, z up; `path` says where each one is at each frame. `file` names a
`.glb`, `.stl` or `.scene.json` of the person's Files instead.

````text
```view:scene
{
  "title": "A ball that drops",
  "fps": 10,
  "bodies": [
    { "shape": "plane", "size": [2, 2] },
    { "shape": "sphere", "size": [0.1], "label": "Ball",
      "path": [[0, 0, 1], [0, 0, 0.95], [0, 0, 0.8], [0, 0, 0.56], [0, 0, 0.22], [0, 0, 0.1]] }
  ]
}
```
````

### `view:colors`

A palette, each colour to copy.

````text
```view:colors
{
  "items": [
    { "color": "#5b4bbd", "label": "Accent" },
    { "color": "#1f7a60", "label": "Success" }
  ]
}
```
````

### `view:diff`

What changed between two texts.

````text
```view:diff
{ "before": "Meet at 9.\nBring a coat.", "after": "Meet at 8:40.\nBring a coat." }
```
````

### `view:sources`

Where what is said comes from.

````text
```view:sources
{
  "items": [
    {
      "title": "Timetable",
      "url": "https://trains.example.org/lisbon",
      "about": "Read today"
    }
  ]
}
```
````

### `view:controls`

Sliders and fields that change the formulas of the whole answer, live.

````text
```view:controls
{
  "inputs": [
    {
      "name": "people",
      "label": "People",
      "type": "slider",
      "value": 2,
      "min": 1,
      "max": 8,
      "step": 1
    }
  ]
}
```
````

### `view:form`

Questions whose answers are sent back to you as the next message.

````text
```view:form
{
  "title": "Your trip",
  "submit": "Send",
  "fields": [
    { "label": "When do you leave?", "type": "date", "required": true },
    {
      "label": "Seat",
      "type": "select",
      "options": ["Window", "Aisle"]
    }
  ]
}
```
````

With `actions` instead of `submit`, a form has buttons of its own. One with a `call` sends to a connected API:
`{{email}}` stands for the answer to the field named `email`. The button of a card can have a `call` too.

````text
```view:form
{
  "title": "Book a visit",
  "fields": [
    { "name": "email", "label": "Email", "type": "text", "required": true },
    { "name": "day", "label": "Day", "type": "date", "required": true }
  ],
  "actions": [
    {
      "label": "Book",
      "call": {
        "api": "visits",
        "method": "POST",
        "path": "/bookings",
        "body": { "email": "{{email}}", "date": "{{day}}" },
        "done": "Your visit is booked."
      }
    },
    { "label": "Ask a question first" }
  ]
}
```
````

### Data of an API

Most views can have a `source`: what to read of a connected API, by its name. `{{/pointer}}` is where a value is in its
answer (a [JSON pointer](https://www.rfc-editor.org/rfc/rfc6901)). `each` writes one item per entry of a list, with
pointers that start from the entry; `{{^/pointer}}` starts from the whole answer, and `{{}}` is the entry itself.
`keep` and `every` are in seconds.

````text
```view:table
{
  "source": { "api": "shop", "path": "/orders", "query": { "status": "open" }, "keep": 300, "every": 60 },
  "title": "Open orders",
  "columns": [{ "label": "Order" }, { "label": "Total", "type": "number", "unit": "EUR" }],
  "rows": { "each": "/orders", "most": 20, "give": ["No. {{/number}}", "{{/total}}"] }
}
```
````

For GraphQL, `graphql` and `variables` replace `path`, `query` and `body`.

### `view:choices`

One question with answers to press, sent back to you as the next message.

````text
```view:choices
{
  "question": "Which train?",
  "options": [
    { "label": "9:12", "about": "Fast, 34 €" },
    { "label": "11:40", "about": "Slow, 19 €" }
  ]
}
```
````

An answer that needs something from you says so in `asks`, with the fields of a [form](#viewform). Press it, and its fields open under it; your message leaves once
they are filled in. In the terminal they are asked one after the other. A chat app sends the words of the button, and the assistant then asks for the rest.

````text
```view:choices
{
  "question": "How do we go on?",
  "options": [
    { "label": "I give you my email", "asks": [{ "label": "Email address", "type": "text" }] },
    { "label": "Later" }
  ]
}
```
````

### `view:quiz`

Questions to learn with, checked at once.

````text
```view:quiz
{
  "questions": [
    {
      "question": "What is the capital of Portugal?",
      "options": ["Porto", "Lisbon"],
      "answer": 1,
      "why": "Since 1255."
    }
  ]
}
```
````

### `view:advice`

One better way to go on, last in the answer: `think`, `check`, `compare`, `research`, `goal` or `automate`. Bragnan writes it only when it would clearly help, and it is
shown only where it can be taken.

````text
```view:advice
{
  "way": "think",
  "why": "Two of the figures do not agree: I can take longer to check them."
}
```
````
