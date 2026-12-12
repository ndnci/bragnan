# Apps in Rust

Only when the person asks for Rust and the instance builds Rust apps: the build compiles the code
and runs its tests in the code sandbox, which takes minutes. Otherwise write the app in
JavaScript. A Rust draft has `src/lib.rs` (and other modules `src/<name>.rs`, `mod name;` in
`lib.rs`, lower case, no folders) instead of `app.js`, and no `script` in the manifest; unit
tests go in `src/lib.rs`, in `#[cfg(test)] mod tests`, instead of `tests.json`.

## The SDK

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

