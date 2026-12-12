# ADR-0046: Apps in JavaScript, run without a build

Status: Accepted · Date: 2026-12-12

## Context
Apps are Rust compiled to WebAssembly (ADR-0018). That suits apps meant to last and be shared,
but it is heavy for small ones, above all those the assistant writes (ADR-0032):
- a build needs the build image (1.16 GB) and takes up to 2 GB of memory and 2 processors for
  several minutes; on a small server that slows everything else down;
- every change goes through that build again.

An app's interface is already HTML and JavaScript. Most apps people ask for are a few tools
over the app's own database or one web service: they need no compiled code.

## Decision

### A script in place of the module
A manifest names either `"module"` (a `.wasm` file) or `"script"` (a `.js` file), never both.
Tools need one of the two. A script is UTF-8 text of at most 1 MB.

```js
bragnan.tools({
  forecast({ place }) {
    const r = bragnan.http.get(`https://api.example.org/f?q=${encodeURIComponent(place)}`);
    return bragnan.output(r.json(), `Forecast for ${place}`);
  },
});
```

### The runtime is itself an app module
The server carries a JavaScript runtime: `runtimes/js`, compiled to `wasm32-wasip1` and embedded
in the binary by `crates/apps/build.rs`.
- **It is an ordinary app module** (host API 1). It imports only `bragnan.host` and WASI
  preview 1, and exports `memory`, `bragnan_alloc` and `bragnan_call`.
- **The host adds the script to each call's input** (`{"tool", "args", "source"}`).
- **Every call starts a new engine.** It loads the app API (`prelude.js`), runs the script,
  then the tool.

Nothing in the sandbox changes. A JavaScript app gets a fresh instance per call, and so do
others. It has the same memory, fuel and time limits, and the same broker that only does what
the manifest declares. Its secrets are filled in by the host and redacted from what the app
reads. A flaw in the engine stays inside the WebAssembly instance.

The engine is [Boa](https://boajs.dev), written in Rust. It is pinned (`=0.21.1`, MIT or Unlicense) and built
without Intl data.

Measured on a laptop:

| | Boa | Rust app |
| --- | --- | --- |
| Module | 3.4 MB | |
| Compilation | about 3 s, once per process, shared by every JavaScript app | |
| Engine start, script and tool | about 0.5 ms, well under 1/10 of the default fuel | |
| Build | none | minutes, up to 2 GB of memory |

QuickJS was the other candidate, smaller and faster. It is written in C, though, and needs a C
toolchain for WASI in every build of the server. Boa builds with the Rust toolchain the project
already has: one more target, `wasm32-wasip1`, listed in `rust-toolchain.toml`.

### The app API
The prelude gives the script a frozen `bragnan` object. It mirrors the Rust SDK:
- `tools({...})` registers the tools;
- `output(content, summary)` is what a tool returns;
- `throw invalid(message)` signals wrong arguments;
- `http.get/post/put/patch/delete/request` calls a web service;
- `secret(name)` stands for a secret, which only the host fills in;
- `db.query/execute` uses the app's own database;
- `notify(title, body)` and `log(...)` (also `console.log`).

Host calls are synchronous, and async tools work: their promises are settled before the call
returns. The script has no `require`, no `process`, no `fetch` and no module loader. Everything
goes through the broker.

### Checks
`Runtime::verify` runs the script once with no host services. It then compares the tools the
script registers with those the manifest declares; a mismatch on either side is an error. The
check runs in `bragnan app package`, in `bragnan app validate` and in the registry's review of a
submission (check `module`). Loading an app only checks that its script is text of the right
size.

Top-level code that calls the host fails the check. Host calls belong in tools.

## Consequences
- An app no longer needs a build or a toolchain: its folder is the package
  (`examples/apps/shopping`).
- The server binary grows by the runtime (about 3.4 MB). The first JavaScript call of a process
  waits for its compilation (about 3 s).
- Rust apps work as before; the build image is only needed for them.
- **Next** (separate changes):
  - Python is a runtime the administrator downloads when they turn it on (done: ADR-0049);
  - a ready-made snapshot of the engine could take the start time down further.

## Addendum: the assistant writes JavaScript apps

The assistant's app tools (ADR-0032) write JavaScript by default:
- **Always offered.** The draft tools no longer depend on the code sandbox. A JavaScript draft
  is checked by `Runtime::verify`, then its tests run in the worker's app runtime, with the same
  limits as an installed app.
- **Tests in `tests.json`.** It holds a list of calls (tool, arguments, expected texts, or a
  call that must fail). They run in order on one temporary database with the draft's migrations
  applied. In tests, web requests fail, no secret is available and notifications go nowhere.
  The file is not packaged.
- **Screenshots** of the interface are taken only when the sandbox has a browser; otherwise the
  report says so and the build still passes.
- **Rust** stays possible when the person asks for it. It needs the sandbox's build image and
  the instance's switch, now labelled *Apps in Rust* (ADR-0045); otherwise the build is refused
  with a pointer to JavaScript. The writing guide has a `rust` topic for it, and its example is
  the shopping list app.
