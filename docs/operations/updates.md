# Updates

Bragnan never updates itself. It can tell administrators when a new version exists, show what
is new, and explain how to update and how to go back. You update with your own tools.

On Coolify, Dokploy and OpenShip, an administrator can connect Bragnan to the platform and start
the update from Bragnan: see [Updating](platforms.md#updating).

## Turning update checks on

Update checks are off by default. To turn them on, set both values given by whoever publishes
the releases you follow:

| Setting | Meaning |
|---|---|
| `BRAGNAN_UPDATE_MANIFEST_URL` | The release list (JSON). Its signature is read from the same URL plus `.sig`. |
| `BRAGNAN_UPDATE_PUBLIC_KEY` | The Ed25519 public key that signs the list (32 bytes, base64). |
| `BRAGNAN_UPDATE_CHANNEL` | `stable` (default) or `beta`, which also offers pre-releases. |

The worker reads the list every six hours, and when an administrator clicks **Check now** in
Administration, Updates. In production the list must be on a public HTTPS address.

The list is trusted only if its signature matches the key. A tampered or unsigned list is
refused and nothing from it is shown. When a check fails, Bragnan keeps what the last good
check found and says why. Administrators get one notification per new version, in their
language. The Health center shows **Updates** as needing attention while a newer version is
offered.

## Updating with Docker Compose

With the [installer](install.md), `./install.sh update` does steps 1, 3 and 4. By hand:

1. Make a backup and keep it until the new version runs well: `./install.sh backup` (`make backup`
   on a development stack).
2. Read the notes in Administration, Updates, especially any change marked as needing
   attention.
3. In `.env`, set `BRAGNAN_VERSION` to the new version. To pin exactly what you run, use the
   image digests listed with the release.
4. `docker compose pull && docker compose up -d`. The API applies database migrations when it
   starts.
5. Open Health and check that everything is OK.

## Going back

Each release says whether going back is safe:

- **Safe**: the previous version works with the updated database. Set `BRAGNAN_VERSION` back
  and run `docker compose up -d`.
- **Restore**: the database changed in a way the previous version cannot read. Restore the backup
  made before updating (`./install.sh restore FILE`), then start the previous version.

## Publishing releases (maintainers)

```sh
bragnan release keygen --out release.key   # once; prints the public key to publish
bragnan release sign releases.json --key release.key   # writes releases.json.sig
```

Keep the private key offline. Publish `releases.json` and `releases.json.sig` side by side.

```json
{
  "schema": 1,
  "releases": [
    {
      "version": "0.2.0",
      "channel": "stable",
      "date": "2027-01-10",
      "notes": { "en": "What changed…", "fr": "Ce qui change…" },
      "images": { "server": "sha256:…", "web": "sha256:…" },
      "url": "https://…/releases/0.2.0",
      "rollback": "restore",
      "breaking": false
    }
  ]
}
```

`sign` refuses a list that instances would reject: another schema, a version that is not
semantic, a link without HTTPS, an unknown channel or rollback value.
