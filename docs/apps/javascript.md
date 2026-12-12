# JavaScript apps

An app can be a JavaScript file instead of a WebAssembly module. There is no build and no
toolchain: the folder is the app. Bragnan runs the script in its own JavaScript runtime, which
sits in the same sandbox as every app, with the same limits and the same permissions
([ADR-0046](../architecture/adr/0046-javascript-apps.md)).

Start from [`examples/apps/shopping`](../../examples/apps/shopping):

```text
shopping/
├── manifest.json       # "script": "app.js" instead of "module"
├── app.js              # the tools
├── icon.svg
├── LICENSE
├── migrations/         # optional, with storage
└── ui/index.html       # optional interface, as for any app
```

```sh
bragnan app validate shopping                     # runs the script and checks its tools
bragnan app package shopping --out shopping.bragnan
```

Signing, installing and publishing work as for Rust apps ([Writing apps](README.md)).

## Write a tool

Register each tool of the manifest with `bragnan.tools`. A tool gets its arguments, already
checked against the manifest's JSON Schema, and returns `bragnan.output(content, summary)`:
- `content` is what the model reads (text, or any JSON value);
- `summary` is the one line people see in Activity.

```js
bragnan.tools({
  define({ word }) {
    if (!word.trim()) throw bragnan.invalid("give a word"); // the model may retry
    const r = bragnan.http.get(`https://api.example.org/define/${encodeURIComponent(word)}`);
    return bragnan.output(r.json(), `Definition of ${word}`);
  },
});
```

Any other error a tool throws is a failure, and its message is shown. Async tools work too:
their promises settle before the call ends.

The script runs again for every call: keep state in the database, not in variables. Top-level
code may only define things. It gets no host access when the app is checked, so calls to the
host belong inside tools.

## What a script can use

| API | Permission | Does |
| --- | --- | --- |
| `bragnan.http.get(url, { headers })` | `network` | HTTPS to the listed hosts, no redirects |
| `bragnan.http.post(url, { headers, json \| body })` | `network` | Also `put`, `patch`, `delete` and `request({ method, url, ... })` |
| `bragnan.secret(name)` | `secrets` | A placeholder for a header value; the host fills it in and redacts it from the answer |
| `bragnan.db.query(sql, params)` | `storage` | Rows as objects; parameters are `?1`, `?2`... |
| `bragnan.db.execute(sql, params)` | `storage` | `{ changes, lastInsertRowid }` |
| `bragnan.notify(title, body)` | `notifications` | Up to 3 per call |
| `bragnan.log(...)`, `console.log(...)` | | Developer logs, never shown to the model |

A response has these members:
- `status`, `ok` and `headers`, a list of `[name, value]` pairs;
- `header(name)`, `text()` and `json()`; `json()` fails on a status that is not 2xx;
- `bodyBase64`, for binary answers.

The language is modern JavaScript (the [Boa](https://boajs.dev) engine). The script has no
`require`, no `import`, no `fetch` and no `process`: only the `bragnan` object reaches outside.
There is no `Intl` either; format dates and numbers yourself.

## Limits

The manifest's `limits` apply as they do to any app: memory, fuel and time per call. Starting
the engine and running a short tool uses well under a tenth of the default fuel. A script is at
most 1 MB.

## JavaScript or Rust?

Choose JavaScript for most apps: tools over the app's own data or one web service. Choose Rust
for heavy computation, or to reuse Rust libraries. A Rust app runs faster, but each change needs
a build.
