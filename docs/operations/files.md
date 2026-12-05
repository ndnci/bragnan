# Files and storage

People keep files in the Files panel; the agent can produce files there too. Design: ADR-0015.

## Configuration

| Variable | Default | Meaning |
|---|---|---|
| `BRAGNAN_STORAGE_DIR` | `./data/objects` | Local files (`files/`), staged uploads (`tmp/`) and local models. Give the API and the worker the **same** directory. |
| `BRAGNAN_MAX_UPLOAD_MB` | `512` | Largest single upload. Uploads stream to disk, so memory use does not grow with this. |
| `BRAGNAN_STORAGE_QUOTA_MB` | `10240` | Default quota per person, every version and the trash included. `0` means unlimited. A per-person quota (`users.storage_quota_bytes`) wins. |
| `BRAGNAN_TRASH_DAYS` | `30` | How long the trash keeps files before they are deleted for good (1 to 3650). |
| `BRAGNAN_CLAMAV_ADDR` | unset | `host:port` of a clamd daemon. When set, every new version is scanned. |

A reverse proxy in front of Bragnan must accept request bodies up to `BRAGNAN_MAX_UPLOAD_MB` and
should not buffer them (for nginx: `client_max_body_size` and `proxy_request_buffering off`).
Uploads have a one-hour timeout; other requests keep the 60-second one.

## S3-compatible storage

In **Settings → Storage**, an administrator adds a bucket:

- **Endpoint URL**: for example `https://s3.eu-west-3.amazonaws.com`,
  `https://<account>.r2.cloudflarestorage.com` or `https://s3.us-west-004.backblazeb2.com`.
- **Region**: the bucket's region (`auto` for R2).
- **Path-style addressing**: on for MinIO and most self-hosted services.
- **Allow a private network address**: only for a store on this machine or your LAN. Otherwise
  the egress guard refuses private addresses.

Give the key the least access it needs: `s3:PutObject`, `s3:GetObject`, `s3:DeleteObject`,
`s3:AbortMultipartUpload` on the bucket (or the prefix you chose). Bragnan never lists or deletes
buckets.

Then **Test** it. The test writes, reads back and deletes a small object, and records the outcome.
Only a tested store can be **used for new uploads**. Files already stored stay where they are; the
migration wizard moves them (S-004). A store can be removed only when it is not in use and holds
no files.

## Background jobs

The worker runs:

- `files.purge` every 15 minutes: deletes trash older than `BRAGNAN_TRASH_DAYS`, then deletes the
  stored objects nothing points at any more. Failures are retried with backoff (up to a day apart)
  and logged without secrets.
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
