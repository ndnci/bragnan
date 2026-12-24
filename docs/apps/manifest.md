<!-- Sample text in other languages, on purpose. cspell:ignore Météo -->

# App manifest reference

`manifest.json` sits at the root of the package. Unknown fields are refused, so a typo is an
error rather than a silent no-op. Localized texts are objects keyed by language (`en`, `fr`,
`de`, `es`, `it`…); `en` is required and used when the reader's language is missing.

```json
{
  "schema": 2,
  "id": "org.example.weather",
  "version": "1.2.0",
  "api": "^1",
  "bragnan": ">=0.2",
  "categories": ["travel", "utilities"],
  "name": { "en": "Weather", "fr": "Météo" },
  "description": { "en": "Forecasts for any place." },
  "author": { "name": "Example", "url": "https://example.org" },
  "license": "Apache-2.0",
  "homepage": "https://example.org/weather",
  "icon": "icon.svg",
  "cover": "cover.png",
  "changelog": "CHANGELOG.md",
  "permissions": {
    "network": ["api.example.org"],
    "storage": { "max_mb": 10 },
    "secrets": [{ "name": "token", "label": { "en": "API token" } }],
    "notifications": true
  },
  "limits": { "memory_mb": 64, "timeout_ms": 10000, "fuel": 2000000000 },
  "module": "app.wasm",
  "tools": [],
  "ui": { "entry": "ui/index.html" },
  "migrations": ["migrations/0001_init.sql"],
  "screenshots": ["screenshots/forecast.png"]
}
```

## Fields

| Field          | Required        | Meaning                                                                                  |
| -------------- | --------------- | ---------------------------------------------------------------------------------------- |
| `schema`       | yes             | `2` (format 2, below). Packages with `1` are still read and installed.                   |
| `id`           | yes             | Reverse domain, 2 to 8 labels of `a-z`, `0-9`, `-`. Never changes between versions.      |
| `version`      | yes             | Semantic version. Each package of an app has a distinct version.                         |
| `api`          | yes             | Host API versions the app supports, as a semver range. The current host API is `1.0.0`.  |
| `kind`         | no              | `app` (default). `skill` and `extension` are reserved for later kinds of packages.       |
| `bragnan`      | with schema 2   | The Bragnan versions the app works with, as a semver range (`>=0.2`, `^1.4`). Checked before every install and update. |
| `categories`   | to publish      | One to three codes from the fixed list below.                                            |
| `name`         | yes             | Localized name.                                                                          |
| `description`  | yes             | Localized description shown in the catalog.                                              |
| `author`       | yes             | `name`, and an optional `url`.                                                           |
| `license`      | yes             | An identifier of the [SPDX list](https://spdx.org/licenses/), or several (`MIT OR Apache-2.0`). |
| `homepage`     | to publish      | Project page (or `author.url`).                                                          |
| `icon`         | no              | SVG or PNG in the package.                                                               |
| `cover`        | no              | A wide picture (PNG, JPEG or WebP, about 3:1) shown at the top of the app's page.        |
| `changelog`    | no              | A Markdown file with `## [1.2.0] - 2027-02-01` sections; each version shows its own.     |
| `replaces`     | no              | The identifier the app had before ([below](#change-the-identifier)).                     |
| `permissions`  | no              | What the app may reach (below). Everything is off by default.                            |
| `limits`       | no              | Per-call resources (below).                                                              |
| `module`       | with tools      | The WebAssembly module, or:                                                              |
| `script`       | with tools      | A JavaScript file instead of a module, at most 1 MB. See [JavaScript](javascript.md).    |
| `tools`        | no              | Up to 32 tools (below).                                                                  |
| `ui`           | no              | `entry`: an HTML page shown in a sandboxed frame. See [Interfaces](interfaces.md).        |
| `page`         | no              | `entry`: a Markdown page with views, instead of `ui`. See [A page without code](#a-page-without-code). |
| `migrations`   | no              | SQL files run once each, in order, against the app's database. Needs `storage`.         |
| `screenshots`  | to publish      | Images of the app at work, ten at most.                                                  |

## Format 2

Schema 2 adds what the Apps screen and the catalog show ([ADR-0065](../architecture/adr/0065-apps-catalog-and-package-format-2.md)):

- `README.md` at the root of the package is required: what the app does, what to ask, where its
  data stays. It is UTF-8 Markdown, 256 KB at most, shown on the app's page (no HTML, no images
  inside it: the screenshots have their own tab).
- `bragnan` is required. An app whose range does not include the instance's version is listed
  but cannot be installed or updated there.
- `categories` takes up to three of: `productivity`, `communication`, `writing`, `finance`,
  `shopping`, `health`, `home`, `travel`, `learning`, `media`, `developer`, `data`,
  `utilities`. The catalog needs at least one.
- A schema 1 manifest with any of these fields is refused: set `"schema": 2`.

## Permissions

| Permission      | Shape                                    | What it allows                                                     |
| --------------- | ---------------------------------------- | ------------------------------------------------------------------ |
| `network`       | up to 16 hosts, `api.example.org` or `*.example.org` | HTTPS requests to those hosts only.                    |
| `storage`       | `{ "max_mb": n }`, at most 1024          | A private SQLite database, per person, capped at that size.        |
| `secrets`       | up to 8 `{ name, label }`                | Values the person enters in Bragnan, substituted into headers.     |
| `notifications` | `true`                                   | Up to 3 notifications per call, to the person running the app.     |

People review these as a list (`network:api.example.org`, `storage:10`, `secret:token`,
`notifications`, plus `tool:<name>:write` and `tool:<name>:external` for tools that change things).
An update that adds any entry needs their approval again; lowering storage does not.

## A page without code

`"page"` makes an app of an answer ([ADR-0139](../architecture/adr/0139-apps-made-from-answers.md)): a Markdown file with
the views of the assistant's answers, sliders, quantities and buttons included. Nothing runs. People get one with **Make an app of
this** on an answer; it needs schema 2, and goes with neither `ui` nor a skill.

```json
"page": {
  "entry": "page.md",
  "connections": [
    {
      "name": "shop",
      "title": { "en": "Shop" },
      "setup": { "base_url": "https://api.shop.example/v1", "auth": { "as": "bearer" } },
      "reads": ["GET /orders"],
      "sends": ["POST /orders/{id}/sent"]
    }
  ]
}
```

- `connections` says which APIs the page needs, by the name its views use. `setup` is a service of Bragnan's list, or an
  address and the way to sign in, **never a key**: each person chooses one of their own connections after the installation.
- `reads` and `sends` are written by the build, from the views. A package whose lists do not match its page is refused.
- They are permissions: `api_read:shop:GET /orders`, `api_send:shop:POST /orders/{id}/sent`.
- A draft is not published with something personal in its page unless its author says so.

## Tools

| Field         | Meaning                                                                                     |
| ------------- | ------------------------------------------------------------------------------------------- |
| `name`        | `a-z`, `0-9`, `_`, up to 32 characters. Agents see `app_<last id label>_<name>`.            |
| `title`       | Localized label shown to people.                                                            |
| `description` | For the model: what the tool does and when to use it. English.                             |
| `parameters`  | JSON Schema of the arguments (an object schema). Arguments are validated before the call.  |
| `effect`      | `read` (looks things up), `write` (changes the app's data), `external` (acts outside).     |
| `risk`        | `low` (default), `sensitive` or `critical`. `external` tools are at least `sensitive`.     |

The person's tool policies apply to app tools like any other: sensitive and critical tools ask
for approval before running unless the person allowed them.

## Limits

| Limit        | Default         | Ceiling  |
| ------------ | --------------- | -------- |
| `memory_mb`  | 64              | 256      |
| `timeout_ms` | 10 000          | 60 000   |
| `fuel`       | 2 000 000 000   | —        |

Per call, an app may also make at most 20 HTTP requests (2 MB per response body), send 3
notifications and write 100 log lines; tool results are capped at 256 KB.

## Package

A package (`.bragnan`) is a zip of the app folder plus `META/index.json` (the SHA-256 and size of
every file) and, when signed, `META/signature.json` (an Ed25519 signature of the index). Limits:
50 MB compressed, 100 MB unpacked, 20 MB and 500 files at most. Allowed files: `json`, `wasm`,
`html`, `js`, `mjs`, `css`, `svg`, `png`, `jpg`, `jpeg`, `webp`, `sql`, `md`, `txt`, `woff2`,
`LICENSE` and `NOTICE`. `bragnan app package` builds it; never assemble one by hand.

## Change the identifier

An identifier is meant to stay. When it has to change (a new domain, for instance), publish the
following version under the new one and name the old one:

```json
{ "id": "com.example.weather", "replaces": "org.example.weather", "version": "1.4.0" }
```

Who has the app under its former identifier is offered this version as an update, with its new
permissions to accept as for any update. Their data, their secrets and their settings follow, and the
former name leaves the list. Three rules:

- both packages are signed with the same publisher key: nobody takes over the app of somebody else;
- the last part of the identifier stays the same (`weather`), because the tools carry it: permissions
  and automations go on working;
- there is no way back to the former identifier once updated.
