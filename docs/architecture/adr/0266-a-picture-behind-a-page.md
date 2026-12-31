# ADR-0266: A picture behind a page

- Status: Accepted (2026-12-30)
- Completes: ADR-0260 (pages people arrange), ADR-0270 (pages shown to others)
- Uses: ADR-0067 (pictures of people and spaces), ADR-0111 (everything everywhere), ADR-0258 (colours)

## Context

A page had a name, a symbol and a colour. People asked for a picture behind it, from Files, from their device, or ready to use. A page can be shared and be on the web, and a file
cannot be read by everyone who sees the page. A photo is also heavy, busy, and dark or bright where words are.

## Decision

- **A light copy is kept with the page**, in the database (`page_pictures`): at most 1920 pixels wide and high and 1.5 MB, encoded again by the code that makes the
  pictures of people. PNG, JPEG and WebP only, read from their bytes. Nothing else of the file is in it, such as where a photo was taken.
- **Whoever sees the page sees the picture, and does not get the file.** The database decides it with the same function as the page (`app_page_access`). Somebody who may
  change the page may choose one of *their* files: the rights of the one who chooses count, never those of the owner.
- **The file still decides.** In the trash or found dangerous, the picture is not shown any more, on the web either; the page has its colour and says why to who may
  change it. It comes back with the file. Deleted for good, the copy is emptied. A new version of the file does not change the page: it is chosen again.
- **The copy of a page on the web keeps the picture it was made with**, as it keeps its words: an earlier picture stays as long as that copy shows it, and is deleted
  after. The window says that the picture will be seen, before the page is put there. Visitors get its address signed for five minutes.
- **Words are never on the picture alone.** Widgets have their surface, and so has what is around them (the name of the page, its buttons, its notes). The veil of the
  colour of the theme is there for calm, not to make words readable: no veil does that for every picture in light and in dark.
- **Photos come with Bragnan**, for who has none at hand: `contracts/backgrounds.json` lists them and `apps/web/public/backgrounds/` holds them, whole and small, with
  who took each and where it comes from. Only photos dedicated to the public domain (CC0), so that a page on the web shows them without naming anyone. A page keeps the
  *name* of the photo: the web app serves it to anyone, as it serves its logo, on the domain of a page too. The phone app has the small ones, and asks the instance for the
  whole one. A name is never taken off the list, or pages would lose their picture.
- **It stays where it is while the page moves**, and is repeated or seen whole for a pattern or a drawing.
- **Everywhere**: web, phone, `bragnan pages picture`, and the assistant (`change_page`), which asks first when others see the page.

## Consequences

- Backups of a member hold the picture. One that is only there for a copy on the web is not in them, as that copy is not.
- A hundred pages with a picture are at most 150 MB of database for one person.

## Considered

- **Showing the file itself** with a signed address: those who see the page would have the file, whole, with what it carries.
- **Copying it into Files of the owner**: a file nobody made, counted in their quota, and gone from the page the day they tidy up.
- **Searching a photo service from Bragnan**: a key to ask for, a service that learns what people look for, and licences that differ from one photo to the next.
- **Drawn patterns** instead of photos: tried in the demo, and nobody liked them.
