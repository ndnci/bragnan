# ADR-0015: Files and storage backends

Status: Accepted · Date: 2026-12-11

## Context
People keep documents, photos and exports next to their agent, and the agent produces files of its
own. Files must be private to their workspace, survive mistakes (versions, a trash), stay within a
quota, and never become a way to run code in someone's browser. Operators choose where bytes live:
the server's disk by default, or an S3-compatible service (Amazon S3, Cloudflare R2, Backblaze B2,
MinIO…), without new infrastructure for small installs.

## Decision

### Model
- **Folders** and **files** belong to a workspace. Members read; owners, admins and members
  write; viewers only read. RLS enforces it (`app_workspaces()`, `app_can_write()`).
- A file has **versions**. Uploading over a file adds a version; any version can be made current
  again, and old versions can be deleted (never the current one). Each version records the
  **backend** that holds its bytes and an opaque object key (`{tenant}/{workspace}/{uuid}`). Names
  never appear in keys.
- **Tags** (lowercase, at most 20) and **favorites** (per person) help find files. The
  **provenance** (`{"source": "upload"}` or `{"source": "agent", …}`) says who made a file.
- The **trash** keeps deleted files and folders for `BRAGNAN_TRASH_DAYS` (30 by default). Trashing a
  folder trashes its content with the same timestamp, so a restore brings exactly that back. A name
  taken in the meantime gets a number (`report (2).pdf`).
- **Quotas** count every version a person uploaded, trash included. A per-person limit
  (`users.storage_quota_bytes`) wins over the instance default (`BRAGNAN_STORAGE_QUOTA_MB`).

### Bytes
- An upload is the raw request body. It is streamed to a private staging file (mode 0600) that is
  hashed (SHA-256) and stopped at `BRAGNAN_MAX_UPLOAD_MB`. Only then do the bytes go to the store,
  and only then is the database row written. If writing the row fails, the object is deleted (or
  queued for deletion).
- Removing a version (deleting it, deleting a file for good, purging the trash) never deletes
  bytes inline. A database trigger queues the object in `storage_orphans`, and the purge job
  deletes it with retries. So a rolled-back transaction never loses bytes still in use. The job
  checks that no version uses the key again before it deletes.
- The **local store** writes to a temporary file, syncs it and renames it into place. The **S3
  store** signs requests with SigV4 itself, sends a payload checksum, uses multipart uploads above
  64 MiB (aborted on failure), and goes through the egress guard (no private addresses unless an
  administrator allows them for that backend).
- Backend credentials are sealed by the vault (`storage.credentials`), shown back only as the last
  4 characters of the access key, and re-wrapped on key rotation.

### Backends
- Every tenant has a local backend. An administrator can add S3 backends. One backend is
  **active**: new uploads go there; existing files stay where they are. An S3 backend must pass a
  **test** (write, read back, delete a probe object) before it can become active. A backend can be
  removed only when it is inactive and holds nothing. Moving existing files between backends is the
  migration wizard (S-004).

### Serving files safely
- The content type is **sniffed from the bytes**, never taken from the client. The name's extension
  is used only for plain-text formats and zip-based office files.
- HTML, SVG, XML, scripts and any type not known to be inert are always served as
  `application/octet-stream` attachments. Images, audio, video, PDF and plain text may be shown
  inline, with `X-Content-Type-Options: nosniff` and a `sandbox` CSP that allows no script.
- `Content-Disposition` carries an ASCII fallback and the UTF-8 name (RFC 6266). Names are cleaned:
  no path, no control or reserved characters, at most 255 bytes.
- With `BRAGNAN_CLAMAV_ADDR`, each new version is **scanned** by clamd (INSTREAM) in the worker.
  Infected files are **quarantined**: never served, shared or previewed, and their owner gets a
  high-priority notification. Without a scanner, files are marked "not scanned", never "clean".

### Sharing
- **Share links**: a random 256-bit token (`bfl_…`), shown once, stored as a SHA-256 hash. A link
  has an expiry (at most 90 days), an optional download limit, and can be revoked. Unknown, expired,
  revoked and exhausted links all answer 404. Downloads through a link are counted atomically and
  always sent as attachments. A link stops working when its file is trashed or quarantined.
- **Signed URLs**: a short-lived (5 minutes) HMAC over file, version, expiry and disposition, for
  clients that cannot send credentials (a media player, a new tab). The key is an instance key
  sealed by the vault. A URL is issued only after the caller's access is checked.

## Consequences
- Small installs need nothing beyond the data directory. Larger ones point new uploads at a
  bucket with one form, and can test it before switching.
- Deleting is safe against crashes and rollbacks, at the cost of a short delay before bytes leave
  the store.
- Range requests are not supported yet: media plays from the start without seeking until they are.
- Files are not indexed into memory automatically; documents meant for the agent's memory go
  through Memory → Documents (ADR-0011). Attaching files to messages builds on this ADR.
