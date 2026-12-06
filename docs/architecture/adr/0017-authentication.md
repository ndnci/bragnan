# ADR-0017: Authentication and two-step sign-in

Status: Accepted · Date: 2026-12-17

## Context
Bragnan holds a person's memory, files and vault, so an account is worth protecting more than a
typical web app. Passwords alone are often reused or phished. Authentication must not reveal
whether an account exists, must resist guessing, and must work for the web app and for paired
clients (mobile, extension, CLI) alike. OIDC (B-009) and passkeys (B-010)
build on the same flow and are recorded when they land.

## Decision

### Passwords and sessions
- Passwords are hashed with Argon2id. A missing account takes the same time to check as a wrong
  password (a dummy hash is verified), and both give the same answer.
- Login is rate limited per IP and per email. Sessions are opaque random tokens; only their SHA-256
  is stored. The web gets HttpOnly cookies (session `SameSite=Lax`, CSRF token `Strict`); other
  clients get a bearer token in the body. Sessions expire (14 days by default) and can be revoked
  one by one from Settings → Devices.
- Sensitive changes ask for the password again (`password::verify_user`), rate limited per person:
  turning two-step sign-in on or off, new recovery codes, vault export.

### Device tokens (mobile, extension, CLI)
- A non-web sign-in returns a **short access token** (15 minutes) and a **single-use refresh
  token** (`bgr_…`, hashed). `POST /auth/refresh` swaps the refresh token for a new pair and renews
  the device session for `BRAGNAN_DEVICE_TTL_DAYS` (90 by default): a device unused for that long
  signs in again.
- **Reuse detection**: a refresh token that was already used means a copy exists, so the whole
  device session is revoked at once (both holders lose access) and audited as
  `auth.session.revoked` with reason `refresh_token_reused`. Clients must store the latest refresh
  token before using the new access token, in the platform's secure storage.
- Revoking a device from Settings → Devices ends its access and refresh tokens together. Web
  sessions keep cookies and have no refresh token.

### Two-step sign-in (TOTP)
- **Setup**: after the password, the server creates a 160-bit seed, seals it with the vault
  envelope (purpose `user.totp`, record = user id) in `user_totp`, and shows it once as a QR code
  and a Base32 key. It stays pending until a first correct code confirms it. Key rotation re-seals
  it with the other envelope-encrypted tables.
- **Source of truth**: a confirmed `user_totp` row means two-step sign-in is on. The application
  role cannot change security columns on `users`, so nothing else needs to stay in step.
- **Codes**: RFC 6238 (SHA-1, 6 digits, 30 s), accepted one step either side for clock drift. The
  last accepted step is stored and a code is never accepted twice.
- **Recovery codes**: ten codes of 50 random bits (`xxxxx-xxxxx`), shown once, stored as SHA-256,
  each usable once, case and spacing ignored. New codes replace all old ones.
- **Login**: a correct password for an account with two-step sign-in returns
  `second_factor_required` and a challenge token (`bgc_…`, 5 minutes, hashed, five attempts) and
  no session. `POST /auth/login/second-factor` with the challenge and a code or recovery code issues
  the session for the client kind chosen at the start. Wrong answers are audited; an expired, used
  or locked challenge sends the person back to the password step.
- **Turning off** needs the password and a current code or recovery code, and deletes the seed and
  recovery codes.

## Consequences
- Losing both the phone and the recovery codes locks the person out of the web app; an operator
  with shell access runs `bragnan admin reset-two-factor --email …`, which turns it off and is
  audited as `auth.mfa.reset`.
- The TOTP seed is decryptable by the server (it must check codes); this is the same trust model
  as the vault and is not described as zero-knowledge.
- Every sign-in path (password, OIDC, passkeys) ends in the same session issuance, so the second
  factor and the audit trail stay in one place.
