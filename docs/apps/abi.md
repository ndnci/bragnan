# Host ABI (host API 1)

The Rust SDK implements this; read it to write apps in another language that compiles to
WebAssembly. JavaScript apps need none of it: Bragnan's JavaScript runtime (`runtimes/js`) is
such a module, and it adds `"source"`, the app's script, to each call's input
([JavaScript apps](javascript.md)).

## Module

A core WebAssembly module (not a component), built for `wasm32-unknown-unknown` or WASI
preview 1. WASI imports are provided but empty: no files, clock or environment beyond what WASI
needs to start; stdout and stderr are captured as developer logs.

**Exports**

| Export                                 | Purpose                                                          |
| -------------------------------------- | ---------------------------------------------------------------- |
| `memory`                               | The linear memory.                                               |
| `bragnan_alloc(len: i32) -> i32`       | Returns a buffer of `len` bytes the host may write into.        |
| `bragnan_call(ptr: i32, len: i32) -> i64` | Runs a tool. Input and result are JSON (below).               |

**Import**

| Import                                        | Purpose                                     |
| --------------------------------------------- | ------------------------------------------- |
| `bragnan.host(ptr: i32, len: i32) -> i64`     | Sends one JSON request to the host broker.  |

An `i64` result packs a pointer and a length: `(ptr << 32) | len`. The host writes replies into
memory it gets from `bragnan_alloc`. Each call runs in a fresh instance, so nothing needs freeing.

## Calling a tool

Input to `bragnan_call`:

```json
{ "tool": "forecast", "args": { "place": "Lyon" } }
```

Result:

```json
{ "content": "…any JSON…", "summary": "Forecast for Lyon" }
```

or `{ "error": "message" }` for a failure, and `{ "error": "message", "invalid": true }` when the
arguments were wrong (the model may retry). `content` may be a string or any JSON value.

Running out of fuel, time or memory, or trapping, ends the call with an error the person sees in
Activity; the app is not told.

## Broker requests

Each request is a JSON object with an `op`. Replies are `{ "ok": … }` or `{ "error": "message" }`.

| `op`         | Request fields                                    | `ok` value                                      |
| ------------ | ------------------------------------------------- | ----------------------------------------------- |
| `log`        | `message`                                         | `null`                                          |
| `http`       | `method`, `url`, `headers` (`[[name, value]]`), optional `body` (text) | `{ status, headers, body }`        |
| `db.query`   | `sql`, `params` (array)                           | rows, as objects keyed by column name           |
| `db.execute` | `sql`, `params`                                   | `{ changes, last_insert_rowid }`                |
| `notify`     | `title`, `body`                                   | `null`                                          |

- `http`: HTTPS only, to hosts in `permissions.network`; redirects are returned, not followed.
  `{{secret.NAME}}` in a header value is replaced by the secret the person entered, and the value
  is redacted from the reply.
- `db.*`: parameters are `?1`, `?2`…; JSON arrays and objects are stored as text. `ATTACH`,
  `PRAGMA` changes, extensions and other databases are refused, and a statement may run 5 seconds.
- Any request the manifest does not allow is answered with an error, never silently ignored.
