# ADR-0153: The browser of the assistant is chosen

- Status: accepted
- Date: 2026-12-25
- Amends: ADR-0028 (a browser in the code sandbox), ADR-0045 (images that come with their feature), ADR-0151 (a real browser)

## Context

ADR-0151 gave the assistant a complete browser with a window. It takes about 250 MB more than the one before: right for
most servers, much for one with 4 GB. Nobody could tell which browser it was, nor take another one.

## Decision

- **One list**, `contracts/browser-engines.json`, read by the server and the app; the installer's own list is compared
  with it by a test.

  | Id | Browser | For | Live view, screenshots, taking over |
  |---|---|---|---|
  | `full` | Chromium with a window | most servers | yes |
  | `light` | Chromium without a window | small servers | yes |
  | `chrome` | Google Chrome with a window | the few sites that refuse the others | yes |
  | `text` | Lightpanda | reading, on a very small server | no |

- **`auto` unless somebody chose**: `full` from 6 GB of memory, `light` under it. `text` and `chrome` are never
  recommended: the first one lacks something people expect, the second one has terms to accept.
- **One image each**, with the same driver: `BROWSER_ENGINE` in the image says what to start. Their names are the one of
  the complete browser and a suffix, at the same version. The controller is given one name, and works out the others.
- **Only the chosen one stays on the server.** The new one is brought first; the old one goes once the new one is there,
  so that a download that fails leaves a browser that works. Photographing apps needs a browser that draws: with
  `text`, the light one is kept too while apps in Rust are on.
- **Google Chrome is put together on the server.** Its terms do not let Bragnan give it away: the controller starts the
  complete browser's image, installs the package it downloads from Google over HTTPS, and keeps the result under a name
  of its own. It is made again after two weeks, for the security fixes. The script is fixed: nothing in it comes from a
  request. This container runs without gVisor, whose files do not reach the image; it runs none of the assistant's code.
  It needs 1.5 GB of memory for a few seconds, and what went wrong is said on the screen.
- **`text` says what it lacks.** Its tools answer that there is no picture, and handing the page over is refused before the
  person is asked; the assistant says that another browser can be chosen, and proposes the setting.
- **It is a setting of the instance** (`browser_engine`, ADR-0083), on the screen of the sandbox: what each one takes, what
  it lacks, and **Try it**, which starts the browser and shows what a site sees of it. The installer asks too, and its
  answer is only where the setting starts.
- **An image named otherwise stays the only one.** Whoever sets `BRAGNAN_SANDBOX_BROWSER_IMAGE` to an image of their own, or to
  one named by its content, decides what runs on the server: the app says so, and offers nothing else (ADR-0133).

## Considered

- **Obscura** as the browser that only reads: Apache-2.0, and it draws. Measured on the same eight pages, it took 552 MB
  against 193 MB for Lightpanda (298 MB since it also loads styles and frames), was slower, and what sites leave could
  not be read back (ADR-0152). Lightpanda is AGPL-3.0: it runs unchanged as a program of its own, in an image of its own
  that has its license and says where its source is.
- **Recommending Google Chrome.** On twelve sites, one more opened (3 times of 3 against none) and another one half of
  the time; the rest did the same with both. That is not worth asking everybody to accept its terms.
- **The address of a browser of one's own.** It comes after this, on its own: such a browser goes round the filter of
  the sandbox, and needs its own answer.

## Consequences

- Two more images are published for each version, for amd64 and arm64.
- What each one takes was measured, and is in the list: `docs/operations/sandbox.md` says how.
- Another browser is one line in the list, one image, one entry in `services/browser/src/engine.mjs` and its words.
