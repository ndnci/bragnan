# ADR-0032: Apps written by the assistant

Status: Accepted · Date: 2026-12-10

## Context
The specification asks that the assistant can create an app on request:
- it generates the app's tests and screenshots and tests the app in the sandbox;
- it offers a local install;
- it submits the app for publication only with the person's explicit agreement;
- nothing publishes secrets or private code on its own.

Apps are Rust compiled to WebAssembly with an optional sandboxed interface (ADR-0018). Building
one needs a Rust toolchain, which neither the server nor the worker has. Neither may run a host
shell or reach the container engine. Registries already exist for signed submissions and their
review (ADR-0020).

## Decision

### Drafts
`app_drafts` holds an app the assistant is writing (owner-only RLS, at most 20 per person):
- its text files (1 MB in all, 100 files) and a revision bumped by every change;
- the report of its last build, and the package that build made;
- the submission it led to, if any.

Paths are checked:
- `manifest.json`, and `src/<name>.rs` in lower case;
- `ui/`, `migrations/`, `icon.svg`, `LICENSE`, and `preview.json` (sample data, not packaged);
- the text extensions an app may hold.

The module, the interface bridge and the screenshots are reserved: only the build makes them.

The assistant's tools:

| Tool | Risk | Does |
| --- | --- | --- |
| `app_authoring_guide` | low | Returns the guide: workflow, files, SDK, manifest, interface, an example |
| `app_draft_write` | low | Creates a draft, or writes whole files by path and removes the paths listed in `remove` |
| `app_draft_read` | low | Lists drafts, or reads one with its last build |
| `app_draft_build` | low | Builds, tests and checks the latest revision (below) |
| `app_draft_install` | critical | Installs the built draft for the person, with the permissions they accept |
| `app_draft_submit` | critical, sends out | Submits the built draft to this instance's registry |

Critical tools ask every time, whatever the person's rules. The submit tool also needs the
instance to serve a registry. Since ADR-0046 the assistant writes apps in JavaScript, with no
sandbox build; the build below is for apps in Rust only.

### Builds in the sandbox, offline
The controller (ADR-0025) gets a third kind of container, from `BRAGNAN_SANDBOX_BUILD_IMAGE`:
- **The image**: the Rust toolchain with the `wasm32-unknown-unknown` target, the app SDK, and its
  dependencies vendored (`serde`, `serde_json`). It also holds a fixed `Cargo.toml` and
  `Cargo.lock`, and a warm build cache.
- **Inputs**: only the draft's `src/*.rs` files. There is no build script, no other crate and no
  network (asked for network, the controller refuses).
- **Steps**: `cargo test`, then `cargo build --release` for WebAssembly, under a four-minute time
  limit. Exit codes tell the compile, test and module stages apart.
- **Limits**: its own memory, CPU and work-directory limits, more than a run's, with the same
  lockdown otherwise (read-only root, no capabilities, gVisor when available).

The worker turns the outcome into a build report:
- the test output and the compiler messages, trimmed;
- screenshots;
- the registry's automatic checks (ADR-0020) on the assembled package, except the publisher
  signature, which comes at submission.

The report is saved only if the draft did not change during the build. The assistant reads it,
fixes the draft and builds again.

### Screenshots
The browser image renders the interface offline:
- The interface's files are served from a fake origin; any other request is aborted.
- Each tool the page calls answers with sample content from `preview.json`.
- An app without an interface is shown by an answer that uses it (a question, the tool, a text in
  Markdown), written in `preview.json` and drawn by the host: the draft gives no HTML.
- Up to four screens can be taken: theme, locale and size.

Without a browser image, builds still test apps but take no screenshots. Publishing then fails
the screenshot check.

### Installing for oneself
A built draft installs as a private package:
- version `X.Y.Z-draft.N`, with `source = 'draft'`;
- `app_packages.owner` set to its author, and an index unique per owner;
- RLS hides it from everyone else, administrators included.

It reuses the normal install path, with its permission review. Installing again switches the
installation to the new draft version and removes draft packages no installation uses. The
person installs from Apps → Drafts, or approves the assistant's critical call.

### Publishing only on purpose
Each person has a publisher key (Ed25519, `app_publisher_keys`):
- it is made on first use;
- its private half is sealed in the vault (purpose `app.publisher_key`, rewrapped with the
  others);
- its creation is audited.

A submission:
- signs the built package with that key;
- goes through the registry submission of ADR-0020, so administrators review it before anything
  enters the signed index;
- needs explicit confirmation: `confirm: true` in the API, a "reviewed" checkbox in the interface,
  and a critical approval for the assistant;
- is refused while a file line looks like a secret, and while the registry's checks fail (licence,
  screenshot, link to the author or project).

Secret detection uses the redaction heuristics on quoted strings and long words, so ordinary code
does not trip it. The guide tells the assistant never to put secrets or the person's data in an
app: keys are declared in `permissions.secrets` and entered by the person in Bragnan.

The person can also download the signed package, to submit it to another registry.

## Consequences
- People get apps that fit them without leaving Bragnan. They read the code before installing or
  publishing it, and a draft cannot reach anyone else without its author's approval and a
  registry review.
- The build image is large (about 1.2 GB) and opt-in. Apps written this way can only use the SDK
  and `serde`; richer dependencies would need a curated, vendored set in the image.
- Builds take a run slot and up to four minutes; a person has at most 20 drafts.
- Submitting through this instance only reaches its own registry. Other registries take the
  downloaded package.
