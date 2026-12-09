# App registries

A registry is a reviewed list of apps that many Bragnan instances can read. Anyone can run one:
the project, a club, a company. Each instance chooses which registries it reads; nothing is
configured by default. Design: [ADR-0020](../architecture/adr/0020-app-registries.md).

A registry is a base URL and an Ed25519 public key. Under the URL it serves `index.json` (the
list), `index.json.sig` (its signature) and `packages/<checksum>.bragnan`.

## Publish your app

1. Sign your package and check it can be published (it needs a screenshot of the app at work and
   a homepage or author link):

   ```sh
   bragnan app validate app --publish
   bragnan app package app --out my-app.bragnan --key publisher.key
   ```

   Keep `publisher.key`: every later version of the app must be signed with the same key.

2. Submit it to an instance that serves a registry, from its **Apps → Publish** page, or from
   your computer with an API token of your account there (Your account → Devices → API tokens,
   full access):

   ```sh
   bragnan app submit my-app.bragnan --registry https://apps.example.org \
     --token-file token.txt --notes "What changed and how to try it"
   ```

3. Automatic checks run at once: signature, screenshots and link, licence file, the WebAssembly
   module, a version newer than the last one published, the same publisher key as before, the
   permissions that reach outside, blocks. If one fails, the submission is marked not published
   with the list of checks; fix the package and submit again.
4. An administrator of the registry reviews it and publishes it or explains what to change. You
   are notified either way. A version waiting for review can be withdrawn.

## Read a registry on your instance

Ask the registry for its base URL and public key (its Apps → Publish page shows the exact line),
then add it:

```sh
BRAGNAN_APP_REGISTRIES=https://apps.example.org/api/v1/registry/|<public key>
```

Several registries are separated by commas. Restart the API, then in **Apps → Registries**:

- **Refresh** reads the index. It is used only if its signature matches the key you configured,
  and never if it is older than the last one read (so a removed version cannot come back).
- **Add to catalogue** downloads one version, checks it against the index and adds it to your
  catalogue. People then install or update it as usual, after reviewing its permissions.

A registry only suggests: nothing is added without an administrator, and your own blocks always
win. When a registry unpublishes a version, it disappears from the index at your next refresh;
if people already installed it, block it on your instance.

## Run a registry

### From a Bragnan instance

```sh
bragnan app keygen --out registry.key        # prints the public key to share
BRAGNAN_REGISTRY_KEY_FILE=/run/secrets/registry.key
BRAGNAN_REGISTRY_NAME="Club apps"
```

The index is then public at `<BRAGNAN_PUBLIC_URL>/api/v1/registry/`. Signed-in people submit from
**Apps → Publish**; administrators review there: checks, permissions (what is new since the last
version), screenshots, documents and every file with its digest. Publishing or unpublishing
signs a new index at once.

Keep the key out of the database and backups of the database; if it leaks, create a new one and
tell the instances that read your registry to replace the public key.

### As static files

Any web server can host a registry built on your computer:

```sh
bragnan app registry-build --dir ./registry --key registry.key --name "Club apps" my-app.bragnan
```

Run it again to add packages. To remove a version, delete its file from `registry/packages/` and
run it again: the serial goes up, so instances drop it at their next refresh. Upload the folder
as is; instances read `<URL of the folder>/|<public key>`.
