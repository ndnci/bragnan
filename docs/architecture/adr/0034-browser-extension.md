# ADR-0034: The browser extension

Status: Accepted · Date: 2026-12-10 · Amended by [ADR-0169](0169-your-own-browser.md): it can also act in the sites the
person allows one by one

## Context
The specification asks for a WXT extension for Chrome and Firefox. It has a "Share with my agent"
button that sends the page, the selection, the address or, on request, a screenshot to the paired
instance. Requirements:
- **Choice.** The person chooses the workspace and what is shared, and consents to each operation.
- **Minimal permissions.** `activeTab` and optional permissions only; no global collection of
  history or cookies.
- **Signing in to sites.** OAuth or the manual takeover of the remote browser are preferred to
  sharing a session.
- **Distribution.** A manifest, tests and packages are needed; publishing in stores needs outside
  accounts.

Phones already pair with an instance (B-013, ADR-0033): a one-time code, the signed discovery
document, rotating tokens.

## Decision

### Shared client code
`packages/client` holds the platform-free code the phone app had:
- pairing checks;
- the instance list and token storage over a key-value store;
- single-flight refresh;
- the SSE reader and the run reducer.

The phone app and the extension both use it. The extension stores instances and tokens in
`storage.local`.

### Pairing
- **Where.** Pairing happens in a tab, not the toolbar popup: the popup closes when the browser
  asks for a permission.
- **What is entered.** The person enters the address and the code, or pastes a `bragnan://pair`
  link.
- **Access.** Inside that click, the extension asks for the instance's origin, the only host
  permission it ever holds. Release builds accept `https://` origins only.
- **Checks.** Discovery is verified, pinned to the link's fingerprint when there is one. The person
  compares the key before the code is sent. The pairing answer must carry the same key and
  instance id.
- **Moved address.** A move announced by the instance is offered and needs a new origin
  permission.
- **Forget.** Forgetting logs out, deletes the tokens and removes the origin permission.

### Sharing
- **Permissions.** `activeTab`, `scripting`, `storage` and `contextMenus`, plus optional host
  permissions limited to the instance's origin. There is no `tabs`, `history`, `cookies` or
  `<all_urls>`.
- **Reading the page.** The toolbar button, its shortcut or the "Share with my agent" menu opens
  the share window. It reads the title, the address, the selection and the visible text of that
  one tab, which `activeTab` allows.
- **Choice and consent.**
  - The window shows what was read and what is ticked: the selection when there is one, else the
    page text.
  - A screenshot (`captureVisibleTab`) is only taken when the person ticks it, and is shown before
    sending.
  - Nothing is sent until the person presses **Send to my assistant** or **Only keep it in Files**.
- **Destination.** The person chooses the workspace among those they can write to.

### The instance side
`POST /api/v1/clips` takes the address, title, selection, page text, a base64 PNG or JPEG
screenshot, a note, a workspace and `ask`.
- **Checks.**
  - The address must be `http(s)` with no credentials.
  - Lengths are capped: title 500, selection 100,000, text 1,000,000 characters.
  - The screenshot must be a real image, up to 10 MB.
  - The workspace must be writable by the caller.
- **Storage.** It writes a Markdown note and the screenshot into a "From the browser" folder at the
  root of that workspace. Their provenance is `{"source": "browser_extension", "url": …}`. Quotas,
  scanning and versions apply as for any upload.
- **Request.** With `ask`, a run starts in a new topic, with the note as the message and the files
  attached. Attachments reach the model marked as data from the file, not instructions; prompt
  injection in a shared page meets the same defences as any document.
- **Audit.** `clip.receive` records the host, never the content.

### Not in this decision
- **Session sharing** (sending a site's cookies to the instance) is not offered. The specification
  prefers OAuth and the takeover of the assistant's browser (ADR-0029). Moving credentials to a
  server is the riskiest path.
- **Store publication** needs the project's Chrome Web Store and addons.mozilla.org accounts. CI
  builds the packages and the Firefox sources archive; publishing is a release decision.

## Consequences
- **Tokens at rest.** Tokens sit in the browser profile, as other extensions' do. Access tokens are
  short, refresh tokens single use, and Devices can revoke the session.
- **Pages a site forbids.** A page that forbids extensions (browser pages, stores) can only be
  shared by address.
- **Tests.** The E2E story loads the real extension in Chromium. It pairs it with a code and shares
  a selection. That test build is granted its hosts at install (`WXT_BRAGNAN_HOSTS`), because a
  permission prompt cannot be answered in automation.
