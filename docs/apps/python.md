# Python apps

An app can be a Python file. Like a [JavaScript app](javascript.md), it needs no build: the
folder is the app. Bragnan runs the script in a Python runtime that sits in the same sandbox as
every app, with the same limits and the same permissions
([ADR-0049](../architecture/adr/0049-python-apps.md)).

The Python runtime is optional and about 21 MB, so the server does not include it. An
administrator turns Python apps on in **Administration → Apps**. The server then downloads the
runtime from its release and checks it against the SHA-256 written in its code. Until then,
Python apps cannot be added or run. Turning them off deletes the runtime, and Python apps stop
working.

Start from [`examples/apps/expenses`](../../examples/apps/expenses):

```text
expenses/
├── manifest.json       # "script": "app.py"
├── app.py              # the tools
├── icon.svg
├── LICENSE
├── migrations/         # optional, with storage
└── ui/index.html       # optional interface, as for any app
```

```sh
scripts/python-runtime.sh                        # builds the runtime, once
bragnan app package expenses --out expenses.bragnan \
  --python-runtime target/python-runtime/bragnan-python-runtime.wasm
```

Signing, installing and publishing work as for other apps ([Writing apps](README.md)).

## Write a tool

Mark each tool of the manifest with `@bragnan.tool`. A tool gets its arguments, already checked
against the manifest's JSON Schema, as keyword arguments. It returns
`bragnan.output(content, summary)`:
- `content` is what the model reads (text, or any value `json` can write);
- `summary` is the one line people see in Activity.

```python
import bragnan

@bragnan.tool
def define(word):
    if not word.strip():
        raise bragnan.Invalid("give a word")  # the model may retry
    r = bragnan.http.get("https://api.example.org/define/" + word)
    return bragnan.output(r.json(), "Definition of " + word)
```

A call with missing or unknown arguments is also the model's to fix. Any other exception is a
failure; its message and its line in `app.py` are shown.

The script runs again for every call, so keep state in the database, not in variables. Top-level
code may only define things. It gets no host access when the app is checked, so calls to the host
belong inside tools.

## What a script can use

| API | Permission | Does |
| --- | --- | --- |
| `bragnan.http.get(url, headers=...)` | `network` | HTTPS to the listed hosts, no redirects |
| `bragnan.http.post(url, headers=..., json=... \| body=...)` | `network` | Also `put`, `patch`, `delete` and `request(method, url, ...)` |
| `bragnan.secret(name)` | `secrets` | A placeholder for a header value; the host fills it in and redacts it from the answer |
| `bragnan.db.query(sql, params)` | `storage` | Rows as dicts; parameters are `?1`, `?2`... |
| `bragnan.db.execute(sql, params)` | `storage` | `.changes` and `.last_insert_rowid` |
| `bragnan.notify(title, body)` | `notifications` | Up to 3 per call |
| `bragnan.log(...)`, `print(...)` | | Developer logs, never shown to the model |

A response has these members:
- `status`, `ok` and `headers`, a list of `(name, value)` pairs;
- `header(name)`, `text()` and `json()`; `json()` fails on a status that is not 2xx;
- `body_base64`, for binary answers.

The language is Python 3 ([RustPython](https://rustpython.github.io)). The standard library's
pure Python modules work, for example:
- `json`, `re`, `datetime`, `decimal`, `math`, `statistics`, `random`;
- `collections`, `itertools`, `dataclasses`;
- `hashlib`, `base64`, `uuid`, `urllib.parse`, `csv`.

Modules that need a C extension do not work (numpy, pandas), and nothing can be installed. The
script sees no files and no environment, and has no sockets: only `bragnan` reaches outside.
Time is UTC.

## Limits

The manifest's `limits` apply as they do to any app: memory, fuel and time per call. Python costs
more than JavaScript:
- each call starts an interpreter, about 0.1 s and 5·10⁸ fuel;
- give a Python app at least 64 MB of memory and a fuel of 10⁹ or more.

The server compiles the runtime ahead of time (about 2 s), when it starts and when Python apps are
turned on, so the first call does not wait for it. A script is at most 1 MB.

## Python, JavaScript or Rust?

Choose JavaScript for most apps: it starts faster and is always available. Choose Python when you
know it better, or for the standard library (dates, decimals, statistics). Choose Rust for heavy
computation.
