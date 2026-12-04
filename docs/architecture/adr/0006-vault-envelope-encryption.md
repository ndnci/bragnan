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
