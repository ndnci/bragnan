# Contributing to Bragnan

Thanks for helping. Bug reports, fixes, translations, docs and plugins are all welcome.

Before you start, read [AGENTS.md](AGENTS.md): it is the single source of truth for how the
repository works (architecture, commands and security rules). It applies to people and to AI
coding agents alike. Taking part means following the [code of conduct](CODE_OF_CONDUCT.md).
Security problems go through [SECURITY.md](SECURITY.md), never a public issue.

## Set up

Requirements: Docker with Compose, the Rust toolchain from `rust-toolchain.toml`, Node 24 and
pnpm 10.

```sh
make setup   # checks prerequisites, creates .env with random secrets, installs JS deps
make up      # PostgreSQL + pgvector for development
make dev     # API, worker and web app in watch mode
```

`make help` lists every target.

## Before you open a pull request

`main` is protected: every change goes through a pull request, which must pass the **CI ok**
check and is squash-merged by the maintainer, so the pull request title becomes the commit
message. A pull request from a fork runs every job, the browser end-to-end tests and a real
installation included: count about 25 minutes. The maintainers' own branches leave those two to
the run of their merge, and no version is published before that run has passed.

```sh
make fmt
make lint            # clippy -D warnings + ESLint
make test            # Rust unit + integration tests, JS tests
make sdk-generate    # when you changed the HTTP API
scripts/e2e.sh       # browser end-to-end tests (needs Docker)
```

- **One coherent change per pull request**, with its tests. A feature is done when a test proves
  it.
- **English everywhere** in the repository: code, comments, docs, commit messages. User-facing
  text goes in the translation catalogs (`packages/i18n/messages`); add the key to every language
  (English is the reference).
- **Commits** follow [Conventional Commits](https://www.conventionalcommits.org/):
  `feat(memory): …`, `fix(auth): …`, `docs: …`. The `commit-msg` hook (enabled by `pnpm install`)
  checks every local commit, and the **PR title** check checks the pull request title, which
  becomes the squash commit on `main`.
- **English everywhere** except the translation catalogs: code, comments, documentation and
  commit messages. `pnpm spellcheck` runs CSpell as CI does; a technical term goes into
  `.cspell/project-words.txt`, and text in another language on purpose (test samples, example
  apps) gets a `cspell:ignore` comment at the top of its file.
- **No mocks outside tests and demo mode**, and no placeholder UI: a feature that is not
  configured is shown as unavailable, with the reason.
- **Security rules are not negotiable** (see AGENTS.md): tenant isolation, deny-by-default tools,
  secrets never in logs or prompts, outbound requests through the SSRF guard.
- Never commit secrets, real personal data or `.env` files.
- Lasting design decisions get an ADR in `docs/architecture/adr/`.

## AI assistance

Using AI tools is welcome. Say how you used them, so that reviewers know what to look at:

- **In the pull request description**, the **AI assistance** section of the template is required:
  write `None`, or each tool **and model** you used and what it did, for example
  `Claude Code with Claude Opus 5.5: wrote the first version of the parser and its tests, which I
  reviewed.` The **PR title** check fails while the section is missing or empty.
- **In commits**, AI help is an `Assisted-by:` trailer, never `Co-authored-by:`. GitHub lists every
  co-author as a contributor of the repository, and a tool is not one. You do not have to write it
  by hand: tools such as Claude Code, Cursor, aider or GitHub Copilot add a `Co-authored-by` trailer
  with their name and model, and the `commit-msg` hook (enabled by `pnpm install`) turns it into
  `Assisted-by:` with the same name, for example `Assisted-by: Claude Opus 5.5`. A tool that adds
  nothing gets a line written by you, in the same form. The **PR title** check fails on an AI
  co-author trailer left in a commit; people who wrote a commit with you stay `Co-authored-by`.
- **You remain the author.** Read, understand and test everything the tool wrote before you open
  the pull request, as for your own code: the rules above (tests, security, English) apply to it.

## Translations

Catalogs live in `packages/i18n/messages`, one file per language. Keep placeholders such as
`{name}` unchanged; the i18n tests check that every language has every key.

The README is translated too (`README.fr.md` and the others), by a model: a correction by somebody who speaks
the language is welcome, straight in the file. Write in `README.md` first; a line before each section says
which English it was made from, and `node scripts/translate-readme.mjs` redoes only what is behind.

## License

By contributing, you agree that your contribution is licensed under the Apache License 2.0, as
section 5 of the license states. You keep your copyright. Please only contribute work you have the
right to share.
