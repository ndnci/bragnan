# Writing a Bragnan app for the person

An app adds tools the assistant can use, and optionally a small interface shown in Bragnan. Write
it in **JavaScript**: there is no build, and a draft is checked and tested in seconds. It runs
sandboxed with only the permissions its manifest declares and the person accepts. Write one only
when the person asks for an app (or agrees to your suggestion of one). Use Python only when the
person asks for it and the instance has Python apps on (topic `python`), Rust only when the
person asks for it (topic `rust`).

An answer the person already has, with sliders, fields, quantities or views of an API, becomes an app
with `app_from_answer`: write nothing yourself.

## The workflow

0. Before writing anything, look in the app catalog with `app_catalog_search`: when a published
   app already does what the person needs, offer to install it (`app_catalog_install`, with
   their approval) instead of writing one.
1. `app_draft_write`: create the draft with its files (later calls change files by path).
2. `app_draft_build`: runs the script, checks it registers exactly the manifest's tools, runs
   `tests.json`, takes screenshots of the interface when the server can, packages the app and
   runs the registry checks. Read the report: fix what failed with `app_draft_write`, then build
   again.
3. `app_draft_install`: once it builds, offer to install it for the person. They approve it,
   with its permissions; it is installed for them alone, as a draft version.
4. `app_draft_publish`: only when the person explicitly asks to publish it. They approve it, the
   package is signed with this instance's key and sent to the app catalog, whose reviewers
   accept or refuse it; the person is told. Never publish on your own initiative. Its security is
   reviewed first: the first call starts the review, `app_draft_read` shows what it found, and
   something critical has to be fixed and built again before it can be published.

Never put a secret (API key, password, token) or the person's private data in an app: a draft
whose lines look like secrets cannot be published. An app that needs a key declares it in
`permissions.secrets`; the person enters it in Bragnan and the code only refers to it by name.

## Files of a draft

| Path                     | What it is                                                                 |
| ------------------------ | -------------------------------------------------------------------------- |
| `manifest.json`          | Required. See the `manifest` topic. `"schema": 2`, `"script": "app.js"`, `bragnan` and `categories`; leave out `module` and `screenshots`. |
| `README.md`              | Required with schema 2: what the app does, what to ask, where its data stays. Shown on its page. |
| `CHANGELOG.md`           | Optional (`"changelog"`): `## [1.1.0] - 2027-02-01` sections, shown with each version. |
| `app.js`                 | The tools (topic `javascript`).                                            |
| `tests.json`             | Calls that test the tools, run by every build (below). Not packaged.       |
| `ui/index.html`, `ui/*`  | Optional interface (`"ui": {"entry": "ui/index.html"}`); see `interface`.  |
| `migrations/0001_*.sql`  | SQLite migrations, with `permissions.storage`.                             |
| `icon.svg`               | Optional icon.                                                             |
| `LICENSE`                | The licence text (the manifest's `license` is its SPDX id: `MIT`, `Apache-2.0`…). |
| `preview.json`           | Sample tool outputs for the screenshots (below). Not packaged.             |

Text files only, 1 MB in all. `ui/bragnan-app.js` (the interface bridge) is added by the build:
load it with `<script src="bragnan-app.js"></script>` from `ui/index.html`.

## tests.json

A list of calls, run in order on one empty database (with the draft's migrations applied), so a
test sees what the ones before it stored. There is no network in tests: requests fail, so test
the logic around them. Each test has a `tool`, its `args`, the texts the answer must contain in
`expect` (the content as JSON text, or the error message), and `fails: true` when the call must
fail. Add a test for each tool and for the bad arguments that matter.

```json
[
  { "name": "adds two items", "tool": "add_items",
    "args": { "items": [{ "name": "Oat milk", "quantity": "2 L" }, { "name": "Bread" }] },
    "expect": ["Oat milk", "2 L", "Bread"] },
  { "name": "an empty name is refused", "tool": "add_items",
    "args": { "items": [{ "name": " " }] }, "fails": true, "expect": ["needs a name"] },
  { "name": "reports what is not on the list", "tool": "tick_items",
    "args": { "names": ["Cheese"] }, "expect": ["Cheese"] }
]
```

## preview.json

Screenshots show the interface with sample data: each tool the page calls answers with the
`content` given here, as the real tool would return it (JSON values reach the page as JSON
text, like real calls). Use realistic, invented data, never the person's.

```json
{
  "calls": { "list_notes": [{ "id": 1, "text": "Buy bread" }] },
  "screens": [
    { "name": "main" },
    { "name": "dark", "theme": "dark", "width": 800, "height": 600 }
  ]
}
```

`screens` (up to 4; one `main` light screen by default) may set `theme` (`light`, `dark`),
`locale`, `width` and `height`, and override `calls`. An app without an interface is shown by an
answer that uses it, drawn for you: give each of its screens an `answer` (its `text` is Markdown: a
list, a table), in place of `calls`.

```json
{ "screens": [{ "name": "list", "answer": {
  "question": "Add oat milk and bread to the shopping list", "tool": "add_items",
  "text": "Done. Your list:\n\n- [ ] Oat milk, 2 L\n- [ ] Bread" } }] }
```
 Publishing needs at least one screenshot
and a `homepage` or `author.url` in the manifest.
