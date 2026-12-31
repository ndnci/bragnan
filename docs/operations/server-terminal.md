# Terminal of the server

Administrators can open a terminal of the server in **Administration → Terminal**, on a computer or on a phone, to repair something without
another program. It is off on every instance until you turn it on.

Your assistant has no part in it: it cannot open a terminal, type in it or read it.

## Turning it on

1. In **Administration → Features**, turn on **Terminal of the server** (or set `BRAGNAN_FEATURE_SERVER_TERMINAL=on`).
2. On the server, run this once, in the folder of the install:

   ```sh
   sudo ./install.sh terminal on
   ```

   It shows a QR code. Scan it with an authenticator app (Google Authenticator, Aegis, 1Password…).
3. In **Administration → Terminal**, type the six digits the app shows.

### Why a command on the server

A terminal can do anything on the server. If a button allowed it, somebody who took over an administrator's account, or found a fault in Bragnan,
would have the whole machine. With this command, only somebody who already has access to the server can allow it. Bragnan never sees the key behind the
codes: its [manager](manager.md) keeps it and checks each code itself.

## Using it

- Each terminal asks for a new code. A code works once. After five wrong ones, every code is refused for 15 minutes.
- You have the shell of the person who owns the folder of the install, usually `root` for `/opt/bragnan`.
- On a phone, a row under the terminal has the keys a phone lacks: Ctrl, Esc, Tab and the arrows.
- If the connection is lost, the terminal comes back with what it showed.

It closes by itself:

| When | After |
|---|---|
| Nothing is typed | 15 minutes |
| No screen shows it: the page was left or closed | 60 seconds |
| In any case | 8 hours |
| The manager is updated or stopped | at once |

A command that still runs in it is stopped. For one that takes long, use `tmux` or `systemd-run`, as over SSH.

## Who knows

- Everybody in charge of the server gets a notification when a terminal is opened.
- The audit log says who opened it and when, and which codes were refused.
- The file `manager/terminal.log`, in the folder of the install, says the same, and Bragnan cannot change it.

What is typed and what is shown is not kept anywhere.

## Turning it off

```sh
sudo ./install.sh terminal off
```

This closes the terminals that are open within a few seconds and forgets the key. Turning the feature off in **Administration → Features** closes them too, and keeps the key.

Lost your phone? Run `terminal on` again: it makes another key, and the one before opens nothing any more.

## Where it is not available

- **Without the manager**: on Coolify, Dokploy or OpenShip, and with the all-in-one image.
- **When Docker or Podman runs without root**: its containers have no hold on the machine.

The screen says which one it is. The reasons behind all this are in
[ADR-0263](../architecture/adr/0263-a-terminal-of-the-server-in-administration.md).
