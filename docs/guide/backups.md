# Your backups

Each person can back up everything they have in Bragnan and go back to it, without touching what the
others have. Open **My Bragnan → Backups**.
([ADR-0136](../architecture/adr/0136-going-back.md))

The backups of the whole instance are the administrator's: see
[Backups](../operations/install.md#backups).

## Make one

Press **Back up now**. It takes a few seconds, and you can keep working meanwhile. You keep up to ten
backups that you asked for; delete one to make another.

Bragnan also makes one by itself just before it changes a lot at once:

- before an [import from another assistant](import-from-another-assistant.md);
- before an import is undone;
- before you go back to another backup.

The last five of those are kept.

A backup is encrypted and stays on your server. Each card says what it holds, what it weighs, and how much
room it takes for files that you deleted since.

## Go back

Press **Restore** on a backup. Your password is asked when you signed in more than ten minutes ago. Then:

1. What you have now is backed up.
2. What you deleted since comes back, what changed is again as it was, and what you added goes away.
3. The page says how many things moved.

It is done whole or not at all: if something goes wrong, you have what you had before. Bragnan takes no
new request from you until it ends, and refuses to start while a request or an import is under way.

To come back to where you were, restore the backup called **Before going back**.

## Undo an import only

When only an import went wrong, you do not need to go back to a backup: open **My Bragnan → Import** and
press **Undo this import**. What it brought goes away, and what you did since stays. Its files go to the
trash, and its archive is kept so that you can import it again.

## What does not go back

- **Your account**: your password, how you sign in, and your devices.
- **What you share and what you allowed**: something you took back since does not come back by itself.
- **Connections to other services**: mail, chat apps, GitHub, online drives and calendars. What is there stays there.
- **What was spent.**
- **[Private requests](private-requests.md)**, which are never in a backup.
- **Robots, trained models and workshops.**

## Good to know

- These backups are on the same server as Bragnan: they protect you from a mistake, not from the loss of
  the server. For that, the administrator makes
  [backups of the instance](../operations/install.md#backups) and copies them elsewhere.
- From a terminal, `bragnan open backups` opens the page.
- Bragnan can tell you where your backups are, but it never goes back to one for you.
