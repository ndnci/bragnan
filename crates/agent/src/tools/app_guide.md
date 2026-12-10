# Writing a Bragnan app for the person

An app adds tools the assistant can use, and optionally a small interface shown in Bragnan. Its
code is Rust compiled to WebAssembly; it runs sandboxed with only the permissions its manifest
declares and the person accepts. Write one only when the person asks for an app (or agrees to
your suggestion of one).

## The workflow

1. `app_draft_write`: create the draft with its files (later calls change files by path).
2. `app_draft_build`: compiles the code and runs its tests in the sandbox, takes screenshots of
   the interface, packages the app and runs the registry checks. Read the report: fix compiler
   errors and failing tests with `app_draft_write`, then build again.
3. `app_draft_install`: once it builds, offer to install it for the person. They approve it,
   with its permissions; it is installed for them alone, as a draft version.
4. `app_draft_submit`: only when the person explicitly asks to publish it. Each submission is
   approved by them, signed with their publisher key, then reviewed by the registry's
   administrators. Never submit on your own initiative.

Never put a secret (API key, password, token) or the person's private data in an app: a draft
whose lines look like secrets cannot be published. An app that needs a key declares it in
`permissions.secrets`; the person enters it in Bragnan and the code only refers to it by name.

## Files of a draft

| Path                     | What it is                                                                 |
| ------------------------ | -------------------------------------------------------------------------- |
| `manifest.json`          | Required. See the `manifest` topic. Leave out `module` and `screenshots`: the build sets them. |
| `src/lib.rs`             | The tools (required when the manifest declares tools). Unit tests go here, in `#[cfg(test)] mod tests`. |
| `src/<name>.rs`          | Other modules (`mod name;` in `lib.rs`), lower case, no folders.           |
| `ui/index.html`, `ui/*`  | Optional interface (`"ui": {"entry": "ui/index.html"}`); see `interface`.  |
| `migrations/0001_*.sql`  | SQLite migrations, with `permissions.storage`.                             |
| `icon.svg`               | Optional icon.                                                             |
| `LICENSE`                | The licence text (the manifest's `license` is its SPDX id).                |
| `preview.json`           | Sample tool outputs for the screenshots (below). Not packaged.             |

Text files only, 1 MB in all. `ui/bragnan-app.js` (the interface bridge) is added by the build:
load it with `<script src="bragnan-app.js"></script>` from `ui/index.html`.

## The Rust SDK

The crate depends on `bragnan-app`, `serde` (with `derive`) and `serde_json`, nothing else.

```rust
use bragnan_app::{Error, Output, db, export, json};
use serde::Deserialize;

#[derive(Deserialize)]
struct Args { text: String }

fn add_note(args: Args) -> Result<Output, Error> {
    let text = args.text.trim();
    if text.is_empty() {
        return Err(Error::invalid("the note is empty")); // the model may retry
    }
    db::execute("INSERT INTO notes (text) VALUES (?1)", &[json!(text)])?; // host errors → failed
    Ok(Output::text(format!("Saved: {text}"), "Note saved"))
}

export! {
    "add_note" => add_note,
}
```

- `Output::text(content, summary)` or `Output::json(value, summary)`: `content` is what the model
  reads, `summary` the one line people see in Activity.
- `Error::invalid(..)` for bad arguments, `Error::failed(..)` otherwise.
- `db::query::<T>(sql, &[params])` and `db::execute(sql, &[params])`: the app's own SQLite
  database (`permissions.storage`; tables come from `migrations`).
- `http::get(url)` / `post` / `put` / `delete`, `.header(..)`, `.json(&v)`, `.send()?`,
  `response.json::<T>()?`, `response.ok()`; only HTTPS to hosts in `permissions.network`.
  `http::secret("name")` stands for a secret in a header; `http::encode(s)` for URL parts.
- `bragnan_app::notify(title, body)` (`permissions.notifications`), `bragnan_app::log(msg)`.
- Time and randomness work; there are no files, no environment and no threads.

Tests run natively: host calls go to a mock you set with
`bragnan_app::testing::mock(|req| match req["op"].as_str() { ... })`, and `call_tool(name, args)`
(made by `export!`) calls a tool and returns `{content, summary}` or `{error, invalid}` as JSON.
Test the logic that matters: argument checks, parsing, calculations. Keep the `export!` list in
step with the manifest's tools.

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
`locale`, `width` and `height`, and override `calls`. Publishing needs at least one screenshot
and a `homepage` or `author.url` in the manifest.
