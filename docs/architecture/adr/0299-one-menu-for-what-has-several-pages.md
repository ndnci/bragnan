# ADR-0299: One menu for what has several pages

Status: Accepted · Date: 2027-01-01 · Completes [ADR-0238](0238-menus-that-hold-what-is-used.md), [ADR-0260](0260-pages-people-arrange.md)

## Context
My Bragnan and Administration have a menu beside what it opens; on a phone it is a list, then what was pressed in the whole window. The settings of a page, the memory, a shared space, an app and a skill had tabs on one
line instead. On a phone that line slid sideways: what was past the edge was not seen, and nothing said that it was there. In languages whose words are long, that was most of it.

## Decision
- **Whatever has several pages has that menu**: `SideTabs` on the web (the settings of a page, the memory, a shared space, an app, a skill), `ListMenu` in the phone app (the settings of a page, a shared space).
- **On a phone it opens on the list**, unless a link or a button names a page. The way back of the browser, the button and the gesture of the phone close what is open before the window. The focus goes to the title of what was opened,
  then back to the line that was left.
- **Not menus**: choosing a value, a filter, how the same things are shown (a list or a calendar), and the tabs inside an answer, which are a part of its text. They keep their controls.
- **Guards**: a test on the web refuses `Tabs` of Mantine and tabs made by hand anywhere else; one in the phone app lists every choice side by side with the reason why it is not a menu.

Along with it, on the pages of a person:
- **Tasks and the calendar keep to some days** (`when`: `today`, `tomorrow`, `week`), counted from the day somebody looks, in their time zone. Today also has the tasks that are late, or they would be seen nowhere. Since two of them
  can show different days, a page may hold several.
- **Ask Bragnan** at the top of a page prepares a request that names it, as for a new page: the person reads it and sends it. Nothing is changed by the button.

## Considered
- **Arrows at the ends of a line that slides**: says that there is more, never what.
- **A drop-down in place of the tabs on a phone**: one more way to move about, and the names stay hidden until it is open.
- **The three tabs of a small window left as they were**: two kinds of menus again, and the next one would copy the wrong one.
