# ADR-0065: The Apps screen, package format 2 and the app catalog

Status: Accepted, amends [ADR-0018](0018-apps.md), [ADR-0020](0020-app-registries.md) and
[ADR-0032](0032-agent-authored-apps.md) · Date: 2027-02-01

## Context
Apps were spread over four views (Apps, Drafts, Skills, Publish) with separate lists for "your
apps" and "available", plus a Registries card where administrators typed URLs and keys. People
did not find what they could do with an app, members could not ask for one, and the assistant
wrote apps that already existed elsewhere. Packages said nothing about the Bragnan versions they
work with, had no long description and no categories, so no catalog could present them well.

The project runs one public catalog (another repository). Instances must be able to search it,
install from it and publish to it, without the instance ever trusting the network more than a
signature, and without a domain written in the code. A fork or a company may run its own.

## Decision

### One Apps screen
- **Apps** lists one card per app, whatever its state: installed, on this instance, in the
  catalog, or the person's draft. Search, one category, and the filters All, Installed, Updates.
- A card shows the icon, up to three categories, the name, the description, its state and the
  actions **the server decided** (`install`, `update`, `enable`, `disable`, `request`,
  `requested`, `publish`, `in_review`), so every client offers the same ones.
- A card opens the app's page: cover, icon, README (Markdown, rendered without HTML or images),
  screenshots (ten at most), versions with each one's notes from the changelog, permissions, and
  for an installed app its settings; for the person's draft its files and build; for
  administrators the members' requests.
- **Skills** get their own menu entry. **Administration → Apps** holds the install policy, Python
  apps (ADR-0049) and the packages and blocks of the instance. The Registries card and the Publish
  view are gone.

### Package format 2
- `schema: 2` adds `kind` (`app` by default; `skill` and `extension` reserved: such packages are
  read but not installed yet), `bragnan` (a semver range of Bragnan versions, required),
  `categories` (up to three codes from a fixed list, translated by the interface), `cover`,
  `changelog` (Markdown with `## [x.y.z] - date` sections) and a required `README.md` (UTF-8,
  256 KB at most). Screenshots are capped at ten.
- Schema 1 packages stay readable and installable; a schema 1 manifest using a field of format 2
  is refused rather than half read.
- The `bragnan` range is checked (pre-release tags ignored) before every install and update, on
  the instance's own packages and the catalog's: an app that does not fit is listed, marked, and
  cannot be installed.
- Publishing to the catalog needs format 2, at least one category and the existing publish checks.

An app whose identifier has to change names the former one (`replaces`, added in 0.10). The instance
offers it as an update of that one: the install, its secrets and its data move to the new identifier in
one step, new permissions are accepted as for any update. Only the publisher key that signed the
former package can do it, and the last part of the identifier stays, since tools, permissions and
automations carry it. A copy under a second identifier was the other way: people would have had two
apps, and their data in the one they no longer open.

### The catalog and its trust
- The contract is [App catalog API](../registry-api.md) (`v1/`): search with paging and a list
  of ids, an app's page with its versions, package download, pictures, signed publication and its
  status. The client is `bragnan_apps::remote`; a fake catalog for tests and development is behind
  the `fake-registry` feature, never in a release build.
- An instance reads **one** catalog: `BRAGNAN_APP_REGISTRY_URL` and `_PUBLIC_KEY`, else the one
  given at build time by `BRAGNAN_DEFAULT_APP_REGISTRY_URL` and `_PUBLIC_KEY` (`option_env!`, set
  by the image build from repository variables). The built-in key is never used for another URL.
  The interface never offers to change it.
- The catalog signs an **attestation** per version, `bragnan-catalog/1\n{id}\n{version}\n
  {checksum}\n{size}\n{signer}`, with its Ed25519 key. A download is used only when the
  attestation verifies and the package has exactly that checksum, size, publisher signature, id
  and version. The listing itself is not trusted: only what is attested is installed.
- Everything goes through the egress guard (public addresses only in production), with no
  redirects and size limits; pictures of the catalog are proxied by the instance, which checks
  their type, so the browser never talks to the catalog.

### Who installs
- An app already on the instance can be installed by every person, for themselves.
- Bringing a new app (or a new version) from the catalog onto the instance is for administrators.
  Administration → Apps can let members do it too, up to a limit of different apps the members
  bring (10 by default; new versions of an app already there do not count). The bragnan `Scope`
  holds no workspace, so "per workspace" is per tenant, whose workspaces share the instance's
  catalogue. The limit and the right are enforced in a `SECURITY DEFINER` function
  (`app_member_add_package`), not only in the API.
- A member who may not bring an app **requests** it, with a note: administrators are notified
  and see the requests on the app's page; installing the app or declining settles them and tells
  the members.
- Installs stay per person (ADR-0018): the install row, the data files, the tools offered to the
  assistant, the secrets and the settings of one person never reach another, which the API tests
  prove, including after one of them disables or uninstalls the app.

### Publishing
- A draft (ADR-0032) is published to the catalog after the person confirms they read its files:
  the package is signed by their publisher key as before, and the request by the **instance
  identity key**, `bragnan-publish/1\n{METHOD}\n{path}\n{timestamp}\n{nonce}\n{sha256 of the
  body}`. The catalog's reviewers accept or refuse it; the instance follows the status and the
  card shows it.

### New versions

Twice a day the instance asks the catalog for the newest version of the apps and skills people use,
and tells each person once for each version, when they can take it: the instance has it, or they may
bring it. Nothing for an app that is turned off or kept at its version. The window of an update shows
the notes of every version it goes through and only the permissions it adds. A catalog that does not
answer is tried a limited number of times (ADR-0127).

### The assistant
- `app_catalog_search` (read), `app_catalog_install` (critical: the person approves the
  permissions shown in the approval) and `app_draft_publish` (critical, external) replace
  `app_draft_submit`. The system prompt asks to search the catalog first and offer an existing app
  before offering to write one. None of them is offered when no catalog is configured.

## Consequences
- People see every app in one place with the one action that fits; members can ask instead of
  being stuck; administrators decide once for everyone.
- App authors write a README and say which Bragnan versions they support; an update of Bragnan
  can no longer silently break an installed app at install time.
- The instance-served registries of ADR-0020 (`BRAGNAN_APP_REGISTRIES`, `BRAGNAN_REGISTRY_KEY`)
  remain in the API and CLI but have no interface. Removing them, or turning them into the
  catalog contract, is left for a later decision.
- The catalog is responsible for refusing a replayed publish request (the nonce and timestamp are
  signed; the instance cannot check that a nonce was used once).
- Skill and extension packages need their own install paths before the catalog can offer them.
