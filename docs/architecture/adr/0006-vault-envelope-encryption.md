# ADR-0006 — Vault envelope encryption and secret broker

Status: Accepted, amended by ADR-0054 (payment cards) · Date: 2026-12-04

## Decision
- AEAD: XChaCha20-Poly1305 (RustCrypto `chacha20poly1305`), random 192-bit nonces (safe for random generation).
- Envelope: each secret has its own random 256-bit data key (DEK). DEKs are wrapped by a key-encryption key (KEK).
  The KEK is derived per tenant from the instance master key (HKDF-SHA256, info = tenant id + key version).
- The master key is **never stored in the database**: loaded from `BRAGNAN_MASTER_KEY_FILE` (default) or env.
  Key versions allow rotation: re-wrap DEKs in a background job; old versions kept until re-wrap completes.
- Associated data binds ciphertext to `(tenant_id, item_id, field, key_version)` so rows cannot be swapped.
- The server can decrypt for the agent, so Bragnan is **not** zero-knowledge; the threat model states this.
- Agents never see secrets: the broker issues short-lived handles scoped to (tool, site, run, TTL); the tool
  executor resolves handles at call time and outputs are redacted before reaching models, logs or events.

## Implementation notes (crates/vault)
- Keyring file (`BRAGNAN_MASTER_KEY_FILE`, mode 600 enforced): one base64 32-byte key per line; a bare line is
  version 1, `v<N>:<base64>` declares version N. The highest version encrypts new data.
- Rotation: append a new `v<N>` line, restart, run `bragnan vault rotate` (queues `vault.rewrap`), check
  `bragnan vault status` until no row uses the old version, then remove the old line.
- AAD = tenant id ‖ record id ‖ purpose ‖ key version ‖ part (`data`/`dek`). Because the version is bound,
  rotation re-encrypts the data (plaintext only in zeroized buffers), not just the DEK.
- Clear-text `metadata` is refused if the redaction rules detect a credential-like key.

## Items people manage (V-002, W-009)
- Kinds and their encrypted fields are fixed: `login` (`username`, `password`, `totp`, `notes`),
  `api_key` (`key`, `notes`), `note` (`text`), `totp` (`secret`, `notes`). Unknown fields and
  non-string values are refused; empty values are dropped. Provider keys and connector tokens are
  listed for transparency but only managed (and never revealed) by their own screens.
- Clear metadata is limited to the site address (http(s) only, stripped of credentials, query and
  fragment) and a `two_factor` flag. Names and tags stay in clear for search.
- `POST /vault/items/{id}/reveal` decrypts for the owner or someone it was shared with, with a
  purpose (`reveal` or `copy`) recorded in the audit log. Expired items are not decrypted; editing
  one replaces its fields entirely.
- One-time codes (RFC 6238; SHA-1/256/512, 6–8 digits, 10–120 s) are computed on the server by
  `POST /vault/items/{id}/code`: the key never reaches the browser. Each code request is audited.
- Edits merge field changes into the decrypted item (an empty string removes a field), so the
  interface never needs to show a value to change another one.
- Sharing is read-only and limited to members of the item's workspace. The owner reads every audit
  entry about their items (policy `audit_read_owned_secret`), so they see who revealed or copied a
  shared item; others see only their own accesses.
- The interface masks values, hides revealed ones after 30 s, generates passwords with the
  platform CSPRNG (no look-alike characters, every class present, no modulo bias) and states
  plainly that the server can decrypt items: Bragnan is not zero-knowledge.

## Secret broker (V-003)
- The agent never receives a secret. `find_credentials` (sensitive: asks first by default) looks
  up logins and API keys by site or name and returns opaque handles `vh_…` (32 random bytes).
  Only their SHA-256 is stored (`secret_grants`, RLS per user).
- A handle is bound to one run, one tool (`call_api`) and one site (the host and its subdomains),
  lives 15 minutes (1 hour at most) and is revoked when the run finishes or is cancelled. Any
  mismatch, an unknown, expired or revoked handle get the same refusal. Provider keys, connector
  tokens and expired items are never handed out.
- `browser_act` can fill a sign-in form from a handle given for the browser (ADR-0041).
- `create_credential` saves a new login with a password the server makes, and returns only a
  browser handle (ADR-0042).
- `call_api` (external, sensitive) resolves the handle just before one HTTPS request to a public
  address through the egress guard (resolve-then-check, pinned addresses, no redirects), and
  sends it as bearer, basic, a named header or a query parameter. Authorization and cookie headers
  cannot be set by hand. Header values are marked sensitive; the answer is limited to 16 KiB,
  framed as data, and every value of the credential (plain and Base64) is replaced with
  `[secret]` in it and in any `Location`.
- Each grant (`vault.grant`, actor `agent`) and each use (`vault.reveal`, reason
  `broker:<tool>`) is in the item's history.

## Import and export (V-004)

- **Import** reads unencrypted exports from Bitwarden (JSON, CSV), 1Password (1PUX, CSV), Proton
  Pass (JSON or its ZIP, CSV) and LastPass (CSV). The format is detected from the content when not
  given. Files are capped at 10 MiB (50 MiB per archive entry, 5,000 items); identities, empty entries
  and cards without a valid number are counted as skipped (cards are kept as `card` items since
  ADR-0054), and an unreadable one-time code key is dropped with a note
  rather than failing the item.
- Import is two steps: `POST /vault/import/preview` parses the file and returns names, usernames,
  sites and flags only, never passwords; nothing is stored. `POST /vault/import` sends the same
  file again with the chosen indices. Duplicates are matched against the person's own items
  (decrypted in memory, keyed by kind, name, site and username) and against earlier entries of the
  same file; the UI leaves both unticked.
- **Encrypted exports are refused** (`encrypted_export`): Bragnan never asks for another manager's
  master password. The UI warns that plain exports hold passwords in clear and should be deleted.
- **Export** gives the person's own items (not those shared with them) as Bitwarden JSON or CSV,
  unencrypted. It needs the account password (rate limited per person), is audited as
  `vault.export`, and is sent with `Cache-Control: no-store`.
- Imports are one-off copies. Live sync with other managers is not part of this decision.

## Live import (V-004b)

- A person can read items straight from a running password manager instead of a file:
  **1Password Connect** (`/v1/vaults`, their items, then each item, eight at a time, with a Connect
  token typed for this import) and **Bitwarden `bw serve`** (`/status`, which must say `unlocked`,
  then `/list/object/items` and `/list/object/folders`, no token). Only GET requests are sent.
- The same preview, duplicate detection, item limits and all-or-nothing import apply. Items are
  sorted so that a second read gives the same indexes, and the preview returns a `snapshot` (a
  digest of kinds, names, sites and usernames, no secret); the import reads the source again and
  is refused with a conflict when the snapshot differs.
- Every request goes through the egress guard. Sources must be public HTTPS addresses unless an
  administrator lists their origin in `BRAGNAN_VAULT_IMPORT_PRIVATE` (for example
  `http://127.0.0.1:8087` for `bw serve`); cloud metadata addresses stay blocked. Ids returned by
  the source are checked before they are put in a path.
- The token and the address are never stored or logged; the token and the responses are wiped
  from memory once read. Reads are rate limited per person like sign-in attempts. The import is
  audited as `vault.import` with the format `1password_connect` or `bitwarden_serve`.
