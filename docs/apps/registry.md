# The app catalog

The app catalog is the reviewed list of apps every Bragnan instance can search, install from and
publish to. Design: [ADR-0065](../architecture/adr/0065-apps-catalog-and-package-format-2.md);
the HTTP contract both sides implement: [App catalog API](../architecture/registry-api.md).

## Find and install an app

Open **Apps**. The instance's apps, your drafts and the catalog's apps are listed together, one
card each; search, a category and the **Installed** and **Updates** filters narrow the list. A
card's button does what fits: **Install**, **Update**, **Turn on** or **Turn off**, **Request** or
**Publish**. The card opens the app's page: its README, screenshots, versions with what changed in
each, the permissions it asks for and, once installed, its settings.

Installing an app from the catalog:

1. The instance downloads the version, checks that its checksum, size and publisher match what
   the catalog signed, and that this version of Bragnan can run it (the manifest's `bragnan`
   range). Anything that does not match is refused.
2. The app is added to the instance, then installed for you after you review its permissions.
   Other people of the instance install it for themselves, if they want it; nothing they do with
   it (data, secrets, settings) reaches you, and the other way round.

Updates work the same way: the card says when a newer version fits this Bragnan, and an update that
asks for more permissions waits for you to accept them.

## Who may install

By default only administrators bring a new app onto the instance. Members see **Request** instead:
they can say why they need it, the administrators are notified and see the requests on the app's
page, and the member is told when the app is ready or the request declined. An app already on the
instance can always be installed by anyone.

**Administration → Apps → Who installs apps** lets members install from the catalog too, up to a
number of different apps for the workspace (10 by default). New versions of an app already there
do not count.

## Publish an app

Ask your assistant to write the app, or write it yourself, in format 2: a `README.md`, the
`bragnan` versions it works with and one to three `categories` (see
[Manifest](manifest.md#format-2)). Then press **Publish** on its card, or ask the assistant to
publish it: you confirm that you read its files, the package is signed with this instance's key
and sent to the catalog. The catalog's reviewers accept it or explain why not; the card shows
**In review**, then **Published** or **Not accepted**, and you are notified.

### The security review

Before an app the assistant wrote can be sent, its security is reviewed: your assistant's model reads all of its
files and compares what the code does with what the app says and asks for (permissions, data sent elsewhere,
secrets, hidden code, orders given to an assistant, unsafe use of what someone typed). Start it on the draft or in
the **Publish** window; when the assistant publishes, it starts by itself. It takes a few minutes and uses your
model, within your budgets.

- **Critical**: the app would harm the people who install it. It cannot be sent until this is fixed; ask your
  assistant to fix it, build the app and review it again.
- **High**, **Medium**, **Low**: shown for you to decide. The catalog's reviewers receive them with the app.

The review counts for the files it read: any change needs a new one. It can miss something, so it replaces neither
your own reading nor the catalog's reviewers ([ADR-0115](../architecture/adr/0115-security-review-of-apps.md)).

## Which catalog

An instance reads one catalog: the one it was built with, unless its administrator sets another
one in the configuration. The interface never offers to change it.

| Setting                           | Meaning                                                         |
| --------------------------------- | --------------------------------------------------------------- |
| `BRAGNAN_APP_REGISTRY_URL`        | Another catalog's base URL, or `off` for none.                  |
| `BRAGNAN_APP_REGISTRY_PUBLIC_KEY` | That catalog's Ed25519 public key (32 bytes, base64). Required. |

Release images are built with the project's catalog (`BRAGNAN_DEFAULT_APP_REGISTRY_URL` and
`BRAGNAN_DEFAULT_APP_REGISTRY_PUBLIC_KEY`, set by the image build from the repository's
configuration). A build without them has no catalog: the Apps screen then lists the instance's
own apps only.

To try the catalog locally, `cargo run -p bragnan-apps --features fake-registry --example
fake_registry -- <folder of .bragnan files>` serves a test catalog and prints the two settings to
use. It exists for tests and development only.

## Registries of ADR-0020

The signed `index.json` registries of [ADR-0020](../architecture/adr/0020-app-registries.md)
(`BRAGNAN_APP_REGISTRIES`, `BRAGNAN_REGISTRY_KEY`, `bragnan app registry-build`, `bragnan app
submit`) still work from the command line and the API, but the interface no longer shows them:
the app catalog replaces them.
