# ADR-0049: Apps in Python, with a runtime downloaded when turned on

Status: Accepted · Date: 2026-12-12

## Context
Apps can be written in JavaScript with no build (ADR-0046), and the assistant writes its apps
that way. Some people know Python better, and its standard library is handy for small tools:
- dates, decimals and statistics;
- CSV, hashing and URL handling.

A Python interpreter for WebAssembly is much larger than the JavaScript one: about 21 MB against
3.4 MB. Shipping it in every server would make every install pay for something few use, and
every Python call starts an interpreter, which costs more than a JavaScript call.

## Decision

### The runtime
`runtimes/python` is RustPython 0.6 built for `wasm32-wasip1`, an ordinary app module (host
API 1), like the JavaScript runtime. It is built with the following:
- **The pure Python standard library, frozen in.** No threads.
- **The host environment over WASI.** Much of the standard library imports `os`. Under WASI,
  the host gives the module nothing: no files, no environment, no sockets. Clocks and
  randomness work.

The app API (`crates/apps/src/python/prelude.py`) lives in the server and goes with each call,
with the script (`"prelude"`, `"source"`). The runtime therefore only changes with the
interpreter.

The prelude provides:
- `@bragnan.tool`;
- `bragnan.output`;
- `bragnan.Invalid`;
- `bragnan.http`, `bragnan.secret` and `bragnan.db`;
- `bragnan.notify` and `bragnan.log`, with `print` going to the log.

Tools get their arguments as keyword arguments. Missing or unknown arguments are the model's to
fix, like `Invalid`. Other exceptions are failures, reported with their line in `app.py`.

A manifest's `script` may be a `.py` file. Packages and drafts accept `.py` files.

### Pinned, reproducible, downloaded
- `scripts/python-runtime.sh` builds the runtime in a pinned image (Rust 1.100.1, amd64, by
  digest), at fixed paths. Three things make the build give the same bytes every time:
  - **Freezer order.** RustPython 0.6.0 writes the frozen standard library and some generated
    code in a `HashMap`'s order. A vendored copy of `rustpython-derive-impl` sorts it
    (`runtimes/python/vendor`).
  - **Build time.** The build script records a time, from `git` or the clock. A `git` that
    answers 0 pins it.
  - **No cache.** The build starts from nothing each time.
- `runtimes/python/SHA256` holds the result's SHA-256. The server only runs bytes with that
  hash. CI builds the runtime and fails when the hash differs: a change to the runtime needs
  `--update`, reviewed with the change.
- The release attaches the file as `bragnan-python-runtime-<first 16 hex digits>.wasm`.
- The server image is built with `BRAGNAN_REPOSITORY_URL`, the repository that built it, so the
  server knows where its release is.

### Switched by administrators
- `instance_settings.python_apps` is changed only through `set_python_apps`, which refuses
  anyone but an instance administrator. The change is audited (`admin.apps.python`) and made in
  Administration → Apps. No tool reaches it.
- The job `apps.python_runtime` runs on each change and every hour. It brings the apps folder,
  shared by the API and the worker, in line with the switch:
  - when on, it downloads the file through the egress guard, following up to five redirects,
    each checked again; production only reaches public HTTPS hosts. It checks the SHA-256,
    then writes the file atomically;
  - when off, it deletes the file.
- What the job did is kept in `python_runtime_status` (`off`, `downloading`, `ready` or
  `failed`, with the reason). A server built without `BRAGNAN_REPOSITORY_URL`, or one that
  cannot reach the release, says so. An administrator can then put the release's file in
  place by hand; it is checked the same way.
- The runtime is compiled ahead while its file is there. A Python call checks that the
  file is still there, so turning Python apps off stops them at once in both processes.

### The assistant
- The assistant still writes JavaScript by default. It writes Python only when asked and when
  Python apps are on.
- A Python draft goes through the same check and the same `tests.json` as a JavaScript one.
  While Python apps are off, it is refused with a pointer to JavaScript.
- The writing guide has a `python` topic: `docs/apps/python.md` and the example
  `examples/apps/expenses`.

## Consequences
- An install that never turns Python on downloads and stores nothing.
- Measured on the example:
  - compiling the runtime and checking an app takes about 3 s, once per process;
  - a call takes about 0.1 s and 5·10⁸ fuel. Python apps need more `fuel` (10⁹ or more) and
    `memory_mb` (64 or more) than JavaScript apps.
- Modules with C extensions (numpy, pandas) are not available; `run_code` keeps the real Python
  for heavy one-off work.
- Upgrading RustPython means updating the vendored crate and the pinned hash together. The
  vendored copy goes once RustPython freezes in a fixed order.
- `bragnan app validate` and `package` take `--python-runtime FILE` to check a Python app
  outside a server.

## Addendum (2026-12-13): compiled ahead
- Measured in a release build: compiling the Python runtime takes about 2 s and each call about
  90 ms (the interpreter starts); the JavaScript runtime compiles in about 0.6 s, with calls of
  about 4 ms.
- **The API and the worker compile the script runtimes in the background** (`Runtime::keep_warm`):
  the JavaScript one when they start; the Python one when they start and, every 20 seconds,
  when its file has appeared (Python apps turned on). A Python runtime whose file went is
  dropped in the same pass, so its memory goes back when Python apps are turned off. A call
  that comes during the compilation waits for it rather than compiling a second time.
- **Not done: a pre-initialized interpreter.** Snapshotting the interpreter after it starts
  (Wizer, now part of Wasmtime) would cut a call to a few milliseconds, but the snapshot would
  freeze whatever the start drew at random (hash seeds, the `random` module's state if
  imported) into every call. Its build would also need to stay reproducible for the pinned
  SHA-256. 90 ms per call is small next to a model's answer, so this waits until it matters.
- Compiled code is not kept on disk: a file of native code in the apps folder would run with
  the server's rights, and the folder holds only checked content (signed packages, the pinned
  runtime).
- Tested: `crates/apps/tests/python_example.rs` (a warm pass compiles the runtime while its
  file is there, and drops it once the file is gone).

