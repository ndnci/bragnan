# ADR-0017: Authentication and two-step sign-in

Status: Accepted · Date: 2026-12-17

## Context
Bragnan holds a person's memory, files and vault, so an account is worth protecting more than a
typical web app. Passwords alone are often reused or phished. Authentication must not reveal
whether an account exists, must resist guessing, and must work for the web app and for paired
clients (mobile, extension, CLI) alike. OIDC (B-009) and passkeys (B-010) build on the
same flow and are recorded when they land.

## Decision

### Passwords and sessions
- Passwords are hashed with Argon2id. A missing account takes the same time to check as a wrong
  password (a dummy hash is verified), and both give the same answer.
- Login is rate limited per IP and per email. Sessions are opaque random tokens; only their SHA-256
  is stored. The web gets HttpOnly cookies (session `SameSite=Lax`, CSRF token `Strict`); other
  clients get a bearer token in the body. Sessions expire (14 days by default) and can be revoked
  one by one from Your account → Devices.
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
- Revoking a device from Your account → Devices ends its access and refresh tokens together. Web
  sessions keep cookies and have no refresh token.

### Pairing and instance identity
- Each instance has an **Ed25519 identity key**, created on first use and sealed in
  `instance_keys` (covered by key rotation). Its fingerprint is `SHA256:` + Base64url of the
  SHA-256 of the public key.
- `GET /.well-known/bragnan` (public, cached 5 minutes) returns a **signed discovery document**:
  the exact JSON string (`protocol: "bragnan/1"`, `instance_id`, `url`, `api`, `public_key`,
  `fingerprint`, `issued_at`) and an Ed25519 signature over its bytes, so no canonical JSON form
  is needed.
- A signed-in person creates a **pairing** in Your account → Devices: a one-time code (`bgp_…`,
  10 minutes, hashed, at most five pending) shown as a QR code
  `bragnan://pair?url=…&code=…&fp=…`. The device fetches the discovery document, checks it against
  `fp` (`verifyDiscovery` in `@bragnan/sdk`, `pairing::verify_discovery` in Rust) and only then
  sends the code to `POST /auth/pair`, which returns device tokens (above) and the fingerprint to
  pin. The web page sees the pairing used and the device appears in the list.
- **Moving an instance**: a device that pinned a fingerprint follows a new URL only if the document
  there is signed by the same key; it is never redirected silently to an unverified server.
  Several instances are simply several pinned (URL, fingerprint, tokens) entries on the device.
- The optional official account that helps find a person's instances is a separate service
  (ADR-0008); pairing works directly with no third party.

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

### Sign-in with an OpenID Connect provider
- **Off by default**: on when `BRAGNAN_OIDC_ISSUER` and a client id are set. One provider per
  instance, named on the button ("Continue with {name}"). The issuer must be `https://`
  (`http://localhost` only outside production). Calls to the provider go through the egress
  guard (no redirects, cloud metadata addresses blocked, private networks allowed because the
  operator chose the provider).
- **Flow**: authorization code with PKCE (S256), `state` and `nonce`. Each attempt is stored
  hashed, single use, 10 minutes, and tied to the browser that started it by an HttpOnly cookie
  (`bragnan_oidc`, path-scoped, SameSite=Lax) whose hash is kept with it, so an attacker's code
  cannot be finished in someone else's browser (login CSRF). Confidential clients authenticate
  with `client_secret_basic`.
- **ID tokens** are verified locally against the provider's published keys (RS256, ES256, EdDSA;
  `none` and HMAC refused): signature, issuer, audience (and `azp` with several audiences),
  expiry with one minute of leeway, and nonce. Unknown key ids refresh the key set at most once a
  minute.
- **Who it is**: the provider's (issuer, subject) pair, stored in `user_identities`. The email is
  only a label. A signed-in person links their account from Your account → Security after typing
  their password again; the provider is asked for a fresh sign-in (`prompt=login`). An identity
  belongs to one person. Linking a first sign-in by email is off unless the operator sets
  `BRAGNAN_OIDC_LINK_BY_EMAIL=true`, and even then only for addresses the provider marks verified.
- **No accounts are created** by the provider unless the operator says so: new people still need
  an invitation. ADR-0051 adds the two settings that change this, for a provider that itself
  decides who may use the instance. Two-step sign-in still applies after the provider; disabled
  accounts are refused.
- **The outcome** travels back in the URL fragment of a redirect (`/login#challenge=…`,
  `/login#oidc=no_account`), never in a query string, and the page removes it from the address bar.

### Passkeys (WebAuthn)
- **No extra library**: `webauthn-rs` needs OpenSSL, so the ceremonies are checked in
  `bragnan-identity` with `aws-lc-rs` (already used for signing) and `ciborium` for CBOR. The
  relying party is the host of `BRAGNAN_PUBLIC_URL` and the only accepted origin is that URL.
- **Adding one** asks for the account password again, then the browser creates a discoverable
  credential with user verification required and no attestation (`"none"`: Bragnan does not
  vet authenticator makers). Keys are ES256, Ed25519 or RS256 (2048 bits and up); at most 20 per
  person; existing ones are excluded so the same device is not added twice.
- **Signing in** needs no email: the browser offers the passkeys it holds for the site. The
  server checks the challenge (stored hashed, single use, 5 minutes), the type, origin and
  `crossOrigin` of the client data, the relying party hash, user presence and verification flags,
  the signature over the authenticator data and the client data hash, and the user handle. A
  signature counter that does not move forward is refused (the key may have been copied);
  synced passkeys that always report 0 keep working. Disabled accounts are refused.
- **Second factor**: a passkey with user verification is already two factors (the device, and the
  fingerprint, face or PIN that unlocks it), so the authenticator-app code is not asked after it.
- Passkeys are listed and removed from Your account → Security; every step is audited
  (`auth.passkey.*`). Public keys are not secrets; nothing else is stored.

### API tokens
- Personal bearer tokens (`bgk_…`, 32 random bytes) for scripts and other programs, created from
  Your account → Devices after typing the password again. Shown once; only the SHA-256 and the
  first six characters (to recognise it) are stored. At most 50 working tokens per person.
- **Access**: `read` (GET and HEAD only) or `full`. Every token expires, after 1 to 366 days, and
  can be revoked; revoked and expired tokens are deleted 30 days later.
- **Never**: instance administrator rights, sign-in and sessions (`/auth/…`), two-step sign-in,
  passkeys, linked accounts, pairing, invitations, token management, the vault, setup and
  administration. Those need the person themselves, so a leaked token cannot lock them out, read
  their secrets or take over the instance.
- Tokens are not cookies, so they need no CSRF token. Creation and revocation are audited
  (`auth.api_token.*`), and the list shows when each token was last used.
- Inbound webhooks for automations are signed with replay protection (ADR-0014).

### Invitations and shared workspaces
- **Who invites**: owners and admins of a shared (family or team) workspace invite into it with
  the `admin`, `member` or `viewer` role; only instance administrators invite someone with no
  workspace (an account only). Nobody is invited as owner: ownership is given afterwards.
- **The link**: `{public_url}/invite#token=bgi_…`, valid once for 7 days, stored as SHA-256. The
  token sits in the URL fragment, so it never reaches server logs, and the page removes it from the
  address bar. The person who invites sends the link themselves; the server does not email it.
- **Accepting**: a new person creates their own account and personal space from the link (the
  same password rules as setup) and is signed in. An address that already has an account never
  gets a second one and is never added without accepting: they accept from Your account → People
  (or the link while signed in as that address). The preview is public but rate limited and only
  says who invites, where, and whether an account exists.
- **Probing**: whether an address has an account is answered by a `SECURITY DEFINER` function
  that only people who can invite may call.
- **Names**: the workspace and inviter names are copied onto the invitation, because the invitee
  cannot read either before joining (row-level security).
- **Roles**: owners change any role; admins manage members and viewers but never owners. A
  workspace always keeps one owner. Anyone can leave a shared workspace; personal workspaces never
  change members. Every step is audited (`invitation.*`, `workspace.member.*`).

## Consequences
- Losing both the phone and the recovery codes locks the person out of the web app; an operator
  with shell access runs `bragnan admin reset-two-factor --email …`, which turns it off and is
  audited as `auth.mfa.reset`.
- The TOTP seed is decryptable by the server (it must check codes); this is the same trust model
  as the vault and is not described as zero-knowledge.
- Every sign-in path (password, OIDC, passkeys) ends in the same session issuance and audit trail.
  The authenticator-app code is asked after a password or a provider, not after a passkey.
