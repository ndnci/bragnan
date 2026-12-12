# ADR-0048: Connected password managers are read by reference

Status: Accepted · Date: 2026-12-12

## Context
The vault imports from other password managers by file or by a one-time live read (ADR-0006,
V-004b). Both make a copy: once imported, an item changed in the password manager is stale in
Bragnan, and people who keep a password manager as their source of truth have to import again.

Three models were weighed:
- **Two-way sync of the whole password manager.** Rejected: Bragnan is not zero-knowledge, so it
  would undo the password manager's end-to-end encryption for everything, and conflicting edits
  need resolving.
- **A read-only mirror of a chosen vault.** Possible later, for when the password manager is
  down; it still keeps every value on the server.
- **A source read by reference.** Bragnan keeps an access limited to chosen vaults, lists names
  and sites, and reads a value only at the moment it is used. Chosen.

MCP servers for password managers were rejected for secrets: an MCP answer goes into the prompt,
so the value would reach the model. Secrets stay behind the broker.

## Decision
- **A source** (`vault_sources`) is a 1Password Connect server: its address, the vault ids it
  reads and a Connect token. The token is stored as an ordinary vault secret (envelope encrypted,
  never in the prompt), owned by the person who connected it. Sources are personal: they are
  never shared, and one person's source is invisible to others (RLS owner policy).
- **Listing, not copying.** A sync lists the chosen vaults and keeps, for each item, a vault
  entry with its name, kind, site and whether it has a one-time code, plus
  `source_id`/`source_ref`. Its
  sealed content holds only the reference; no value is stored. Syncs run on connection, on
  "Sync now" and hourly in the worker (`vault.sources_sync`, sources older than 50 minutes).
  The HTTP read runs outside any database transaction.
- **Read at use.** Revealing a field, computing a one-time code and the broker (`call_api`, the
  browser's sign-in fill) read the item from the password manager at that moment
  (`sources::reveal`), each read audited. An unreachable source refuses with a clear error;
  no stale value is used.
- **Read-only in Bragnan.** Editing, deleting and sharing a linked item are refused ("change it
  there"), and exports leave linked items out; disconnecting removes the source, its token and
  its items.
- **Same network rules as live import.** Public HTTPS addresses only, unless an administrator
  allows a private origin (`BRAGNAN_VAULT_IMPORT_PRIVATE`); answers are size and count limited.
- **Guidance in the screen:** a vault made for Bragnan in the password manager, with a Connect
  token that reads only that vault.

## Consequences
- An item changed in 1Password is used as changed, with no import step; a revoked token or a
  removed item stops working at once (removed items leave at the next sync).
- Using a linked item depends on the password manager being reachable, and costs one HTTP read.
- Bragnan cannot write to the source: credentials it creates (ADR-0041 follow-up) go to the local
  vault. Writing back, other providers (1Password service accounts, Bitwarden Secrets Manager,
  HashiCorp Vault / OpenBao, Infisical) and an offline mirror are future work.
- Tested: `crates/api/tests/vault_sources.rs` (vault choice, no value in the database or audit,
  live reveal after a change, one-time code, refusal when down, sync error, read-only refusals,
  removal on sync, disconnect), unit tests in `crates/vault/src/sources.rs`.
