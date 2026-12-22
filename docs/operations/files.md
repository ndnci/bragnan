# Files and storage

People keep files in the Files panel; the agent can produce files there too. Design: ADR-0015.

## Configuration

The largest file, the space per person and the days in the trash are set in **Administration → Limits
and retention**. The variables below do the same on the server, and win over the app
([Settings](settings.md)); the folder and the antivirus are set only there.

| Variable | Default | Meaning |
|---|---|---|
| `BRAGNAN_STORAGE_DIR` | `./data/objects` | Local files (`files/`), staged uploads (`tmp/`) and local models. Give the API and the worker the **same** directory. |
| `BRAGNAN_MAX_UPLOAD_MB` | `512` | Largest single upload. Uploads stream to disk, so memory use does not grow with this. |
| `BRAGNAN_STORAGE_QUOTA_MB` | `10240` | Default quota per person, every version and the trash included. `0` means unlimited. A per-person quota (`users.storage_quota_bytes`) wins. |
| `BRAGNAN_TRASH_DAYS` | `30` | How long the trash keeps files before they are deleted for good (1 to 3650). |
| `BRAGNAN_CLAMAV_ADDR` | unset | `host:port` of a clamd daemon. When set, every new version is scanned. |

A reverse proxy in front of Bragnan must accept request bodies up to the largest file allowed and
should not buffer them (for nginx: `client_max_body_size` and `proxy_request_buffering off`).
Cloudflare's proxy refuses more than 100 MB on its free and Pro plans.
Uploads have a one-hour timeout; other requests keep the 60-second one.

## Editing text files

Texts are edited in Files up to 1 MB, when they are written in UTF-8 (ADR-0110). Each save stores a
whole new version: it counts in the person's space and is scanned like an upload. An API client that
changes a file says which version it started from, with `base`, and gets a 409 (`changed`) when
there is a newer one: `POST /api/v1/files/upload?name=…&replace=<id>&base=<version>`.

## S3-compatible storage

In **Administration → File storage** (account menu), an administrator adds a bucket:

- **Endpoint URL**: for example `https://s3.eu-west-3.amazonaws.com`,
  `https://<account>.r2.cloudflarestorage.com` or `https://s3.us-west-004.backblazeb2.com`.
- **Region**: the bucket's region, in the list for Amazon S3 (`auto` for R2); with another service,
  type the one it gives you.
- **Path-style addressing**: on for MinIO and most self-hosted services.
- **Allow a private network address**: only for a store on this machine or your LAN. Otherwise
  the egress guard refuses private addresses.

Give the key the least access it needs: `s3:PutObject`, `s3:GetObject`, `s3:DeleteObject`,
`s3:AbortMultipartUpload` on the bucket (or the prefix you chose). Bragnan never lists or deletes
buckets.

Then **Test** it. The test writes, reads back and deletes a small object, and records the outcome.
Only a tested store can be **used for new uploads**. Files already stored stay where they are
until you move them. A store can be removed only when it is not in use, holds no files and no
migration refers to it.

## Moving files to another store

**Administration → File storage → Move files to another storage**:

1. Pick the store to move **from** and the store to move **to**, then **Check**. Bragnan shows how
   many file versions and bytes will be copied. A bucket must have passed its test.
2. **Start copying**. If the source was in use for new uploads, the target takes over at once.
   The worker copies files in the background and checks each copy (checksum and size). You can
   close the page; progress is kept.
3. When every file is copied the migration is **Ready to switch**. If some copies failed, **Retry**
   them or **Cancel** (copies already made on the target are deleted).
4. **Switch now** makes Bragnan read every file from the target. Files added during the copy are
   copied first. The old copies are kept, so **Roll back** returns to the source at any time.
5. Once you are satisfied, **Delete old copies**. This cannot be undone.

Only one migration can run at a time. Keep a backup of both stores until the old copies are deleted.

## Sorting rules

**Files → Sorting** lets each workspace sort new files automatically. It is off until someone
writes a rule. A rule says which files it is for (name contains, extensions, type, where the file
comes from: your uploads, the agent, automations, connectors, imports), which folder they go to and
which tags to add, and whether to **suggest** the move or **move at once**.

- Rules apply to files that arrive outside any folder. The first matching rule applies.
- **Preview** shows which files outside folders a rule would match now. **Sort existing files**
  runs a saved rule over them.
- Suggestions wait in Files → Sorting (and a banner in All files) until someone moves or dismisses
  them. Each move appears under Recent moves with **Undo**.
- A file whose copy is already in the target folder is only suggested, never moved, so duplicates
  stay visible.

## Background jobs

The worker runs:

- `files.purge` every 15 minutes: deletes trash older than `BRAGNAN_TRASH_DAYS`, then deletes the
  stored objects nothing points at any more. Failures are retried with backoff (up to a day apart)
  and logged without secrets.
- `files.migrate` every minute: copies up to 25 files of the open migration at a time, for at most
  50 seconds per run.
- `files.scan` every minute when `BRAGNAN_CLAMAV_ADDR` is set: scans pending versions (20 at a
  time). If clamd is unreachable, files stay pending and the job tries again. Infected files are
  quarantined and their owner is notified.

A minimal clamd next to Bragnan (Docker Compose):

```yaml
  clamav:
    image: clamav/clamav:stable
    restart: unless-stopped
```

and `BRAGNAN_CLAMAV_ADDR=clamav:3310`. ClamAV needs about 1.5 GB of memory for its signatures.

## Backups

Back up the database **and** the storage: the local `files/` directory, or your bucket (with
versioning or replication on the provider's side). A database backup alone holds names and
checksums, not contents. Restore both from the same point in time; a version whose bytes are missing answers "not found"
when downloaded, and can be deleted.

## Troubleshooting

- **"Your storage is full."** The person reached their quota. Emptying the trash frees space at
  once (the bytes leave the store at the next purge).
- **Test failed: refused: SignatureDoesNotMatch** — wrong secret key, or the wrong region.
- **Test failed: refused: AccessDenied** — the key lacks one of the permissions above.
- **Test failed: unavailable: …** — the endpoint cannot be reached, or the egress guard refused a
  private address.
