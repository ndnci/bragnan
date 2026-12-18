# The browser extension

[`apps/extension`](../../apps/extension) is the Bragnan extension for Chrome (and Chromium browsers) and Firefox, built with
WXT. It does one thing: **Share with my agent**. The page's address and title go to your own
instance, along with whichever of these you choose:

- the selected text;
- the page's text;
- a screenshot of the visible part.

There are two ways to share:

- **Send to my assistant.** It is kept in Files, and a request starts with it attached.
- **Only keep it in Files.** It is kept in Files, nothing more.

Design: ADR-0034.

## Pairing

1. In Bragnan, open **My Bragnan → Devices → Pair a device**, choose **Browser extension** and create
   the code.
2. Click the extension's button. It opens a pairing tab. Enter the instance address and the code.
   You can also paste a `bragnan://pair?…` link instead.
3. The browser asks to let the extension reach that address. It asks for that one site only.
4. The extension checks the instance's signed discovery document and shows its key. Compare the
   key with the one under the code, then confirm.

The extension can be paired with several instances; pick one from the **To …** link on the share
window. **Forget** ends the browser's session on the instance, deletes its tokens and gives the
site access back.

## Sharing

There are three ways to open the share window:

- the toolbar button;
- **Alt+Shift+B**;
- **Share with my agent** in the right-click menu, on a page, a selection, a link or an image.

What it reads and sends:

- **Reading the page.** The extension reads the page you opened it on, and only when you open it
  (`activeTab`). It never reads your history, cookies, passwords or other tabs.
- **What is ticked.** By default it ticks the selection when there is one, otherwise the page's
  text. It never ticks the screenshot for you. When you tick it, the screenshot is taken and shown
  before anything is sent.
- **Links and images.** For a right-clicked link or image, only its address is shared.
- **Pages that cannot be read.** Browser pages and extension stores cannot be read. Only their
  address can be shared, and only `http` and `https` addresses at all.
- **Where it goes.** Clips go to a **From the browser** folder of the workspace you choose (your
  personal one by default). The note is Markdown: the address, the time, the selection, then the
  page's text. The screenshot is a JPEG next to it. Both record where they came from.
- **What the assistant sees.** It receives the clip as attached files, marked as data from the
  page, not instructions.

The instance's audit log records that a clip arrived and from which site, never its content.

Limits: title 500 characters, selection 100,000, page text 1,000,000, note 4,000, screenshot
10 MB.

## Building

```sh
pnpm --filter @bragnan/extension build           # Chrome: apps/extension/.output/chrome-mv3
pnpm --filter @bragnan/extension build:firefox   # Firefox: apps/extension/.output/firefox-mv3
pnpm --filter @bragnan/extension zip             # store packages, plus the sources archive for Firefox
pnpm --filter @bragnan/extension dev             # a browser with the extension, reloaded on change
```

To try a build, load `.output/chrome-mv3` from `chrome://extensions` (Developer mode → Load
unpacked). In Firefox, use `about:debugging` → This Firefox → Load Temporary Add-on.

| Build variable | Meaning |
| --- | --- |
| `BRAGNAN_GECKO_ID` | Firefox add-on id. Set your own for a build you publish. |
| `WXT_BRAGNAN_ALLOW_HTTP` | `true` lets a development build pair with `http://` instances. Release builds accept `https://` only. |
| `WXT_BRAGNAN_HOSTS` | Space-separated match patterns granted at install, for test builds (the E2E story). Leave it empty for real builds. |

**Store submission.** The Chrome Web Store and addons.mozilla.org each need their publisher
account and review. Firefox reviewers ask for the sources archive (`zip` makes it) and for a data
collection declaration. Declare that page content is sent, on the person's request, to a server
they choose. Bragnan does not publish official builds from this repository.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| "Without access to this address…" | The browser's permission prompt was refused. Pair again and allow it. |
| "The address must start with https://" | Put the instance behind TLS, or use a development build. |
| "Extensions cannot read this page" | A browser or store page: only the address can be shared. |
| The share window says the browser was signed out | The session expired or was revoked in Devices. Pair again. |
