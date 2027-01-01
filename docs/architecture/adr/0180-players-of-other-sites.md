# ADR-0180: A video or a sound of another site plays inside the answer, after a click

Status: Accepted · Date: 2026-12-26 · Amends [ADR-0093](0093-views-of-an-answer.md) · Follows [ADR-0157](0157-what-is-on-or-off.md)

> Amended by [ADR-0295](0295-sites-and-code-on-pages.md): on a page, the player is there at once; an answer keeps its click.

## Context
An answer often names a video or a track. Until now it was a link: people left the conversation to watch it. A player
in the page is what they expect, but it is also a page of someone else inside ours, and showing one tells its owner who
reads what, which answers never did.

## Decision
- **A closed list of platforms**, `contracts/media-players.json`: YouTube, Vimeo, Dailymotion, SoundCloud, Spotify, and
  PeerTube on the servers an administrator named. For each, the links it recognises and the address of its player. Only
  what a pattern accepts, an identifier, reaches that address; the model never writes the address of a frame. Any other
  link stays a link, a file of sound or video of any site included.
- **Two ways to write it**: a link alone on its line, which models write by themselves, and `view:media`, with a title, a
  word on why, and a picture that the server fetches as it does for the others.
- **Nothing is asked of the platform before a click.** A card names it and has **Play here**; the frame is made then, and is
  removed by **Close**. What the platform learns is said on the card: the address of the person and the one of this Bragnan,
  since YouTube plays for nobody who hides it. YouTube is asked on its address without cookies, Vimeo not to follow.
- **A frame that reaches nothing.** It is on another origin, sandboxed: it runs its own pages and may open a tab, no more. The
  security policy of every page (`frame-src`) names these addresses and no other. The web server asks the API for them
  (`GET /api/v1/players`), and shows none while the feature is off or while nobody answers.
- **On the phone**, the same list and the same card; the player is in a web view of its own, whose page holds only that frame and
  nothing of the session. YouTube gives its address without cookies to websites only: the phone uses the ordinary one.
- **Where there is no player**, a link: chat apps, emails, and an answer shared with someone without an account, who
  never agreed to anything.
- **`outside_media`, on by default**: nothing leaves before a click. The PeerTube servers are the setting `video_sites`, which asks
  for the password and is never proposed from a conversation: their pages show inside an answer.

## Consequences
- A platform changes its addresses when it wants to: the list is one file, and a link that no longer fits is a link again.
- Vimeo's private links, the short links of SoundCloud and paid videos stay links.
- With an extension that blocks third parties, the frame stays empty: the link is always beside it.
