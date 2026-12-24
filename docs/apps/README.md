# Writing Bragnan apps

An app adds tools the assistant can use, and optionally a small interface. It runs as a
WebAssembly module in a sandbox: no files, no shell, no network except the hosts it declares, no
access to the main database, the vault, memory or other apps. Each person installs apps for
themselves and approves what each one may do.

Design and security model: [ADR-0018](../architecture/adr/0018-apps.md). The Apps screen, the
package format 2 and the app catalog: [ADR-0065](../architecture/adr/0065-apps-catalog-and-package-format-2.md).

| Page                         | What it covers                                                |
| ---------------------------- | ------------------------------------------------------------- |
| This guide                   | Your first app, testing, packaging, signing, installing       |
| [JavaScript](javascript.md)  | Apps written in JavaScript: no build, same sandbox            |
| [Python](python.md)          | Apps written in Python, when the instance has them on         |
| [Manifest](manifest.md)      | Every field of `manifest.json` and the limits                 |
| [Host ABI](abi.md)           | The WebAssembly interface, for languages other than Rust      |
| [Interfaces](interfaces.md)  | Pages shown inside Bragnan and the `bragnan-app.js` bridge    |
| [The app catalog](registry.md) | Finding, installing and publishing apps                     |

## Start from an example

An app is written in Rust or in JavaScript. JavaScript needs no build and no toolchain: the
folder is the app ([JavaScript apps](javascript.md)). Rust suits apps that do heavy work.

[`examples/apps`](../../examples/apps) holds three complete apps:

- **shopping** (JavaScript): four tools on the app's own SQLite database, with migrations.
- **weather** (Rust): one read-only tool calling a public HTTPS API (network permission).
- **habits** (Rust): three tools on the app's own SQLite database, migrations and an interface.

The rest of this guide is about Rust apps, written with the Rust SDK ([`sdk/rust`](../../sdk/rust)).

Copy one, change the `id` in `app/manifest.json` (a reverse domain you control, such as
`org.example.recipes`) and rename the crate.

```text
my-app/
├── Cargo.toml          # crate-type = ["cdylib", "rlib"], depends on bragnan-app
├── src/lib.rs          # the tools
└── app/                # what goes in the package
    ├── manifest.json
    ├── icon.svg
    ├── migrations/     # optional, with storage
    └── ui/index.html   # optional interface
```

## Write a tool

A tool is a function taking its decoded arguments and returning an [`Output`] (what the model
reads, plus a one-line summary people see in Activity) or an `Error`:

```rust
use bragnan_app::{Error, Output, export, http};
use serde::Deserialize;

#[derive(Deserialize)]
struct Args {
    word: String,
}

fn define(args: Args) -> Result<Output, Error> {
    if args.word.trim().is_empty() {
        return Err(Error::invalid("give a word")); // the model may retry with better arguments
    }
    let url = format!("https://api.example.org/define/{}", http::encode(&args.word));
    let body: serde_json::Value = http::get(url).send()?.json()?;
    Ok(Output::json(body, format!("Definition of {}", args.word)))
}

export! {
    "define" => define,
}
```

Declare the same tool in the manifest with a JSON Schema of its arguments and its effect
(`read`, `write` or `external`). Agents see it as `app_<last part of the id>_<name>`; for
`org.example.dictionary` that is `app_dictionary_define`.

- **`http`** reaches only the hosts in `permissions.network`, over HTTPS, without following
  redirects; private and local addresses are always refused.
- **Secrets** (API keys) are declared in `permissions.secrets` and filled in by the person in
  Bragnan. Your code never sees them: write `http::secret("token")` where the value goes in a
  header and the host substitutes it, then redacts it from the response.
- **`db`** is the app's own SQLite database (`permissions.storage`). Create tables in
  `migrations`; each file runs once, in order, on install and update. Never edit a shipped
  migration: add a new one.
- **`notify`** sends a notification to the person running the app (`permissions.notifications`).
- **`log`** writes developer logs, never shown to the model.

## Test natively

Outside WebAssembly, host calls go to a mock you set per test, so `cargo test` needs no Bragnan:

```rust
bragnan_app::testing::mock(|req| match req["op"].as_str() {
    Some("http") => Ok(json!({"status": 200, "headers": [], "body": "{\"text\": \"…\"}"})),
    _ => Err("not in this test".into()),
});
let out = call_tool("define", json!({"word": "sloop"}));
assert_eq!(out["summary"], "Definition of sloop");
```

## Build and package

```sh
rustup target add wasm32-unknown-unknown       # once
cargo build --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/my_app.wasm app/app.wasm
bragnan app validate app                        # checks the manifest and files
bragnan app package app --out my-app.bragnan    # unsigned
```

`make apps-examples` does this for the examples (`examples/apps/dist`).

## Sign

Instances only install signed packages unless their admin sets `BRAGNAN_APPS_ALLOW_UNSIGNED=true`
(meant for development). Signing proves who published the package and that nobody changed it.

```sh
bragnan app keygen --out publisher.key          # keep this file private; prints the public key
bragnan app package app --out my-app.bragnan --key publisher.key
```

Admins trust a publisher by adding its public key to `BRAGNAN_APP_PUBLISHER_KEYS`. Publishing
to the app catalog needs format 2 (a `README.md`, `bragnan`, one to three `categories`, see
[Manifest](manifest.md#format-2)) and `bragnan app validate app --publish` to pass (a screenshot
and a homepage or author link). See [The app catalog](registry.md).

## Install

Everything is in **Apps**: one card per app, whether it is installed, on this instance, in the
catalog or one of your drafts, with the button that fits (Install, Update, Turn on or off,
Request, Publish). Search, a category and the Installed and Updates filters narrow the list; a
card opens the app's page (README, screenshots, versions and what changed, permissions, and its
settings once installed).

Each person installs an app for themselves, after reviewing what it may do; what one person
installs, stores or enters never reaches another. An update that asks for more (a new host, a
secret, a write tool) waits until the person accepts it; they can roll back to the previous
version, and admins can block an app, a version or a publisher at any time.

Only administrators bring an app onto the instance by default (from the catalog, or a package
added in **Administration → Apps**, or `bragnan app add my-app.bragnan --admin <email>`). Members
press **Request** instead: the administrators are notified, and the member is told when the app
is ready. Administration → Apps can let members install from the catalog too, up to a number of
apps for the workspace.


## Ask your assistant

You can ask your assistant for an app instead (design:
[ADR-0032](../architecture/adr/0032-agent-authored-apps.md),
[ADR-0046](../architecture/adr/0046-javascript-apps.md)):

1. It writes a draft: the manifest, the tools in [JavaScript](javascript.md), their tests in
   `tests.json`, an optional interface and `preview.json`: sample tool outputs for the
   screenshots or, for an app without an interface, an answer that uses it.
2. It builds the draft in seconds: it checks the script, runs the tests on an empty database
   with no network, then takes screenshots of the interface when the sandbox has a browser and
   runs the registry's checks. It reads the report and fixes the draft until everything passes.
3. Each draft has a card in **Apps**; its page has a *Your draft* tab with its files, test output,
   screenshots and checks. *Install* installs it for you alone, as a version like
   `1.0.0-draft.3`, after the usual permission review; the assistant can offer this too, and asks
   you each time.
4. *Publish* sends it to the app catalog, signed with this instance's key, once you confirm that
   you read its files; the catalog's reviewers accept or refuse it and you are told. Its
   [security is reviewed](registry.md#the-security-review) first, by your assistant's model. A draft whose
   lines look like a key or a password cannot be published. *Download signed* gives the package.

Before writing an app, the assistant looks in the catalog: when a published app already does
what you need, it offers to install that one instead (with your approval).

If you ask for an app in Rust, the assistant writes the tools in Rust with their unit tests and
builds them in the sandbox: `cargo test`, then the WebAssembly module. This needs **Apps in
Rust** on (Administration → Instance → Code sandbox, see
[the sandbox guide](../operations/sandbox.md#app-builds)). Such drafts use only the SDK, `serde`
and `serde_json`: the build image holds no other crate.

[`Output`]: ../../sdk/rust/src/lib.rs
