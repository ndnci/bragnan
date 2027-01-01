# The count of installations

Bragnan is given away and runs on your own server, so the people who make it cannot know that anyone uses it. You can let
your installation be counted. It is asked, never assumed, and it can be turned off at any time.

## What is sent

Once a week, and within the hour after an update, this and nothing else:

```json
{ "id": "3f0c1c52-8a55-4b7e-9d43-0a4f5f0f9c11", "version": "0.10.0", "week": "2026-W52", "proof": 2718281 }
```

- **`id`** is drawn at random for this only. It is not the instance's own identifier, it is made from nothing about your
  server, and it appears nowhere else.
- **`version`** is the version of Bragnan that runs. It is sent again when it changes, under the same number: when a version has a
  security hole, the people who correct it know how many installations still run it.
- **`week`** is the week the message is for.
- **`proof`** is what a small calculation found for these three values: a few seconds of one processor, for each message. It says nothing
  about your server. It makes it expensive to invent thousands of installations, since each of them needs its own, every week.

Nothing about you, your accounts, your settings, your models or what you do. The request is an ordinary HTTPS request
without cookies. **Administration → Updates → Counted among the installations** shows exactly what your server sends, where it goes, and when it last
did.

## What is kept

The receiver keeps a fingerprint of the number (never the number itself), the version, and the first and last **day** it was
seen. It does not keep the network address the request came from. An installation that has not been seen for a while no
longer counts as active, and is then deleted.

## Who answers, and when

| How you installed | When it is asked |
|---|---|
| The installer, in a terminal | At the end of its questions; Enter means yes |
| The installer with `--yes` | It says it and counts the installation; add `--no-count` to refuse |
| A platform (Coolify, Dokploy…) or Compose | In the setup assistant, on the first visit |
| An instance from before this version | Once, on top of Administration; nothing is sent until someone answers |

Until someone has answered, nothing is sent.

## Changing your mind

In the app: **Administration → Updates → Count this installation**.

In a terminal, on your computer:

```bash
bragnan admin set install_count value=off
```

On the server: `sudo ./install.sh install --no-count`, or `BRAGNAN_INSTALL_COUNT=off` in `.env`. What is chosen in the app comes before
that.

Turning it off also draws another number, so that turning it on again later cannot be linked with what was sent before.

## Never counted

- An instance in development, test or demo mode.
- Images you build yourself: they have no address to send it to. The address is set when the published images are built
  (`BRAGNAN_DEFAULT_INSTALL_COUNT_URL`).
- An instance that a hosting service runs for you.

The reasons are in [ADR-0125](../architecture/adr/0125-install-count.md).
