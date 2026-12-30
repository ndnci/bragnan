# Updates

Bragnan tells administrators when a new version exists and shows what changed in each version
since theirs. Every version is in the [changelog](../changelog.md). How it updates depends on the install:

| Install | **Update** button |
|---|---|
| [Installer](install.md) with the [manager](manager.md) | Backs up, downloads, restarts, checks, and goes back on failure |
| Coolify, Dokploy, OpenShip, connected in Administration | Through the platform's API ([Updating](platforms.md#updating)) |
| Anything else | The notes, and the steps below |

## What a version changes

The notes of each version, in **Administration → Updates**, have pictures of what shows on a screen: what is new, or the same
screen before and after. They follow the theme of your app, and take the whole screen when you press them.

Your server downloads a picture when somebody opens the notes, from GitHub, and checks that it is the one of the signed
list. It keeps the last ones in memory (24 MB at most, with those of the app catalog) and writes none on its disk. Your browser never speaks to
GitHub for them. A server that cannot reach GitHub shows the text, and what each picture would show. `bragnan versions` in a
terminal says how many there are, and where to see them.

## Update checks

Published images check the project's signed release list on their own: its address and public
key are built in. An administrator can switch the checks off in **Administration → Updates**. To
follow another list, or none, set:

| Setting | Meaning |
|---|---|
| `BRAGNAN_UPDATE_MANIFEST_URL` | The release list (JSON). Its signature is read from the same URL plus `.sig`. `off` turns checks off. |
| `BRAGNAN_UPDATE_PUBLIC_KEY` | The Ed25519 public key that signs that list (32 bytes, base64). |
| `BRAGNAN_UPDATE_CHANNEL` | `stable` (default) or `beta`, which also offers pre-releases. Also chosen in **Administration → Updates**, unless it is set here. |

The worker reads the list every six hours, when a version starts for the first time, and when an
administrator clicks **Check now**. A list that does not answer is asked for three times. In
production the list must be on a public HTTPS address.

A new version is published in steps, and its list comes last: for twenty to forty minutes, the
address may answer without a list. Bragnan then says that a version is on its way, and looks again
a quarter of an hour later.

The list is trusted only if its signature matches the key. A tampered or unsigned list is
refused and nothing from it is shown. When a check fails, Bragnan keeps what the last good
check found and says why. Administrators get one notification per new version, in their
language. The Health center shows **Updates** as needing attention while a newer version is
offered.

## What each version changed

**All versions**, in the same screen, lists every version of the signed list, newest first, with the one that runs and the day each one
first ran here (from the version that added this list on). Press one to read its notes. **Translate** and **Summarize** ask the assistant, with
the model of whoever presses: it gets the notes of the signed list and nothing about the person, and has no tool. The result stays
in the browser, so that reading it again costs nothing. In the terminal: `bragnan versions`, `bragnan versions 0.13.0 --summary`.

## From which version to which

**Go straight to the newest one**: every version includes those before it, and one update costs one backup and one stop. You can
also choose any version in between: each one has its own button, or `./install.sh update --version 0.18.0`. Before you go past
a version marked as having changes that need attention, read its notes too: **Updates** names the ones on your way.

## Updates that install themselves

With the manager, or on a connected platform, corrections (from 1.2.3 to 1.2.4) install themselves at 3:00, on the
clock of the first administrator. In **Administration → Updates**, choose:

- **Which versions**: none, corrections, new features too (1.3.0), or all of them (2.0.0);
- **At what time**. Bragnan stops for about a minute: an hour when nobody uses it is best.

It does what the **Update** button does: the signed list, the backup and the way back are the same. A version marked as
having changes that need attention always waits for someone, and so does every version after it, which has the same changes. One that does not start is put back, and is not tried again by
itself. Administrators get a notification either way.

An instance that was there before this feature is told first, and nothing installs itself during the next 24 hours.

## Updating with Docker Compose

With the [installer](install.md), `./install.sh update` does steps 1, 3 and 4. Once the new version runs, it removes
the images of the versions before from the disk: several GB with the browser of the sandbox. They are downloaded again if you
ever go back. The image of the update's own program goes at the next update. By hand:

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
- **Restore**: the database changed in a way the previous version cannot read. The backup made before
  the update has to come back **together with the version that made it**. Restored alone, it is changed again
  by the version that runs, and the previous one then refuses it.

What was done since the backup is not in it: it stays in the backup made just before going back.

**With the manager**, press **Go back to …** in **Administration → Updates**. It is there while the server holds a backup
made by an earlier version. The files and images of that version are checked against the signed list first, and nothing changes
until they are here. If Bragnan does not start with them, the newer version and its data come back by themselves. In
**Administration → Server**, restoring any backup of an earlier version offers the same.

**With the installer**, on the server:

```sh
./install.sh restore backups/bragnan-20270110T031500Z.tar --with-version
```

**With Docker Compose alone**, the version comes first and starts only once the data is back:

1. `docker compose stop`, then `docker compose up -d postgres`.
2. In `.env`, set `BRAGNAN_VERSION` to the previous version, and put back its `compose.yml` if the newer one replaced it.
3. Restore the database and the files from your backup.
4. `docker compose up -d`.

**On a platform** (Coolify, Dokploy, OpenShip), stop Bragnan, set the previous version, restore the platform's own backup, then
start it.

## Publishing releases (maintainers)

A version tag publishes the list by itself. Once `images.yml` has pushed the images, its
**release list** job:

1. waits for `bragnan-deploy-<version>.tar.gz` from `release.yml`;
2. runs `scripts/release-list.sh`, which writes one entry per version of `CHANGELOG.md` with its
   notes, the address and SHA-256 of their pictures, and for the new version the SHA-256 of the deployment files and each image's digest;
3. signs the list with the `BRAGNAN_UPDATE_SIGNING_KEY` secret and attaches `releases.json` and
   `releases.json.sig` to the release.

Once, before the first release:

```sh
bragnan release keygen --out release.key   # prints the public key
```

- Put the content of `release.key` in the repository secret `BRAGNAN_UPDATE_SIGNING_KEY`, and keep
  a copy offline.
- Set the repository variables `BRAGNAN_UPDATE_PUBLIC_KEY` (the printed key) and
  `BRAGNAN_UPDATE_MANIFEST_URL`, for example `https://get.example.com/releases/releases.json`
  redirecting to `https://github.com/OWNER/REPO/releases/latest/download/releases.json`. Images
  built after that have both built in.

The desktop app has a key of its own, made once with the tool of Tauri:

```sh
pnpm --filter @bragnan/desktop exec tauri signer generate --ci -p "" -w "$PWD/desktop.key"
```

Put the content of `desktop.key` in the repository secret `BRAGNAN_DESKTOP_SIGNING_KEY`, that of `desktop.key.pub` in
`plugins.updater.pubkey` of `apps/desktop/src-tauri/tauri.conf.json`, and keep a copy of the first offline: without it, the
apps that people installed cannot update themselves any more. `release.yml` signs the files and writes their list with
`scripts/desktop-updates.mjs`, which refuses a key that is not the one of the app. Without the secret, the release goes on, with
a warning and no list.

### Telling a Discord channel

Once everything of a version is published, the last job of `images.yml` posts its section of `CHANGELOG.md` to a Discord
channel (`announce.yml`). It is optional: without a secret it does nothing, and whatever goes wrong is a warning that never
fails the release. Set one of these in the secrets of the repository:

| Secrets | Who writes |
| --- | --- |
| `DISCORD_BOT_TOKEN` and `DISCORD_RELEASES_CHANNEL_ID` | Your bot. It needs **View Channel**, **Send Messages** and **Embed Links** in that channel, and **Read Message History** so that a job run twice does not post twice. In an announcement channel, the message is also passed on to the servers that follow it. |
| `DISCORD_RELEASES_WEBHOOK_URL` | The webhook of the channel (its settings, **Integrations**). Used when the bot is not set. |

```sh
gh secret set DISCORD_BOT_TOKEN
gh secret set DISCORD_RELEASES_CHANNEL_ID
```

To see the messages without sending them, run the **Announce** workflow by hand, or
`node .github/scripts/announce-discord.mjs v0.14.0 --dry-run`. Untick **dry_run** in the workflow to announce a version again.

### Signing by hand

By hand, `bragnan release sign releases.json --key release.key` writes `releases.json.sig`. It
refuses a list that instances would reject: another schema, a version that is not semantic, a link
without HTTPS, an unknown channel or rollback value.

```json
{
  "schema": 1,
  "releases": [
    {
      "version": "0.3.0",
      "channel": "stable",
      "date": "2027-01-10",
      "notes": { "en": "What changed…" },
      "images": { "server": "sha256:…", "web": "sha256:…" },
      "bundle": { "url": "https://…/bragnan-deploy-0.3.0.tar.gz", "sha256": "…" },
      "url": "https://…/releases/tag/v0.3.0",
      "rollback": "restore",
      "breaking": false
    }
  ]
}
```

The manager updates only to a version whose list entry has `bundle` and the digests of the images
the install uses.
