# The manager

The manager is a small service next to Bragnan. It does what needs the container engine when an
administrator clicks a button: update, back up, and add or remove an optional part. Without it,
the same pages explain the command to run on the server. See
[ADR-0063](../architecture/adr/0063-the-manager.md) for the reasons behind it.

## Which installs have it

| Install | Manager |
|---|---|
| [Installer](install.md) (`install.sh`) | Set up by default. `--no-manager` leaves it out, `--manager` adds it later. |
| Coolify, Dokploy, OpenShip | Not needed: updates go through the platform's API ([platforms](platforms.md)). |
| All-in-one image, Compose by hand | Not available: the pages show the commands. |

## What it can do

The manager knows a closed list of actions. Each one runs one fixed command of the install's own
`install.sh`, the script you would run by hand:

| Action | Command it runs |
|---|---|
| Update to a version | `install.sh update` from the new version's own files, after checking that version itself |
| Back up now | `./install.sh backup --prune` |
| Restore a backup | `./install.sh restore backups/FILE --tidy`, for a file of the `backups` folder |
| Install or remove the antivirus | `./install.sh component add antivirus` (or `remove`) |
| Install or remove the voice service | `./install.sh component add voice` (or `remove`) |
| Install or remove the part that runs models | `./install.sh component add models` (or `remove`, with `--delete-models` when the box is ticked) |
| Install or remove the code sandbox | `./install.sh component add sandbox` (gVisor must be on the server) |
| Install or remove the email addresses | `./install.sh component add relaynest` (see [Addresses on your domain](own-addresses.md)) |
| Change the memory of a service | `./install.sh memory worker 3072` (in MB, or `default`) |
| Make a verified domain the main one | `./install.sh main-domain NAME` (see [Domains](domains.md)) |
| Restart Bragnan | `./install.sh restart` |
| Restart the server | `./install.sh work pause`, then `systemctl reboot` |

It accepts nothing else. No text from a request reaches a command line, except a version that is
in the signed release list, the name of a file that is in the `backups` folder, a host name (lower-case
letters, digits, hyphens and dots) and a number of megabytes for a service of a fixed list, all checked again
by the manager and by `install.sh`. The main domain is changed from **Administration →
Domains** only, never from the Server tab.

## Where to find it

In **Administration → Server**:

- **Optional parts**: whether each part is installed and running, the memory it needs and what
  the server has free, and an **Install** or **Remove** button.
- **Memory of each service**: what each one uses now and the most it may take, with a **Change** button.
  Only that service starts again, once what is under way has finished; when it does not run with that much
  memory, it goes back to what it had. A service never gets less than it needs to start, nor more than the
  server has.
- **Backups**: when the last good backup was made, its size, whether it is encrypted, a
  **Back up now** button, and a switch for a **nightly backup** at 03:00. If your host already
  backs the server up, say so there: Health stops asking for backups. **Which backups are kept** sets
  how many stay, their age and their total size. The list shows the backups on the server, and **Restore**
  goes back to one, for everybody: what is there now is backed up first, and comes back by itself if Bragnan
  does not start. An encrypted backup shows the command instead, because its key is not on the server. See
  [Restoring](install.md#restoring).
- **Restart**: **Restart Bragnan** stops and starts its services; **Restart the server** restarts the
  machine, with everything else that runs on it, and is not offered where Docker runs without root.
- **Antivirus**: the ClamAV server in use. You can give the address of one you already run, and
  test it.

**Administration → Updates** shows each newer version with its changes, and an **Update** button
that opens a window following the job: checking the files, backing up, downloading, starting.

Every action asks for your password again, unless you signed in less than ten minutes ago;
restarting the server and restoring a backup ask for it every time. Each one is recorded in the audit log.

**Administration → Terminal** opens a shell of the server. The manager starts it, and only with a code that it checks
itself, once somebody allowed it on the server: see [Terminal of the server](server-terminal.md).

## What an update does

1. Reads the release list again and checks its signature. The version must be in it.
2. Downloads the deployment files of that version and checks their SHA-256 against the list.
3. Pulls the images of that version, while the current one still runs.
4. Lets what is under way finish, for two minutes at most. No other work starts meanwhile, and people see a line that
   says so. What is not finished goes on after the update, without losing anything.
5. Backs up.
6. Replaces `install.sh`, `compose.yml` and the Caddy configuration, sets the new version and starts it. People's
   pages wait, then come back by themselves on the new version.
7. Waits for the API to answer. If it does not, it puts the previous files and version back and
   starts them again. Restore the backup from step 5 when the release says that going back needs it.

The last lines the installer printed are kept in the install's `manager/` folder and shown in the
window.

## Security

The manager holds the engine's socket, so whoever controls it controls the machine:

- it listens only on the internal network, where only the API reaches it;
- the API calls it with a token of its own (`secrets/manager.token`), which the installer writes;
- it opens a [terminal](server-terminal.md) only with a code whose key the API does not have;
- the assistant has no tool that reaches it, and its actions are never offered to apps;
- it checks every version against the signed list itself, so a compromised API cannot make it
  install something else.

To turn it off: `./install.sh --no-manager` then `./install.sh install`. The buttons are
then off, with the command of each part beside them.
