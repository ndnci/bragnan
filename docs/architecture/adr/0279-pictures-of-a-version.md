# ADR-0279: Pictures of a version

Status: Accepted · Date: 2026-12-30 · Amends [ADR-0063](0063-the-manager.md)

## Context
The notes of a version were only text, on GitHub and in Administration → Updates, for changes that are often seen before they are
read. The agents that make these changes already take pictures of every screen they touch, to check it, and throw them away.

The pictures of pull requests (ADR-0058) cannot be used as they are. They show every captured screen whose pixels
differ: on #427, three screens that had nothing to do with the change; on #417, #425 and #429, about a hundred and twenty. Red pixels say
that something moved, not what to look at.

Notes had a second problem. 22 of the last 25 pull requests wrote in the same lines of `CHANGELOG.md`, and met there.

## Decision
- **One file per pull request, `changes/<topic>.md`**: its part of the changelog. `release-prepare.sh` gathers the files, puts the
  same headings together and deletes them. Nobody edits `CHANGELOG.md` by hand.
- **Who makes the change chooses the pictures**, one to three: something new has one, something that changed has the same screen before and
  after. Both themes, in English, fictional data.
- **A mark instead of a difference of pixels**: a frame, an arrow, or the rest blurred (`scripts/release-pictures.py mark`), at places read from
  the page (`apps/web/screenshots/mark.ts`). No word in a picture: the app has 22 languages.
- **GitHub keeps them**, as attachments of an issue made for this (label `version-pictures`). They are outside of the history, like those of pull
  requests. In the text, a picture is one line of HTML, `<picture>` with both themes, that GitHub and the documentation show as it is. The scripts know
  this one form, with an address of GitHub's attachments, and no other.
- **The signed list has them apart from the text.** `release-list.sh` takes them out of the notes and writes `pictures`: the item of the notes
  each goes with, a caption, and for each file its address, SHA-256 and size. Instances older than this keep a clean text, and ignore
  the field. The assistant that translates or sums up the notes never sees them.
- **The instance serves them itself.** The server downloads one when somebody looks at it, refuses anything but a PNG with the digest of the
  list, and keeps it in the memory the app catalog already uses for its pictures (24 MB in all). Nothing is written on disk.
- **A picture never stops a version**: one that cannot be read is left out of the list with a warning, an instance leaves out one it cannot
  use, and a forgotten one is a warning on the pull request.

## Not chosen
- **Letting the page load them from GitHub.** GitHub sends the browser on to a storage server whose name is its own business and may change: installed
  versions would lose their pictures. `img-src 'self'` also keeps an answer from sending data out in the address of a picture.
- **Files of the release.** Some thirty more in a list people read to download Bragnan.
- **The `screenshots` branch or the repository.** Each clone would carry the pictures of every version.
- **Refusing a pull request without a picture.** The maintainer asked for a warning.

## Consequences
- What is uploaded is public and cannot be deleted through the API: a screen of a real instance must never be sent.
- If GitHub loses an attachment, the notes keep the caption.
- A version published before this one has pictures once the next list is signed, if they were added to its section of `CHANGELOG.md`.
