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
