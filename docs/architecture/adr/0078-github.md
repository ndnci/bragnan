# ADR-0078: GitHub

Status: Accepted · Date: 2026-12-18

## Context
People keep their code, notes and projects on GitHub and want their assistant to read a
repository, propose a change as a pull request, answer an issue, react when something happens
there, and keep the apps it writes for them (ADR-0047) somewhere they own. Self-hosted tools that
connect to GitHub usually ask each administrator to register an OAuth or GitHub App by hand
(names, URLs, permissions, keys copied between two sites), and then handle organizations badly:
one app per organization, or a personal token with access to everything.

GitHub offers three ways in: personal access tokens (long-lived, too broad, typed by hand),
OAuth apps (a token with the person's full reach, no per-repository choice) and GitHub Apps
(fine-grained permissions, installed on an account or organization with the repositories the
owner picks, short-lived tokens). A GitHub App can be registered from a *manifest*: Bragnan posts
a description of the app to GitHub, the administrator confirms it there, and GitHub hands the app's
credentials back once, through a code that can be exchanged within an hour.

## Decision
- **One GitHub App per instance, created from a manifest** (Administration, GitHub). The
  administrator chooses the owner (their own account or an organization, typed) and the name
  (GitHub allows 34 characters, unique on GitHub; Bragnan proposes `Bragnan <host>`). The manifest
  is posted by the browser: the web app's policy only allows forms to its own origin, so the API
  answers `GET /api/v1/admin/github/manifest` with a small page of its own (`form-action` limited
  to GitHub, one script allowed by its nonce that submits the form at once, `frame-ancestors
  'none'`, no referrer) holding the form and a **Continue on GitHub** button for browsers that
  run no script. The page records a single-use attempt (only the hash of `state` is kept, one hour,
  bound to the administrator who started it). GitHub sends the browser back to
  `/api/v1/github/manifest/callback`; Bragnan exchanges the code
  (`POST /app-manifests/{code}/conversions`) and keeps the app's id, slug, client id and owner in
  `github_apps`, with the client secret, the webhook secret and the private key sealed by the vault
  (purpose `github.app`, in the rotation list). Every member can read the row's public part (to
  connect); only administrators write it. Removing it in Bragnan removes every connection, and the
  screen links to GitHub's page to delete the app there.
- **The app is public and asks the least it needs**: metadata read, contents, pull requests and
  issues write; events push, pull request, issues and issue comment (installation events come
  anyway). No administration permission, so Bragnan can never create, rename or delete a
  repository: the person creates one on GitHub and adds it to the installation. Being public lets
  every member install the one app on their own account and on organizations they manage, with
  the repositories they pick on GitHub's own page: any number of accounts and organizations, no
  app per organization.
- **A person connects with a user access token**, not with installation tokens: the web flow with
  PKCE (S256) and a single-use `state` (ten minutes, bound to the person), to the app's callback
  `/api/v1/github/callback`. The token acts *as the person*, so it reaches only what both the app's
  installations and the person can reach: a member of an organization never gets, through Bragnan,
  a repository they could not open on GitHub. Tokens (8 hours) are renewed with the refresh token
  under a row lock, since GitHub rotates it and refuses a used one; a refused refresh marks the
  connection for a new sign-in. Disconnecting revokes the token at GitHub
  (`DELETE /applications/{client_id}/token`). Tokens are sealed (purpose `github.tokens`) and never
  logged, returned, put in prompts or events.
- **Installations are never trusted from a URL.** GitHub's documentation warns that the setup
  address can be called with a forged `installation_id`. After an installation, Bragnan ignores
  the parameter and lists the installations the person's own token can see
  (`GET /user/installations`, then the repositories of each), and keeps that list with the
  repository ids per person (`github_installations`, row-level security). It is listed again when
  the person opens the screen, after an hour, and when GitHub says the installation changed.
- **Agent tools** (deny by default, ADR-0006): `github_repos`, `github_read` (a file or a
  folder), `github_search` (code, inside one repository) are low risk and their results are outside
  content (data, never instructions). `github_commit` (files written or removed on a branch, made
  from the default branch when it does not exist; never the default branch itself),
  `github_pull_request` and `github_comment` are sensitive: the person approves them. Commits go
  through the Git Data API (blobs, tree, commit, then a fast-forward of the branch), no git
  binary, no force.
- **Apps on GitHub**: a draft (ADR-0047) can be linked to a repository the person can write to and
  a branch. Each new revision of the draft becomes one commit whose tree is exactly the draft's
  files, pushed by the worker within a minute (and on **Push now**). If the branch moved on GitHub
  since Bragnan's last push, nothing is pushed and the draft says so, until the person chooses to
  push on top of it. An empty repository gets its first commit through the contents API, since the
  Git Data API refuses empty repositories. A draft holding a line that looks like a secret (the
  same check as before publishing) is never sent: a repository may be public and its history
  keeps everything. A failed push is tried again with a growing delay, or after six hours when
  the person has to act (a new connection, access to the repository); a new revision is tried at
  once.
- **Webhooks** (`POST /api/v1/github/webhook`), active only when the public address is HTTPS and
  not local; otherwise the screen says why. The app is found by
  `X-GitHub-Hook-Installation-Target-ID`, the body (2 MiB at most) is checked against
  `X-Hub-Signature-256` with the app's secret in constant time, and a delivery id seen in the last
  three days is answered without doing anything again. An event reaches the people who linked
  that installation *and* whose last listing holds that repository: never a repository they
  cannot see. It becomes an automation event (`github.push`, `github.pull_request`,
  `github.issue`, `github.comment`, filters on `repository` and `action`) in the person's own
  space; titles and texts from GitHub stay data. A notification is made only when it concerns the
  person: a review asked of them, an issue or pull request assigned to them, their `@login`
  mentioned, or an installation removed or suspended. These notifications have a subject of their
  own in the inbox (ADR-0068), so a person can take GitHub as a daily digest or keep it silent;
  their links in emails and pushes lead into Bragnan, which opens the issue or pull request on
  GitHub.
- **Tests run against a stand-in GitHub** (`bragnan_github::testing`), built from the documented
  requests and answers; `BRAGNAN_GITHUB_URL` and `BRAGNAN_GITHUB_API_URL` move GitHub only
  outside production.

## Consequences
- An administrator sets GitHub up in two clicks and a confirmation on GitHub, with nothing to copy.
- Organizations need no extra setup: an owner installs the same app on them.
- Bragnan cannot create repositories; the person makes one on GitHub first. This is the price of
  not asking for the administration permission, which would also allow deleting repositories.
- A repository added to an organization's installation reaches the people of that organization at
  their next listing (at most an hour, or at once when they open the screen).
- Changes made on GitHub to a repository a draft pushes to are not brought back into the draft.
