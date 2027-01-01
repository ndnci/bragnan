# ADR-0067: Avatars of people and icons of workspaces

Status: Accepted · Date: 2026-12-18

## Context
People were shown by the first letter of their name, and workspaces by their name only. People
want to show a photo, or a drawing when they prefer not to; a workspace needs a recognizable icon,
the personal workspace a name in each language, and a way to choose which workspace the app works
in. An uploaded image is untrusted: it can be an SVG with scripts, a file that is something else
behind a PNG signature, a decompression bomb, or a photo that tells where it was taken.

## Decision
- **A person shows their picture, else a drawn avatar, else their initials.** The ten drawn
  avatars (five feminine, five masculine, varied skin tones and hair colours) are SVG files of the
  web app (`apps/web/public/avatars/<id>.svg`), chosen by id; the server only stores the id and
  accepts the ids it knows. One `Avatar` component shows a person everywhere.
- **A workspace shows its picture, else a symbol, else its first letter.** The symbols are a short
  list of Tabler icons and the colours a palette of ten Mantine colours, whose light variants suit
  both themes. The server and the web app keep the same lists; a web test reads the Rust ones.
- **Uploads are re-encoded, never served as sent.** The type is sniffed from the bytes (PNG,
  JPEG, WebP; never SVG). The image is decoded in memory-safe Rust (`image`, without the formats
  nobody needs) under limits on size, dimensions and memory, on a blocking thread, two at a time.
  It is turned upright, cropped to a centred square, scaled to at most 256 pixels and encoded
  again: JPEG when opaque, PNG with transparency. Metadata and anything after the image are gone.
- **Pictures live in PostgreSQL** (`user_pictures`, `workspace_pictures`), not in the object
  store. They are small (512 KB at most after re-encoding), row security decides who reads them
  (the person and those who share a workspace with them; the members of a workspace), backups
  carry them, and storage migrations, which move file versions only, never leave them behind.
- **Served as images only**: their own type, `X-Content-Type-Options: nosniff`, a sandboxing
  Content-Security-Policy, to signed-in people allowed by row security. The address carries a
  version, so a new picture is a new address.
- **Who changes what**: only the person changes their avatar (row security and column grants);
  only the owners and administrators of a workspace rename it or change its icon, the personal
  workspace's owner included.
- **The personal workspace's name**: it is created as "Personal". While it keeps that name, the
  API says `default_name: true` and apps show the word in the reader's language; a renamed
  workspace shows its own name.
- **The open workspace is chosen per device** in the avatar's menu and kept in the browser. Files
  opens it, and new secrets go there; the server has no "current workspace". Amended on 2027-01-01: the
  menu shows the icon of the open one, which opens a list searched by `GET /api/v1/workspaces?q=`, five
  at first, so that the menu keeps its size however many there are.

## Consequences
- Adding a drawn avatar, a symbol or a colour changes both lists, and their tests say so.
- Pictures are fetched again on each page load (the API sends `no-store` to every response).
  They are small; a cache policy for them can come later.
- Other screens that should follow the open workspace (memory, tasks) can read the same choice.
