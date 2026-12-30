# Pages

The home screen of Bragnan is a conversation. On its other side, you arrange pages of your own: what you want to see together, always up
to date.

## Turn Bragnan over

Press the button with the tiles at the top of the screen, beside the search, or **Alt+P**. The same button brings Bragnan back, where you
left it.

You see every page at once, each with a small picture of what is on it. From seven pages on, a search finds one by its name or by what it
holds.

## Make a page

Press **New page**, and choose what it begins with:

- **Empty**: you put everything on it yourself.
- **My day**: your calendar, your tasks, what waits for you, the time, and a field to ask Bragnan something.
- **At work**: your tasks, a note, what waits for you and your automations.

Give it a name, a symbol and a colour if you like.

## Put something on it

**Add a tile** shows what a page can hold:

| Tile | What it shows |
|---|---|
| Note | A text you write |
| Table | One of [your tables](tables.md), or one of its views, a chart for instance |
| App | The screen of an app you installed |
| Calendar | Today and the days after |
| Tasks | What you have to do, the closest day first |
| Waiting for you | What Bragnan asks you, and what you have not read |
| Automations | Those that are on, and when each one starts |
| Clock | The time here, or in another city |
| Ask Bragnan | A field to ask something; the answer opens on the home screen |

**An answer of Bragnan** is pinned from under it: open the arrow beside **Copy**, then **Pin on a page**. You can pin the whole answer, or
one of its views only. It stays as it was, even if you delete the request; what it reads by itself goes on being read as long as the
request is there.

## Arrange it

Press **Arrange**:

- Hold the title of a tile to move it, and its corner to resize it. The others make room for it.
- With the keyboard, go to a tile, then use the arrows to move it, and Shift with the arrows to resize it.
- The pencil changes what a tile shows, its title and its colour; the cross takes it away.

On a phone the tiles are one under the other, and arrows change their order. Every change is saved at once, and appears on your other devices.

## Ask Bragnan to do it

"Make me a page for the move, with the table of the boxes and a note with the address." Bragnan makes the page, adds to it and changes what
is on it. It never deletes a page: you do that from its menu, in the list.

## In a terminal

```sh
bragnan pages                                   # all of them
bragnan pages show "My day"                     # what one holds
bragnan pages add "Move" --start blank
bragnan pages put "Move" note --with "text=12 boxes left"
bragnan pages take "Move" <tile>
bragnan pages delete "Move"
```

## Who sees them

Only you. A table of a shared space is shown with your own rights: if you lose access to it, its tile says so.

An administrator can turn pages off for everyone ([settings](../operations/settings.md)). They are kept, and come back with the switch.
