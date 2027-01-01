# ADR-0298: A widget is seen before it is added

Status: Accepted · Date: 2027-01-01 · Completes [ADR-0260](0260-pages-people-arrange.md), [ADR-0112](0112-scenes-to-play-back.md)

## Context
The window that adds a widget was one long list of about forty names, each with a sentence. People added a widget to find out what it looks like, then took it away. Some also thought that 3D needed a science kit, because one of
the kits is called "3D and CAD".

## Decision
- **Sections**, written once in `contracts/page-tiles.json` (`groups`, and `group` for each kind) and read by the web and the phone. A test refuses a kind without a section.
- **The preview is the real widget**, drawn by the component of the page, and not a picture of it: it follows the theme, the language and every later change of the widget. What it would ask the server for comes from
  made-up answers (`packages/client/src/tileSamples.ts`) put in a store of queries of its own, which never reaches the network and can change nothing. A test asks for an example of each kind.
- **A few are drawn by hand**, because the real one would run something or open a site: an app, a website, HTML, the terminal, and those that show a file (a picture, an album, a video, a 3D object).
- **With a pointer, it shows on hover**, in a card the pointer can go to, with a button for the full screen. With a finger and in the phone app, an eye on each widget opens it.
- **A symbol before the time** is a choice of the clock, the countdown and the timer (`symbol`): a name from the list of symbols of pages, or `usual` for the one of the widget. The server refuses any other.
- **A 3D object is a widget** (`scene`), with the viewer that answers and Files already have. It holds the id of a file and is read with the rights of whoever looks, so it stays out of pages on the web, as the other widgets that open
  a private file as it is. The phone app plays the scenes of Bragnan; it has no engine for `.glb` and `.stl`, which open in another app.

## Considered
- **Pictures of the widgets, made by CI**: 40 widgets in two themes and 22 languages, old at the first change.
- **The data of the person in the preview**: empty for who begins, slow, and a model or a service could be asked only because a pointer passed over.
- **A 3D engine in the phone app**: several megabytes for one widget.
