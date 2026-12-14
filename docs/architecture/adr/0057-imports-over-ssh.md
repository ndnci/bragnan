# ADR-0057: Imports over SSH

Status: Accepted, amends [ADR-0055](0055-imports-from-other-agents.md) and
[ADR-0035](0035-cloud-contracts.md) (`createImportLink`, additive) · Date: 2026-12-14

## Context
OpenClaw, Hermes Agent and Claude Code usually run on a server, often a small VPS. To import
them (ADR-0055) a person has to archive a hidden folder there, copy it to their computer, then
upload it to their instance: three steps on two machines, and a copy of their keys left on the
laptop. The instance can reach the server itself. It must not learn a password, must not get more
access than reading that one folder, and the data must still never pass through the control plane
(ADR-0035).

## Decision

### A key made for one import
- `POST /api/v1/imports/remote` with the server (`host`, `port`), the account and the folder:
  `~/.openclaw`, `~/.hermes`, `~/.claude`, or a path the person gives (absolute or from the home
  directory; quotes, `..`, options and the home directory itself are refused). The instance makes
  an Ed25519 key pair for this import. The private key (its 32-byte seed) is sealed with the
  envelope (purpose `import.ssh_key`, rewrapped with the other secrets, ADR-0006) in
  `agent_import_remotes`, private to the person (row-level security). No password is asked for or
  stored.
- The response carries the public key and a ready `authorized_keys` line, restricted as far as
  OpenSSH allows:
  `restrict,expiry-time="<a day later, UTC>",command="tar -czf - '.openclaw'" ssh-ed25519 AAAA… bragnan-import-…`.
  `restrict` turns off the terminal and every forwarding; `expiry-time` makes the server refuse the
  key after a day; the forced command makes it archive that folder and nothing else, whatever the
  client asks. A `from=` option is not added: the instance cannot know the address it leaves from
  (NAT, proxies); the person may add it.
- The key is deleted (the sealed columns set to null, enforced by a check) when the folder is
  fetched, when the person cancels (`DELETE /api/v1/imports/remote/{id}`), and after 24 hours (on
  the next request and by the hourly maintenance job).

### The host is confirmed before the key is used
- `POST /api/v1/imports/remote/{id}/host-key` connects and returns the server's host key algorithm
  and SHA-256 fingerprint, as `ssh-keygen -lf` prints it, without authenticating. The page shows
  the command to print it on the server and asks the person to confirm it is the same.
- `POST /api/v1/imports/remote/{id}/fetch` takes the confirmed fingerprint. The connection stops
  before authentication if the server presents another key (`host_key_changed`): the import's key
  is never offered to a server the person did not confirm.

### Reaching the server
- The server is resolved once and every address checked by the egress guard, as for mail: public
  addresses only, unless an administrator lists `host:port` in `BRAGNAN_IMPORT_SSH_PRIVATE_HOSTS`
  (for an old machine on the same network). Cloud metadata addresses stay blocked.
- The client is `russh` with aws-lc-rs (curve25519 key exchange, Ed25519 and ECDSA host keys,
  ChaCha20-Poly1305 and AES-GCM; no RSA, no OpenSSL). Connecting times out after 10 seconds, the
  handshake after 30, the whole fetch after 30 minutes.
- Host-key checks and fetches are rate limited per person like sign-in attempts.

### Then the same flow as an archive
- The command's output (a tar.gz) is streamed to the staging directory with the upload limit
  (`BRAGNAN_MAX_UPLOAD_MB`), then unpacked with the archive limits of ADR-0055 (entries, size,
  ratio, paths). One difference: a live home folder often holds links, so links are **left out**
  (never followed or created) instead of refusing the archive. tar's exit status 1 (a file changed
  while read) is accepted; anything else is reported as `remote_failed`.
- The import is then previewed, run and read (ADR-0056) exactly as an uploaded archive; its name
  is `user@host:path`.
- Failures before the folder arrives (unreachable, host key changed, key refused, too large) keep
  the import waiting with its key, so the person can fix the server and try again; a folder that
  arrives but is not from an agent ends the import and deletes the key.
- Logs carry the import's id, the error code and the size; never the key, the path's content or
  the server's output.

### The cloud contract: a hint, still no content
`createImportLink` gains an optional `method` (`archive` or `ssh`) in its request and, for `ssh`,
an optional `ssh_url` in its answer: the same page with `?method=ssh`, which opens the SSH tab.
The control plane never sees a server address, a key or a fingerprint; the person types them on
their instance after signing in.

## Consequences
- A person moves from a server in three steps on one page: paste one line, compare a fingerprint,
  fetch. Nothing goes through their laptop or the hosting service.
- The key outlives the import on the server only as a line that has expired; the page asks the
  person to remove it.
- A server with only RSA host keys cannot be reached (OpenSSH has made Ed25519 host keys by default
  for years); an archive upload still works.
- The fetch runs in the API request, like an upload, so a very large folder keeps the request open
  (the import routes allow an hour).

## Alternatives considered
- **Password or the person's own key.** Rejected: the instance would hold a credential that opens
  the whole account, for good.
- **SFTP and reading files one by one.** Rejected: more round trips, and the key could read any
  file the account can; the forced command limits it to one folder.
- **The control plane fetching the folder.** Rejected by ADR-0035: it would see content and keys.
