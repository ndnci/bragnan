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
  removed only when it is inactive and holds nothing, and no open migration refers to it.

### Migrating between backends
- An administrator moves every file version of one backend to another with a **migration**. At most
  one migration is open per tenant (unique partial index). A migration toward an S3 backend needs a
  passed test. If the source was the active backend, the target becomes active when copying starts,
  so new uploads already land on the target.
- A database function writes the **manifest**: one item per version stored on the source. The
  worker job `files.migrate` copies items in batches: read from the source, stage, check the SHA-256
  against the recorded one, write to the target, then read the size back. Each item is tried up
  to 3 times; failures are kept with their (secret-free) error.
- When every item is verified the migration is **ready**. **Switch** is one transaction: versions
  added since the manifest are appended first (the migration then goes back to copying); otherwise
  every `file_versions` row moves to the target, and target copies of versions deleted meanwhile are
  queued as orphans. Nothing on the source is deleted at that point.
- **Rollback** (after a switch) points the versions back at the source, which still has every
  object, and queues the target copies for deletion. **Cancel** and **retry** work the same way
  before the switch. **Delete old copies** queues the source objects for the purge job, which skips
  any object still referenced. Every action is audited.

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

### Sorting rules
- Opt-in: a workspace has no rule until a member writes one. Rules (`file_rules`) belong to a
  workspace and follow its roles (viewers read them). A rule matches on a name fragment,
  extensions, a detected-type prefix and the provenance source; every given condition must hold
  and at least one is required. It names a target folder of the same workspace and tags to add.
- Rules only look at files at the **top level** of the workspace, and at those in the two folders of
  [ADR-0228](0228-files-kept-tidy.md): a file someone put in a folder stays there. They run in the transaction that records a new file (the first enabled matching
  rule wins), or on demand over the files already at the top level. A preview shows what a rule,
  saved or not, would match now.
- Mode `suggest` records a suggestion; mode `move` moves at once. Each one is a row of
  `file_organize_actions` with where the file was, its old name, the name it got (numbered on a
  clash) and the tags actually added, so **undo** restores the folder, the name and the tags, and
  refuses if the file has been moved since. A file whose content (SHA-256) already sits in the
  target folder is never moved automatically: it becomes a suggestion naming the copy. A dismissed
  or undone move is not proposed again by the same rule.

## Consequences
- Small installs need nothing beyond the data directory. Larger ones point new uploads at a
  bucket with one form, and can test it before switching.
- Deleting is safe against crashes and rollbacks, at the cost of a short delay before bytes leave
  the store.
- Range requests are not supported yet: media plays from the start without seeking until they are.
- Files are not indexed into memory automatically; documents meant for the agent's memory go
  through Memory → Documents (ADR-0011).
- **Attachments**: the composer uploads files to Files first, then sends their ids with the message
  (`message_attachments`, at most 10, only files the sender can read, never trashed or quarantined
  ones). The model sees every attachment named; for the message a run answers, images (≤ 4 MB) go
  inline when the main model has vision, and small text files (≤ 64 KB) go as their contents,
  framed as data from the file rather than instructions. A longer text, or one attached to an
  earlier message, is announced as not included, with the call that reads it: `read_file` with the
  file's id gives any text file in numbered parts of 15,000 bytes, cut between characters, under
  the person's identity. What it returns counts as outside content (ADR-0039). PDF and office
  documents are named only.
