<!-- Sample text in other languages, on purpose. cspell:ignore Météo -->

# App catalog API (contract v1)

This is the HTTP contract between a Bragnan instance and the app catalog it reads, installs from
and publishes to. The catalog server lives in another repository; this page is what both sides
implement. Design and reasons: [ADR-0065](adr/0065-apps-catalog-and-package-format-2.md).

The client is `crates/apps/src/remote.rs`. A local catalog that follows this contract, for tests
and development, is `crates/apps/src/fake_registry.rs` (feature `fake-registry`, never in a
release build).

## Configuration

An instance reads one catalog: a base URL and the catalog's Ed25519 public key.

| Setting                            | Meaning                                                              |
| ---------------------------------- | -------------------------------------------------------------------- |
| `BRAGNAN_APP_REGISTRY_URL`         | The catalog's base URL, or `off`. HTTPS; plain HTTP only on loopback outside production. |
| `BRAGNAN_APP_REGISTRY_PUBLIC_KEY`  | Its public key: 32 bytes in base64. Required with the URL.            |

Without them, an instance uses the catalog it was built with: the image build sets
`BRAGNAN_DEFAULT_APP_REGISTRY_URL` and `BRAGNAN_DEFAULT_APP_REGISTRY_PUBLIC_KEY` from the
project's CI configuration (repository variables), so no domain is written in the code and a
fork points at its own catalog. Another URL is never checked with the built-in key. People never
choose a catalog in the interface.

## General rules

- All paths below are relative to the base URL, which ends with `/`. Every path starts with
  `v1/`, the contract version.
- Answers are JSON (`application/json`, UTF-8), except package downloads and pictures.
- Errors have a status code and `{"error": {"code": "<stable code>", "message": "<text for
  people>"}}`. The instance shows `message` to the person on a `4xx` answer to a publish.
- The instance never follows redirects, reads at most 2 MB of JSON, 4 MB per picture and the
  listed size of a package, and reaches the catalog through its egress guard (public addresses
  only in production).
- Unknown fields in answers are ignored; missing optional fields take their default.

### Text and categories

- Localized texts are objects keyed by language (`{"en": "Weather", "fr": "Météo"}`); `en` is
  always present.
- Categories are codes from this fixed list. The instance translates them and drops codes it
  does not know.

  `productivity`, `communication`, `writing`, `finance`, `shopping`, `health`, `home`, `travel`,
  `learning`, `media`, `developer`, `data`, `utilities`.

  A new code is added to this list, to `manifest::CATEGORIES` and to every interface language
  at the same time.
- `kind` is `app`, `skill` or `extension` (more may come). This version of Bragnan installs apps
  and skills ([ADR-0088](adr/0088-skills-catalog.md)), and asks for one kind at a time. An entry of
  another kind than the one asked for is ignored.

## Browse

### `GET v1/apps`

The catalog's apps or skills, newest first, or by relevance when `q` is given.

| Query      | Meaning                                                                     |
| ---------- | --------------------------------------------------------------------------- |
| `q`        | Words to find in the name, description or id (optional).                    |
| `category` | One category code (optional).                                               |
| `kind`     | `app` (the default) or `skill`.                                             |
| `ids`      | Comma-separated app ids: only these, and the apps that `replaces` one of them (the instance learns the newest version of apps it has). |
| `bragnan`  | The instance's Bragnan version, for example `0.2.0`. The catalog may use it to rank or hide apps that do not fit; the instance checks again. |
| `page`     | From 1.                                                                     |
| `per_page` | At most 100; the instance asks for 24.                                      |

```json
{
  "page": 1,
  "per_page": 24,
  "total": 57,
  "items": [
    {
      "id": "org.example.weather",
      "kind": "app",
      "name": {"en": "Weather"},
      "description": {"en": "Forecasts for your places."},
      "author": {"name": "Example", "url": "https://example.org"},
      "categories": ["travel", "utilities"],
      "icon": "v1/apps/org.example.weather/media/1.3.0/icon.svg",
      "latest": {"version": "1.3.0", "bragnan": ">=0.2", "published_at": "2026-12-01T10:00:00Z"},
      "replaces": null
    }
  ]
}
```

At most 100 items; every `id` is a valid app id (`org.example.app`), or the instance refuses the
answer.

`replaces` is the identifier the app had before (`replaces` in its manifest). The catalog accepts it
only from the publisher key that signed the app under that identifier, no longer lists that one in
searches without `ids`, and goes on answering its page and its packages for the instances that have
it. The instance compares the two signers again before it changes anything.

### `GET v1/apps/{id}`

An app's page: what the instance shows when someone opens the app, and every published version.

```json
{
  "id": "org.example.weather",
  "kind": "app",
  "name": {"en": "Weather"},
  "description": {"en": "Forecasts for your places."},
  "author": {"name": "Example", "url": "https://example.org"},
  "license": "Apache-2.0",
  "homepage": "https://example.org/weather",
  "categories": ["travel", "utilities"],
  "icon": "v1/apps/org.example.weather/media/1.3.0/icon.svg",
  "cover": "v1/apps/org.example.weather/media/1.3.0/cover.png",
  "readme": "# Weather\n\nForecasts for the places you save...",
  "screenshots": ["v1/apps/org.example.weather/media/1.3.0/screenshots/forecast.png"],
  "versions": [
    {
      "version": "1.3.0",
      "published_at": "2026-12-01T10:00:00Z",
      "bragnan": ">=0.2",
      "permissions": ["network:api.open-meteo.com", "storage:5"],
      "tools": [{ "name": "forecast", "title": { "en": "Forecast for a place" } }],
      "changelog": "- Hourly forecasts",
      "checksum": "<64 hex characters>",
      "size": 48213,
      "signer": "<publisher public key, base64>",
      "attestation": "<catalog signature, base64>"
    }
  ]
}
```

- `readme` is the newest version's `README.md` (Markdown, at most 256 KB). The instance renders
  it without raw HTML, scripts or remote images.
- `screenshots`: at most ten. `icon`, `cover` and `screenshots` are **paths under the base URL**
  starting with `v1/`; the instance refuses anything else (another host, `..`, a query).
- `versions`: newest first. `permissions` are those of the version's manifest, in the form
  people review (`network:<host>`, `storage:<MB>`, `secret:<name>`, `notifications`,
  `tool:<name>:<write|external>`). The instance checks them again against the downloaded package.
  `tools` gives each tool's localized title, so that permissions name tools as people know them
  (optional).
- `404` when the catalog does not list the app (or no longer does).

### `GET v1/apps/{id}/versions/{version}/package`

The package bytes (`application/vnd.bragnan.package`), exactly `size` bytes.

### `GET <media path>`

A picture: PNG, JPEG, WebP or SVG, at most 4 MB. The instance recognizes the type from the bytes,
whatever the `Content-Type`, and serves it to the browser from its own origin with a sandbox
Content Security Policy: the browser never contacts the catalog.

## Trust: the attestation

The catalog signs each version it lists with its Ed25519 key. The signed message is these six
lines joined by `\n` (no trailing newline):

```text
bragnan-catalog/1
<app id>
<version>
<checksum>
<size in bytes, decimal>
<signer>
```

`checksum` is the package checksum (SHA-256 of its `META/index.json`, ADR-0018) and `signer` the
publisher key that signed the package. Before using a download, the instance checks:

1. the attestation verifies with the configured catalog key;
2. the bytes are exactly `size` long and form a valid package;
3. the package's checksum, publisher key, id and version are those attested.

Anything else is refused (`bad_signature` or `mismatch`), and nothing is added. The package is then
trusted because the catalog vouches for that exact content, as with ADR-0020's signed index; the
instance's blocks and each person's permission review still apply.

## Publish

Publishing and reading a publication are **signed by the instance**: the catalog knows instances
by their identity key (the one devices pin, `GET /.well-known/bragnan`), so it can tell who sent
what and answer only that instance about its publications. The first publication from an unknown
key may register it.

Each signed request carries:

| Header                  | Value                                                              |
| ----------------------- | ------------------------------------------------------------------ |
| `Bragnan-Instance-Key`  | The instance's Ed25519 public key, base64url without padding.       |
| `Bragnan-Timestamp`     | Unix time in seconds. The catalog refuses more than 5 minutes off.  |
| `Bragnan-Nonce`         | 16 random bytes, base64url. The catalog refuses a nonce it saw in the last 10 minutes. |
| `Bragnan-Signature`     | Ed25519 signature, base64url, of the message below.                 |

The signed message is these six lines joined by `\n`:

```text
bragnan-publish/1
<HTTP method>
<path of the request URL, without the query>
<timestamp>
<nonce>
<SHA-256 of the request body, hex; of an empty body for GET>
```

A request whose signature does not verify gets `401` with code `bad_signature`.

### `POST v1/publish`

```json
{
  "package": "<the .bragnan file, base64>",
  "notes": "For the reviewers: what it does, how to try it",
  "review": {
    "files": 6,
    "findings": [
      {
        "severity": "medium",
        "topic": "network",
        "path": "app.js",
        "line": 42,
        "detail": "The names of the people are sent with each request; the forecast does not need them."
      }
    ]
  }
}
```

`review` is optional: what the instance's own security review found in an app written there
([ADR-0115](adr/0115-security-review-of-apps.md)), in English. `severity` is `critical`, `high`, `medium` or
`low` (an app with a `critical` finding is not sent), `topic` is `permissions`, `network`, `secrets`, `hidden`,
`instructions`, `injection`, `personal` or `other`, `path` and `line` may be `null`; at most 40 findings of 600 characters.
`personal` (0.10) is something about the author or people they know, which they chose to send all the same: reviewers
ask themselves whether everybody should see it.
It helps the reviewers and proves nothing: a catalog never accepts a package because of it, and treats its texts
as written by a stranger.

The package must be schema 2 (README, categories, Bragnan range), signed by its publisher key,
with at least one screenshot and a homepage or author link. Later versions of an app must be
signed by the same publisher key as the first one.

From 0.10, an app may be a **page** (`page` in the manifest, [reference](../apps/manifest.md#a-page-without-code)): a Markdown
file with views, and the APIs it needs with what it reads and sends there. It has no `ui`. A catalog that does not know `page` refuses
the package with `422`.

A **skill** (`"kind": "skill"`) follows these rules instead of those on screenshots and links:

- `SKILL.md` at its root, UTF-8, at most 64 KB, not empty;
- its other files only under `references/` and `scripts/`: at most 16, text, 128 KB each. There, and
  only there, the extensions `sh`, `cjs`, `csv`, `tsv`, `yaml`, `yml`, `toml` and `xml` are accepted
  too;
- nothing the host would run or grant: no `module`, `script`, `ui`, `tools`, `migrations` or
  `permissions` in the manifest;
- no screenshot, homepage or author link is needed. Its `README.md` shows the whole procedure.

Reviewers read `SKILL.md` and every file: a skill is instructions for an assistant, so what they say is
what it does.

- `202` `{"id": "<publication id>", "app_id": "...", "version": "...", "status": "pending"}`:
  the catalog's reviewers will look at it.
- `422` with a code and a message when the catalog's automatic checks refuse it at once (an
  invalid or unsigned package, a version already published, another publisher's app id...). The
  instance shows the message.
- `429` with a code and a message when the instance key is over its limits (ADR-0077), counted
  after the signature is checked: `rate_limited` (too many in the last 24 hours: 10 for a key with
  an accepted publication, 3 without, 1 after 5 refusals in 30 days), `too_many_pending` (5
  waiting for review, 2 without an accepted publication), `too_many_keys` (more than 3 new keys
  from one address in a day) or `queue_full` (more than 500 waiting in all, for keys without an
  accepted publication). The instance shows the message.

### `GET v1/publish/{id}`

Signed the same way. Only the instance that published it gets an answer (`404` otherwise).

```json
{"id": "...", "app_id": "org.example.notes", "version": "1.0.0", "status": "refused",
 "reason": "The screenshots show another app."}
```

`status` is `pending`, `accepted` (listed in the catalog) or `refused`, with the reviewers'
`reason`. The instance asks again at most once a minute per publication, when the person looks.
