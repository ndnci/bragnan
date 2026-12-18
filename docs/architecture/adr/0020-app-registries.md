# ADR-0020: App registries — a signed index, reviewed submissions, any number of registries

Status: Accepted, amended by [ADR-0065](0065-apps-catalog-and-package-format-2.md) (no interface; the app catalog replaces it) · Date: 2026-12-09

## Context
ADR-0018 lets administrators add app packages they downloaded themselves. People also need a way
to find apps, and app authors a way to reach every instance, without each administrator vetting
each package alone and without one central service everyone must trust. The specification asks
for a configurable compatible registry, a community submission workflow with review before
publication, and forbids pretending an official service is already online.

## Decision

### Protocol (schema 1)
- A registry is a base URL and an Ed25519 public key. Under the URL:
  - `index.json`: `{schema, name, serial, generated_at, apps: [{id, name, description, author,
    license, homepage, versions: [{version, checksum, size, signer, api, permissions, tools,
    has_ui, published_at, path}]}]}`, unknown fields refused;
  - `index.json.sig`: the Ed25519 signature of the exact `index.json` bytes, in base64;
  - `packages/<checksum>.bragnan`: each listed package.
- Static files are enough, so a registry can be any web server (`bragnan app registry-build`
  writes such a folder) or a Bragnan instance (below).
- Readers verify the signature before parsing, then the shape (ids, semantic versions, checksums,
  keys, `path` exactly `packages/<checksum>.bragnan`, sizes within the package limit), and refuse
  an index whose `serial` is lower than the last one they accepted: an old index cannot be replayed
  to bring back a version the registry removed.
- A downloaded package must have the size, checksum, publisher key and version the index lists.

### Reading registries
- `BRAGNAN_APP_REGISTRIES` lists `<base URL>|<public key>` pairs; none by default. HTTPS only,
  except a loopback address outside production. Fetches go through the egress guard (public
  addresses only in production), with size limits (4 MB index, the package's listed size).
- Administrators refresh a registry on demand (Apps → Registries). The verified index is kept in
  `app_registry_state` with its serial; a failed refresh records why (`unreachable`,
  `too_large`, `bad_signature`, `invalid_index`, `stale_index`) and keeps the last good index.
- "Add to catalogue" downloads one version, checks it against the index and adds it with
  `source = 'registry'` and the registry URL. It is trusted because a registry the administrator
  configured vouches for that exact content, even if its publisher key is not in
  `BRAGNAN_APP_PUBLISHER_KEYS`. The instance's blocks still apply, and people still review
  permissions when they install or update.
- Nothing is added automatically: a registry suggests, the administrator decides.

### Serving a registry
- An instance serves one when `BRAGNAN_REGISTRY_KEY` (or `_FILE`) holds an Ed25519 private key
  from `bragnan app keygen`; `BRAGNAN_REGISTRY_NAME` names it. The index, its signature and
  published packages are public under `/api/v1/registry/`.
- **Submissions** (`registry_submissions`): any signed-in person sends a package with notes for
  the reviewers (web or `bragnan app submit` with an API token). The exact bytes are kept.
- **Automatic checks**, run at submission and again before publishing: publisher signature
  (required), screenshots and a link (required), licence file (warning), the WebAssembly module
  compiles, version newer than everything this registry published for the app, same publisher key
  as earlier versions (an app id cannot be taken over by another key), permissions that reach
  outside (network, secrets, external tools: warning for the reviewer), blocks on this instance,
  size. A failed check stores the submission as `rejected` with the checks, so the author sees
  what to fix.
- **Review**: instance administrators see the queue, the checks, the permissions (with what is new
  since the last published version), the screenshots, readable documents and every file with its
  digest. They publish, or reject with a reason; they can later unpublish a version with a reason.
  The submitter can withdraw a pending submission (`app_registry_withdraw`, the only way they can
  change a row). One live submission per app version.
- Publishing or unpublishing rebuilds and signs the index in the same transaction, with the next
  serial (`registry_index` keeps the exact served bytes and signature). At start-up the index is
  re-signed when the key or name changed.
- Reviewers are notified of new submissions, submitters of each decision (in their language);
  everything is audited (`registry.submitted|published|rejected|withdrawn|unpublished`, with
  `self_review` when an administrator decides on their own submission).

### Official registry
- None is configured or assumed by default. A project-run registry is just an instance (or a
  static folder) with its own key; instances opt in by adding its URL and key.

## Consequences
- Anyone can run a registry (a club, a company, the project) and instances can read several.
- Trust is explicit and per instance: a registry key, then the instance's own blocks and each
  person's permission review. Unpublishing stops new installs from that registry; stopping an
  installed version still needs a block on each instance.
- Registry packages are signed twice: by their publisher (who wrote it) and, through the index,
  by the registry (that it was reviewed).
