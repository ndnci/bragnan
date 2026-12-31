# Contributing

Bug reports, fixes, translations, docs and apps are welcome. The rules for the repository are in
[CONTRIBUTING.md](../CONTRIBUTING.md) and [AGENTS.md](../AGENTS.md). They apply to people and AI
coding agents alike. Taking part means following the [code of conduct](../CODE_OF_CONDUCT.md).
Report security problems as [the policy](security/policy.md) says, never in a public issue.

## Set up

Docker with Compose, the Rust toolchain of `rust-toolchain.toml`, Node 24 and pnpm 10:

```sh
make setup   # prerequisites, .env with random secrets, JS dependencies
make up      # PostgreSQL with pgvector
make dev     # API, worker and web app in watch mode
make help    # every target
```

`make dev` builds the API and the worker, starts the three processes and ends on a summary: the
web app's address and, until the first administrator exists, the one-time setup link (a new one
at each start if needed). Their logs go to `target/dev-logs/`, which `make dev-logs` follows from
another terminal; the terminal of `make dev` shows only warnings and errors, or every line with
`make dev LOGS=1`.

`make dev` runs on your computer in demo mode: the offline model answers, and real models and
the code sandbox are off. An agent with a real model acts on whatever it can reach, and here that
would be your files and accounts.

### Real models: the dev VM

```sh
make dev-vm      # the same loop inside a disposable VM: real models allowed (http://localhost:3100)
make dev-vm-logs # follow its logs, from another terminal
make try         # Bragnan installed in the VM as on a server (http://localhost:3180)
make vm-shell    # a shell in the VM
make vm-stop     # stop it; everything in it is kept
make vm-destroy  # delete it; the next make try starts from scratch
```

The first command downloads [Lima](https://lima-vm.io) (a pinned release, checked) into
`.tools/`, creates the VM and installs Docker, gVisor, Rust and Node.js in it: count 5 to 10
minutes. On Linux it asks once to install QEMU with your package manager, and needs `/dev/kvm`;
on macOS nothing is needed; on Windows, run it in WSL 2.

- **Nothing is shared.** The VM sees no folder of your computer. Your checkout is copied in, one
  way (what git tracks or does not ignore; never `.git`, `.env` or `.agent`), and nothing comes
  back. `make dev-vm` copies your edits every 2 seconds.
- **Sized from your computer**: half the memory (4 to 8 GiB) and half the processors (2 to 8),
  a disk that grows up to 40 GiB. Below about 8 GiB of memory or 25 GiB free it refuses: use
  `make dev`, or the [all-in-one image](operations/all-in-one.md). `VM_CPUS`, `VM_MEMORY` and
  `VM_DISK` (GiB) choose other sizes, `make vm-status` shows them.
- **`make try` resumes**: the VM and the instance's data are kept, and only what changed is
  rebuilt.
- **The code sandbox is on** in `make dev-vm` and `make try`, with gVisor, as on a server
  installed by `install.sh`; `VM_SANDBOX=0` leaves it out, and
  `VM_WORKSHOP=1` also builds the workshop's image: `make try` turns the workshop on, and with
  `make dev-vm` you turn it on in Administration.

The server itself enforces this ([ADR-0037](architecture/adr/0037-dev-vm-and-real-model-guard.md)):
in development and demo modes outside the VM, real providers are listed but disabled with the
reason, and `BRAGNAN_SANDBOX_URL` is refused at start. Production and test modes are not affected.

### Your computer stays usable

Compiling Bragnan, its tests and its images can take more memory than a computer has. Every heavy
`make` target and script therefore goes through `scripts/guard.sh`:

- **one at a time**, whatever the checkout or the terminal: the next one waits for its turn;
- **within half of the computer**: at most half of the memory and half of the processors, with no
  swap and a low priority. With systemd, Linux enforces it: what goes over the limit is stopped
  alone, never your editor or your desktop. Elsewhere (macOS) the guard gives the jobs and the
  priority, and cannot limit the memory;
- **only when there is room**: a quarter of the memory (2 to 8 GiB) is left to everything else, and
  a command is stopped, with exit status 75, if memory gets short while it runs.

```sh
make guard-status                                # what a command would get now, and what is running
scripts/guard.sh run -- cargo test -p bragnan-db # the same limits for a command of your own
BRAGNAN_GUARD_JOBS=2 make test                   # fewer jobs at once, so less memory
```

`BRAGNAN_GUARD_MEMORY_MB` and `BRAGNAN_GUARD_CPUS` choose other limits, and `BRAGNAN_GUARD=0` turns
the guard off. It is off in GitHub Actions and in the dev VM, which have limits of their own.

## Before a pull request

```sh
make fmt && make lint && make test
make sdk-generate        # when the HTTP API changed
scripts/e2e.sh           # browser end-to-end tests
make test-install        # the installer, when deploy/ changed (needs make docker-build)
make test-update         # an older version published, updated to this one in one go (needs make docker-build)
```

- **One change per pull request**, with the tests that prove it.
- **English in the repository.** Interface text goes in the catalogs of `packages/i18n/messages`,
  in every language.
- **Conventional Commits.**
- **Lasting decisions get an ADR** in `docs/architecture/adr/`.
- **AI assistance is welcome and disclosed**: the description's **AI assistance** section names
  each tool and model used, and commits carry an `Assisted-by:` trailer instead of
  `Co-authored-by:` (the `commit-msg` hook converts it). See
  [CONTRIBUTING.md](../CONTRIBUTING.md#ai-assistance).

## This documentation

The site is built with VitePress from `docs/`:

```sh
make docs-dev   # live preview
make docs       # docs/.vitepress/dist
```

`reference/api-endpoints.md` is generated from the OpenAPI document when the site builds.
`DOCS_REPOSITORY_URL` turns links to source files into links to the repository, and
`DOCS_BASE` sets the path the site is served under. With `DOCS_REPOSITORY_URL` set, as in CI,
the build fails on any dead link. `BRAGNAN_DOCS_URL` and `BRAGNAN_INSTALL_URL` are the project's
own addresses (below); without them, pages show the GitHub ones. Only the home page and the quickstart are translated (into
French, under `fr/`); write other pages in English. The README has a file per language
(`README.fr.md`…), made from `README.md` by `node scripts/translate-readme.mjs` with the same key as
`make translate` below: it translates the sections that changed, and leaves the others as people corrected them.

The application itself is in the 22 languages of `crates/core/src/locale.rs`. A text is written in
English first, in `packages/i18n/messages/en.json` (and its `mobile` and `extension` folders) or
`crates/notify/messages/en.json` for the emails and notifications of the server; the tests refuse a
catalog where it is missing. `make translate` writes the missing texts of every language with
[translify](https://github.com/ndnci/translify) and a model of Vercel AI Gateway (your key in
`AI_GATEWAY_TRANSLATION_API_KEY`), and keeps those already there. It then reads the new ones once more
with the wording of each language in `packages/i18n/wording.json` (how people are addressed, the word
for a skill…): a correction that will come back belongs there. Read what it wrote: corrections by
people who speak the language are very welcome, straight in the catalogs. ADR-0084 says how a
language is added.

What a pull request changes for people is written in a file of its own, `changes/<topic>.md`, with pictures
when it shows on a screen ([ADR-0279](architecture/adr/0279-pictures-of-a-version.md)):

```sh
# Frames, arrows, a blur around what matters; the places in pixels, or from mark.ts with --marks
scripts/release-pictures.py mark menu-light.png out/menu-light.png --box 40,120,300,60
scripts/release-pictures.py upload --caption "The menu, with its new search" --after out/menu
scripts/release-pictures.py check
```

`upload` needs `gh` and the right to write in the repository. It makes the pictures public for good: fictional
data only. Without that right, put your pictures in the description of the pull request, and the maintainer adds them.

The screenshots of the README and this site are real screens of a fresh demo instance with
fictional data, in English, light and dark, taken by GitHub Actions and stored on the
[`screenshots` branch](https://github.com/ndnci/bragnan/tree/screenshots), kept as a single commit
so that the history does not grow with images. The **Screenshots** workflow runs when the web
application, its English texts or the capture scripts change. Besides the named screens of the
README, it captures every screen of the menus, every tab in it and every view of a control marked
`data-views` (`screen-*` files). They are read from the page, so a new screen, tab or view is
captured without changing the capture. Mark with `data-views` a control that switches between views
of a screen, as opposed to one that changes a setting, which the capture must not touch; mark with
`data-tour="skip"` a menu item the capture must not open, such as signing out.

The same commit gives the same images: the clock is fixed (`apps/web/screenshots/time.ts`), and what
the universe around the sphere shows gets an id made from its kind and its name (`ids.ts`), since a
planet's place comes from its id. A screen shown as changed is a screen the pull request changed.

- on a pull request, the description says how many screens were captured and shows those that are
  new or changed: before, after, and the pixels that differ in red. A change below the noise of
  anti-aliasing is not shown. When the pull request changes interface files but no captured screen
  differs, it names those files: what they change is not reached yet, so add the step that opens
  it in `apps/web/screenshots/`. These images are uploaded to the pull request as attachments by
  a machine account (the `SCREENSHOTS_UPLOAD_TOKEN` secret, ADR-0058), so they stay after the
  merge; when that token is missing or expired, the description says so;
- after a merge to `main`, `current/` gets the new images and the site is published again. When
  the pull request's branch was up to date, its captures are reused instead of being taken again.

Nothing is committed to `main` by these workflows. `sh scripts/screenshots/fetch.sh` copies the
current images into `docs/public/screenshots/` (ignored by Git) to preview the site.

The same run records the instance's answers for the **static demo** under `demo/` of this site
(ADR-0047): `demo-data.json` goes to the `screenshots` branch with the images, and the Docs
workflow builds the web app around it. To try a recording locally, after `scripts/screenshots.sh`:

```sh
cp apps/web/screenshots/.results/demo-data.json apps/web/public/
pnpm --filter @bragnan/maps files
cd apps/web && BRAGNAN_DEMO_BUILD=1 pnpm exec next build
mkdir -p ../../.demo-site && rm -rf ../../.demo-site/demo && cp -R out ../../.demo-site/demo
python3 -m http.server -d ../../.demo-site 8000   # then open http://localhost:8000/demo/
```

## Releasing

Versions follow [Semantic Versioning](https://semver.org): the HTTP API, the run events and the
other formats in [Protocols and versions](reference/protocols.md) only change incompatibly in a
new major version (`feat!:` or a `BREAKING CHANGE:` footer in the commit). Releasing takes one
command and one push; everything after the push is automatic:

1. `make release-prepare VERSION=1.2.0` sets the version in the Rust workspace, the JavaScript
   packages, the phone app and the OpenAPI document, gathers the files of `changes/` in the changelog
   and makes the version's section of them. It names those without a picture. It commits, tags and pushes nothing; it prints the
   commands to run once the changes are reviewed (commit, annotated tag `v1.2.0`, push).
2. Pushing the release commit and the tag starts the workflows, and the release is out when
   they finish. **Release** and **Images** first wait for the full run of **CI** on the tagged
   commit, end-to-end tests and installation included, and publish nothing if it did not pass
   ([ADR-0131](architecture/adr/0131-short-pull-requests-full-merges.md)): the tag can be pushed as
   soon as the release commit is on `main`.
   - **Release** builds the release files with `scripts/release-assets.sh` (the installer and the
     templates with the version and addresses filled in, the deployment bundle, the browser
     extension), lists them in `SHA256SUMS`, signs that list with Sigstore, attests every file's
     provenance, and publishes the GitHub release with notes from `scripts/release-notes.sh`:
     the changelog section, the commits by kind, and how to install and check the files.
   - **Images** builds the container images for amd64 and arm64, tags them `x.y.z`, `x.y` and
     `latest`, and signs them. Every push to main also publishes `edge` images.
   - **Docs** publishes this site from the release commit on main (and from every push to main
     that changes it).
   - **Screenshots** takes the README's screenshots again from the new version and commits them
     to main when they changed.

A release whose workflow failed can be redone without moving its tag: run **Release** by hand
with the tag. A tagged commit that has no full run of **CI** (an older tag, a commit of a branch
that has none) gets one with `gh workflow run ci.yml --ref <tag>`.

### The project's addresses

Two short addresses stand in front of GitHub, and both cost nothing to serve:

- **`https://get.bragnan.com`** is a Cloudflare redirect rule (free plan): a `302` to
  `https://github.com/ndnci/bragnan/releases/latest/download/install.sh`. GitHub serves the file,
  and `latest` follows each release, so nothing changes at release time. The proxied DNS record
  behind it, `get`, points nowhere (`AAAA 100::`).
- **`https://docs.bragnan.com`** is this site's custom domain on GitHub Pages: a `CNAME docs` to
  `ndnci.github.io`, not proxied, so that GitHub issues its certificate. The domain is verified
  for the organization (a `_github-pages-challenge-ndnci` TXT record that stays), and the old
  `ndnci.github.io/bragnan` addresses redirect to it.

The repository variables `BRAGNAN_INSTALL_URL` and `BRAGNAN_DOCS_URL` hold them. The Docs,
CI and Release workflows pass them to the site, the release files (`scripts/fill-template.sh`)
and the notes. Every page that leads with the short address also gives GitHub's, for when it
does not answer. Whoever controls the domain controls what the short address serves: the
registrar and the Cloudflare account need two-factor sign-in, and the domain stays locked at
the registrar. The images stay on `ghcr.io`, and the installer still checks itself against the
release's `SHA256SUMS` on GitHub.

`make test-release` checks all of this locally without publishing anything: the release files
(complete, filled, reproducible), the notes, and the version bumps in a throwaway clone. CI runs
it on every change.

