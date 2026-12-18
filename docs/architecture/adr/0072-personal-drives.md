# ADR-0072: Personal drives

Status: Accepted · Date: 2026-12-18

## Context
People keep their files in Google Drive, OneDrive, Dropbox, a Nextcloud or another WebDAV server,
or an S3 bucket. They want to use them from Bragnan, and their assistant to read and, when they
agree, change them, without moving everything into Bragnan's own storage. Each of these services
signs in differently, names its files differently (paths or ids) and has its own limits. A drive
holds documents written by anyone, so what is read there is untrusted content.

## Decision
- **Bragnan's files stay the main storage; drives are used on demand.** Nothing is synchronised.
  A drive is listed, searched, read and changed when someone asks, and a file is copied into
  Bragnan's files (or back) only on request. A copy into Bragnan goes through the normal upload:
  quota, type from the bytes, malware scan, with provenance `{"source": "drive", ...}`.
- **One crate, one trait.** `crates/drives` has a `Remote` trait (list, search, download, upload,
  rename, delete) with one implementation per kind: WebDAV (RFC 4918, `PROPFIND` with depth 1,
  parsed by `roxmltree` without DTDs), S3 (SigV4 from `crates/storage`, `ListObjectsV2` with a
  delimiter, `CopyObject` then `DeleteObject` to rename a file), Google Drive v3, Microsoft Graph
  (OneDrive) and Dropbox v2. An item is a path from the root (WebDAV, S3, Dropbox) or the
  service's id (Google Drive, OneDrive), opaque to the caller and checked before use (no `..`, no
  empty segment, ids from a short alphabet).
- **A drive belongs to one person.** The `drives` table has `tenant_id` and the owner's
  `user_id`; row-level security shows a drive to its owner and to the members of a workspace it
  is shared with, and lets only the owner change or delete it. WebDAV passwords and S3 secret
  keys are sealed with the envelope encryption (purpose `drive.credentials`, rewrapped with the
  other secrets); signed-in drives use an OAuth connection (ADR-0024, purpose `drive`), whose
  tokens never leave the server. A drive shared with someone shows neither its address nor its
  account.
- **Sharing is for administrators, with their own drives.** An instance administrator may share
  one of their drives with shared workspaces they belong to (`drive_shares`, never a personal
  workspace), read only or also writing. Members use it with the owner's access: the server
  checks the member's right under their own identity, then opens the drive's secret on the
  owner's behalf. Taking a share back is immediate.
- **The narrowest permission that works.** Google: `drive.file` by default, a non-sensitive
  scope that needs no review, which shows only the files Bragnan created or opened; the full
  `drive` scope is restricted, so an administrator turns it on (`BRAGNAN_OAUTH_GOOGLE_DRIVE_ACCESS=full`)
  knowing that a hosted service needs Google's verification and security assessment for it.
  The Google Picker, which would let `drive.file` reach chosen files, needs the access token in
  the browser: Bragnan never gives tokens to the browser, so it is not used. Microsoft:
  `Files.ReadWrite` (the person's own files, not those shared with them). Dropbox: the file and
  account scopes with OpenID Connect, a refresh token (`token_access_type=offline`), PKCE; the
  token is revoked when the drive is removed.
- **All traffic through the egress guard.** The service API addresses come from configuration
  (overridable for tests, `http://` on the loopback outside production only). An address a
  person types (WebDAV, S3 endpoint) must be public, unless an administrator ticks "on a private
  network" for their own drive. Redirects are not followed, except OneDrive's pre-authenticated
  download address, fetched without the token and through the same guard.
- **Nothing replaced by surprise.** WebDAV and S3 uploads refuse an existing name
  (`If-None-Match: *`, a `HEAD` first for S3), a rename never overwrites (`Overwrite: F`); Google
  Drive, OneDrive and Dropbox put deleted items in their trash. Limits are the services' own for a
  single request: 5 GB for S3, 250 MB for OneDrive, 150 MiB for Dropbox; Google uses a resumable
  upload. S3 folders are prefixes: they are neither renamed nor deleted. Google documents are
  exported (DOCX, XLSX, PPTX, PNG); other Google types are refused.
- **The assistant.** `drive_list`, `drive_search` and `drive_read` (text files only, in parts)
  are low risk and their results are outside content (ADR-0039), framed as data. `drive_write`
  (a text or a file of Files) asks first; `drive_delete` asks every time. They act with the
  person's own rights: a read-only share refuses writing.
- **The interface.** My Bragnan, Drives lists the drives with their state and adds one: a
  service whose OAuth app is not configured is shown, off, with the reason, and for
  administrators the setting to set. Files gains a source switcher (Bragnan's files or a drive)
  with browse, search, open, download, upload, rename, delete and copy both ways.

## Consequences
- The `oauth_connections` and `oauth_attempts` checks on `provider` and `purpose` become
  patterns instead of lists, so that a new provider or purpose needs no migration of these
  checks.
- A drive whose service stops accepting Bragnan's access is marked `needs_sign_in` and signed in
  again from its row; an unreachable or refusing drive says so too.
- Searching a WebDAV drive walks at most 40 folders (WebDAV has no portable search); S3 search
  looks at the first pages of keys under the prefix.
- Tests use stand-ins for each service (`bragnan_drives::testing`, a fake WebDAV for the
  end-to-end story) and the OAuth test server; nothing reaches a real service.
