# ADR-0064: Updates and optional services through the self-hosting platform

Status: Accepted · Date: 2026-12-17

## Context
On Coolify, Dokploy and OpenShip, a version was written in the template: updating Bragnan meant
editing a Compose file by hand. Administrators expect a button. Bragnan has no Docker socket and
never will (AGENTS.md), but these platforms have an API that can change a variable and deploy
again, with a token an administrator makes.

What each one allows was read in its source and documentation: Coolify 4.7.12, Dokploy 0.31.12,
OpenShip 2.1.2.

| | Coolify | Dokploy | OpenShip |
|---|---|---|---|
| Version | variable `BRAGNAN_VERSION` | variable `BRAGNAN_VERSION` | tag of each Bragnan image |
| Optional services (Compose profiles) | yes | yes; a service turned off keeps running | no: the format has none |
| How it is recognised | it adds `COOLIFY_RESOURCE_UUID` | `BRAGNAN_PLATFORM` in the template | `BRAGNAN_PLATFORM` in the template |
| Its id for this deployment | `COOLIFY_RESOURCE_UUID` | searched by `APP_NAME` | the project that runs Bragnan's images |
| Smallest token | `read`, `write`, `deploy`, limited to the resource | a key has no scopes: a member who sees only this service | one project, read and write |

## Decision
- **Templates take the version from a variable.** The Coolify and Dokploy templates write
  `${BRAGNAN_VERSION:-<release>}` in every Bragnan image, and tell the server the platform, the
  version and the profiles that are on. ClamAV and the voice service are Compose profiles
  (`antivirus`, `voice`) named in `COMPOSE_PROFILES`; the server uses those that are on without
  another setting.
- **Detection offers, it does nothing.** `bragnan_core::platform::detect` reads the environment. An
  address and a token are asked only when a platform is detected. A deployment without the variable
  (an older template, the all-in-one image) is told apart: the steps to follow are shown instead.
- **One small trait, three clients** (`crates/platforms`): test, read the version, set variables,
  deploy, follow. Nothing else of the platforms' APIs is in the code.
- **Two variables, typed.** `BRAGNAN_VERSION` takes a semantic version without build metadata,
  `COMPOSE_PROFILES` the two known services. Any other name or value is refused before a request
  is made. The API accepts only a version of the signed release list newer than the one that runs.
- **The environment of Dokploy is one text.** It is read, the lines of these two variables change,
  and the rest goes back as it was. It is never written when a variable the template always has is
  missing from what was read.
- **One address.** Requests go through the egress guard. The typed address may be private, since
  the platform is usually on the same machine; metadata services stay blocked, a public address
  needs HTTPS, redirects are refused, and only stable codes come back to the interface, never the
  platform's text.
- **The token** is sealed by the vault, readable by instance administrators only (RLS), never
  returned, and asked again when the address changes. Saving a connection needs the account
  password and a successful test. The assistant has no tool for any of this.
- **A change has succeeded when this server is the new one**, not when the platform says it is
  done. One change at a time; a refused deployment puts the variable back.

## Consequences
- Going back to an older version is done on the platform: it can need a restored backup.
- A version is a tag, not a digest: an update through the platform trusts the registry for what
  the tag holds, as the other ways to update do unless digests are pinned by hand.
- Dokploy's key is as strong as its user. The documentation asks for a user made for Bragnan.
- A deployment made with an older template takes the new one once, by hand.
- The clients follow the platforms' sources and are tested against fakes written from them, not
  against running platforms. An answer of another shape is the error `unexpected`.
- Tested: `crates/platforms/tests/clients.rs`, `crates/api/tests/platform.rs`,
  `scripts/test-platform-templates.py`.
