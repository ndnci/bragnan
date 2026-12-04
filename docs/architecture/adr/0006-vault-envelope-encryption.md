# ADR-0006 — Vault envelope encryption and secret broker

Status: Accepted · Date: 2026-12-04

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
