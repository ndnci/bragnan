# Drives: Google Drive, OneDrive, Dropbox, WebDAV and S3

People can connect their own drives next to Bragnan's files: Google Drive, OneDrive, Dropbox, a
Nextcloud (or any WebDAV server) and an S3 bucket. Design: ADR-0072.

- **Each drive belongs to one person.** Nobody else sees it, nor their assistant, unless an
  administrator shares one of their own drives with a workspace (see below).
- **Bragnan's files stay the main storage.** Nothing is synchronised: a drive is read or changed
  when someone asks. A file copied into Bragnan's files counts toward the quota and is scanned
  like any upload.
- **Where:** My Bragnan → Drives to connect one; Files, then the source list above the files, to
  browse it.

The assistant can list, search and read a drive (what it reads is treated as data, never as
instructions). Writing a file asks the person first; deleting asks every time.

## WebDAV, Nextcloud and S3

Nothing to configure. People give the address, the user name and the password (a Nextcloud app
password is best), or the endpoint, region, bucket and keys of an S3 bucket. Bragnan tries the
drive before saving it; passwords and keys are kept encrypted.

Addresses must be public. A server on a private network (a NAS at home, a MinIO next to Bragnan)
can be connected by an **administrator** only, who ticks "On a private network" in the form.

## Google Drive, OneDrive and Dropbox

Off until the administrator registers Bragnan as an app at the service. Until then the button
is shown, off, with the reason; administrators have a button to set it up. The redirect URI to
register is always:

```
<BRAGNAN_PUBLIC_URL>/api/v1/oauth/callback
```

Enter the client ID and the secret in **Administration → Connected services**: they are checked,
sealed, and used at once. Or set the variables below in the environment of **both the API and the
worker**, then restart them: they win over the app ([Settings](settings.md)). The
same Google and Microsoft apps serve email sign-in (docs/operations/oauth.md): add the drive
scopes to them.

### Google Drive

1. In the Google Cloud console, enable the **Google Drive API** for the project and create (or
   reuse) an OAuth client of type **Web application** with the redirect URI above.
2. Add the scopes `openid`, `email` and `https://www.googleapis.com/auth/drive.file` to the
   consent screen.

```
BRAGNAN_OAUTH_GOOGLE_CLIENT_ID=1234-abc.apps.googleusercontent.com
BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET_FILE=/run/secrets/bragnan/google-oauth-secret
```

`drive.file` is the narrowest scope: Google lists it as non-sensitive, so no review is needed,
but Bragnan then sees **only the files it put in the drive itself**. The page says so next to
the drive.

To let Bragnan see every file, choose **The whole drive** under Google in Connected services (or set
`BRAGNAN_OAUTH_GOOGLE_DRIVE_ACCESS=full`): Bragnan then asks
for `https://www.googleapis.com/auth/drive`. That scope is **restricted**: until Google verifies
the app, only the test users listed on the consent screen can sign in, which suits a personal or
family instance. **A hosted service open to others needs Google's restricted scope verification,
including an independent security assessment, before it can use full access.** People who signed
in before the change sign in again (Drives, Sign in again).

### OneDrive

1. In Microsoft Entra ID → App registrations, use the app of email sign-in or register one with
   a **Web** redirect URI (above).
2. Add the delegated permissions `Files.ReadWrite`, `offline_access`, `openid` and `email`.

```
BRAGNAN_OAUTH_MICROSOFT_CLIENT_ID=00000000-0000-0000-0000-000000000000
BRAGNAN_OAUTH_MICROSOFT_CLIENT_SECRET_FILE=/run/secrets/bragnan/microsoft-oauth-secret
BRAGNAN_OAUTH_MICROSOFT_TENANT=common
```

`Files.ReadWrite` reaches the person's own files, not the files others share with them. Microsoft
offers no revocation endpoint: after removing the drive, people should also remove the app in
their account's security settings. The page tells them.

### Dropbox

1. In the Dropbox App Console, create an app with **Scoped access** and **Full Dropbox** (or
   **App folder** to limit Bragnan to one folder).
2. Under Permissions, tick `account_info.read`, `files.metadata.read`, `files.content.read`,
   `files.content.write` and `openid`, `email` (OpenID Connect).
3. Under Settings, add the redirect URI above.

```
BRAGNAN_OAUTH_DROPBOX_CLIENT_ID=abcdefghijklmno
BRAGNAN_OAUTH_DROPBOX_CLIENT_SECRET_FILE=/run/secrets/bragnan/dropbox-oauth-secret
```

Bragnan asks for a refresh token and revokes it when the drive is removed.

### Other settings

| Setting | Default | What it does |
|---|---|---|
| `BRAGNAN_OAUTH_GOOGLE_DRIVE_ACCESS` | `file` | `full` asks Google for every file (restricted scope, see above) |
| `BRAGNAN_OAUTH_DROPBOX_AUTH_URL`, `_TOKEN_URL`, `_REVOKE_URL` | Dropbox's | Replace the endpoints (a test server) |
| `BRAGNAN_DRIVES_GOOGLE_URL` | `https://www.googleapis.com` | Google Drive API, for tests |
| `BRAGNAN_DRIVES_MICROSOFT_URL` | `https://graph.microsoft.com/v1.0` | Microsoft Graph, for tests |
| `BRAGNAN_DRIVES_DROPBOX_URL`, `_CONTENT_URL` | `https://api.dropboxapi.com`, `https://content.dropboxapi.com` | Dropbox API, for tests |

Outside production, an `http://` address on the loopback is accepted for these (a stand-in);
in production they must be `https://`.

## Sharing a drive with a workspace

An **instance administrator** can share one of their own drives with shared workspaces they
belong to: Drives, the drive's menu, Share. For each workspace, choose whether members may only
open and copy files, or also upload, rename and delete. Members see the drive in Files with its
owner's name, never its address or account, and their assistant can use it with the same
rights. Sharing is taken back at once by unticking the workspace.

People who are not administrators cannot share their drives.

## Folders kept in the memory

In **Memory → Documents**, **Choose a folder** keeps the documents of a folder of your drive in Bragnan's memory: it finds and quotes them
as any other document, without being told where they are. The folders inside are included. In a terminal:
`bragnan memory folders add "Nextcloud" "Work/Contracts"`.

| | |
|---|---|
| What is read | PDF, Word, Excel, PowerPoint, Google Docs, Sheets and Slides, text, Markdown, web pages and emails, up to 25 MB each. Not pictures, sounds and videos, nor hidden files |
| How often | As soon as you choose it, then every 6 hours, or at once with **Check now**. A new folder is read 25 documents at a time, every five minutes |
| How much | 20 folders for each person; in each one, 500 documents, 500 MB, and 8 folders deep. A folder that holds more says so: choose the folders inside instead |
| A file changes | It is read again, and takes the place of the version before |
| A file leaves the folder | It is forgotten a day later, unless the folder holds more than is kept: nothing then says what is gone |
| You make Bragnan forget a document | It does not come back, even when its file changes |
| The drive fails | Bragnan tries again later and later for about three days, then stops. The card says why, and **Check now** starts over |

Your files are never changed. An administrator turns it off for everyone in **Administration → Features → Folders kept up to date**, or with
`BRAGNAN_FEATURE_KEPT_FOLDERS=off`: nothing is looked at any more, and what was read stays until its owner forgets it.

## Limits

| | Largest upload | Delete goes to | Notes |
|---|---|---|---|
| Google Drive | the service's | its trash | Google Docs, Sheets, Slides and Drawings are downloaded as DOCX, XLSX, PPTX and PNG (10 MB at most, Google's export limit); forms, sites and maps are refused |
| OneDrive | 250 MB | its recycle bin | |
| Dropbox | 150 MiB | its deleted files | |
| WebDAV | `BRAGNAN_MAX_UPLOAD_MB` | gone for good | Search looks into 40 folders at most |
| S3 | 5 GB | gone for good | Folders are key prefixes: they cannot be renamed or deleted |

An upload never replaces a file of the same name, and a rename never overwrites one (Dropbox and
OneDrive give the new file a new name instead).

## When something goes wrong

| State | What to do |
|---|---|
| Sign in again | The service no longer accepts Bragnan's access (password changed, access removed). Use **Sign in again** on the drive. |
| Not reachable | The drive did not answer. **Check** tries again. |
| Refused | The server refused the user name, password or key. Remove the drive and connect it again. |

## What is stored

The drive's name, kind and non-secret settings (address and user name, bucket and endpoint, or
the account), its state, and who it is shared with. WebDAV passwords and S3 secret keys are
encrypted with the tenant key; tokens of signed-in drives are kept with the other connected
accounts (docs/operations/oauth.md). Nothing a drive holds is stored unless a person copies it
into Bragnan's files or keeps its folder in their memory. Every change (connect, share, upload, rename, delete, copy) is audited
without file contents.
