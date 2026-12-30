# ADR-0267: Going back to an earlier version, with its backup

- Status: accepted
- Date: 2026-12-30
- Completes: ADR-0063 (the manager), ADR-0136 (going back), ADR-0229 (updates past several versions)

## Context

Most versions change the database, and an earlier one refuses a database that it does not know. The release list, the app and the
guide all said: restore the backup made before the update, then start the earlier version. It did not work. The restore starts the
version that runs, which changes the restored database at once, and the earlier version refuses it again. It was found by doing what
the text said on a Windows computer updated from 0.27.0 to 0.28.0. Nothing was lost, since the installer puts back what was there,
but nobody could go back.

## Decision

- **The version comes back with the backup**, in one operation: `install.sh restore FILE --with-version`. A backup already says
  which version made it. The deployment files, the settings that follow the version and the images are those of that version, and
  its services start only once its database is there.
- **Everything is downloaded first**, while the newer version still runs. If something is missing, nothing changes.
- **A way out of the way back**: if the earlier version does not start, the files, the settings, the database and the vault key of
  before come back, as with any restore.
- **The manager takes files and images from the signed release list**, as for an update. The version is read from the backup of its
  own list; the request only says whether it is wanted, and never names one.
- **In the app**, Updates offers **Go back to …** while there is a backup made by an earlier version. Restoring such a backup from the list
  of the server has the same choice, off at first: somebody who only wants their data back keeps the version that runs. The password is
  asked, as for every restore.

## Consequences

- What was done after the backup is lost for the earlier version. It is said before the start, and kept in the backup made just
  before.
- An encrypted backup is restored from the server, as before: what opens it is not there.
- An instance managed by a platform, or by Docker Compose alone, goes back by hand: the guide says in which order.
- `scripts/test-update.sh` goes back to a real earlier version after each update it tries.
