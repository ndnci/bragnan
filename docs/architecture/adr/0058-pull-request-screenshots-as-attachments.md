# ADR-0058: Pull request screenshots as attachments

Status: Accepted, amends [ADR-0047](0047-static-demo.md) (where a pull request's capture is kept
for reuse) · Date: 2026-12-14

## Context
The Screenshots workflow shows, in a pull request's description, the screens it adds or changes:
before, after and the pixels that differ. The images were stored in `pr-<n>/` on the `screenshots`
branch and linked by their `raw.githubusercontent.com` address. That branch is kept as a single
commit so that it never grows, and a preview was removed once its pull request was closed. So
every merged or closed pull request showed broken images: its review history lost the pictures it
was reviewed with.

Keeping previews on the branch longer only trades this for size: a preview held every capture
(about 10 MB), and a plain `git clone` of the repository fetches that branch too.

GitHub CLI 2.99.0 (September 2026) added `--attach` to `gh pr create`, `gh pr edit` and
`gh pr comment`. It uploads an image the way dragging it into the editor does: the file is stored
by GitHub with the pull request, under `github.com/user-attachments/assets/…`, outside every
repository. The upload endpoint accepts only a user's token (OAuth, classic or fine-grained
personal access token) with write access to the repository. It refuses every GitHub App
installation token, the workflow's `GITHUB_TOKEN` included, with a 404; GitHub calls this intended
for now (cli/cli#14309). We checked both in a workflow run.

## Decision
- **Pull request previews are attachments.** `publish.py pr` compares the captures with `current/`
  of the `screenshots` branch, read only, and writes the images of the new and changed screens
  (after, and before and difference for the changed ones) into a folder of the run, with the
  section that refers to them by relative paths (`![after: name](./after/name.png)`). `pr-body.py`
  replaces the section in the description and runs `gh pr edit --attach`, which uploads the images
  and rewrites each path to the uploaded address, at most 50 files a command. It then shows each
  image at a fixed width (`gh` rewrites Markdown references only, not HTML ones). Unchanged screens
  are named, never uploaded. Nothing is stored on the branch for a pull request.
- **A machine account uploads.** The `SCREENSHOTS_UPLOAD_TOKEN` secret holds a classic personal
  access token of a dedicated machine account (`ndnci-bot`) that is an outside collaborator with
  the Write role on this repository only, never in a bypass list of `main`'s protection. Scopes:
  `public_repo` (the upload, the edit) and `read:org` (read only: `gh pr edit` reads the pull
  request's team reviewers). A classic token, because an outside collaborator cannot use a
  fine-grained token on an organization's repository. It expires and is renewed by the maintainer.
- **Only the publishing workflow sees it.** "Publish screenshots" runs on `workflow_run` from
  main's code and never executes a pull request's code; it only reads the PNG files of the capture
  artifact, as before. The token is given only to the step that edits the description.
- **Failures are shown, not hidden.** Without the secret, or when an upload fails (an expired
  token), the section shows a dash for each image and says how many were not shown and why; the
  run warns.
- **Reuse after a merge (amends ADR-0047).** When `main`'s tree is the tree a pull request was
  last captured at, the capture on `main` reuses that run's artifact (kept 7 days), with the static
  demo's recording, instead of `pr-<n>/after` on the branch. Only a run of a branch of this
  repository is reused, never a fork's.
- **The branch keeps `current/` only**: the screens of `main` for the README, the documentation
  site and the static demo, as before. The publishing run on `main` drops any `pr-*` folder an
  older run left.

## Consequences
- A pull request keeps its pictures after it is merged or closed, for as long as GitHub keeps the
  pull request, and the repository's clones no longer carry previews.
- Each run uploads only what changed since `main`. Uploads cannot be deleted through the API:
  a pull request pushed many times leaves earlier uploads that nothing refers to, stored by GitHub.
- Previews depend on one secret and one account. If GitHub later accepts installation tokens, the
  workflow's own token replaces them and the account is removed.
- Images of a fork's pull request are uploaded by the machine account. They are the same PNG
  files that were published to the branch before, read as data and never executed.
