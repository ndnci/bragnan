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

## Before a pull request

```sh
make fmt && make lint && make test
make sdk-generate        # when the HTTP API changed
scripts/e2e.sh           # browser end-to-end tests
make test-install        # the installer, when deploy/ changed (needs make docker-build)
```

- **One change per pull request**, with the tests that prove it.
- **English in the repository.** Interface text goes in the catalogs of `packages/i18n/messages`,
  in every language.
- **Conventional Commits.**
- **Lasting decisions get an ADR** in `docs/architecture/adr/`.

## This documentation

The site is built with VitePress from `docs/`:

```sh
make docs-dev   # live preview
make docs       # docs/.vitepress/dist
```

`reference/api-endpoints.md` is generated from the OpenAPI document when the site builds.
`DOCS_REPOSITORY_URL` turns links to source files into links to the repository, and
`DOCS_BASE` sets the path the site is served under. With `DOCS_REPOSITORY_URL` set, as in CI,
the build fails on any dead link. Only the home page and the quickstart are translated (into
French, under `fr/`); write other pages in English.

The screenshots in `docs/public/screenshots/` (README and this site) are real screens of a fresh
demo instance with fictional data, in light and dark. After a visible change to those screens,
take them again with `make screenshots` and commit the pictures.

## Releasing

Versions follow [Semantic Versioning](https://semver.org): the HTTP API, the run events and the
other formats in [Protocols and versions](reference/protocols.md) only change incompatibly in a
new major version (`feat!:` or a `BREAKING CHANGE:` footer in the commit). A maintainer releases
in three steps, and nothing is published before the last one:

1. `make release-prepare VERSION=1.2.0` sets the version in the Rust workspace, the JavaScript
   packages, the phone app and the OpenAPI document, and turns the changelog's **Unreleased**
   section into the version's section. It commits, tags and pushes nothing; it prints the
   commands to run once the changes are reviewed (commit, annotated tag `v1.2.0`, push).
2. The tag starts two workflows. **Images** builds the container images for amd64 and arm64 and
   signs them. **Release** builds the release files with `scripts/release-assets.sh` (the
   installer and the templates with the version and addresses filled in, the deployment bundle,
   the browser extension), lists them in `SHA256SUMS`, signs that list with Sigstore, attests
   every file's provenance, and opens a **draft** release with notes from
   `scripts/release-notes.sh`: the changelog section, the commits by kind, and how to install
   and check the files.
3. Read the draft and publish it. Publishing also publishes this documentation site.

`make test-release` checks all of this locally without publishing anything: the release files
(complete, filled, reproducible), the notes, and the version bumps in a throwaway clone. CI runs
it on every change.

