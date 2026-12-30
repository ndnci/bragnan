# Installing Bragnan on a Linux computer

Your Bragnan can live on your own computer, with no server to rent. The installer is the one of servers, and leaves your other programs alone.

<!-- tabs -->

- [Server or VPS](install.md)
- [Windows](install-windows.md)
- [Mac](install-mac.md)
- **Linux**
- [Coolify, Dokploy…](platforms.md)
- [Docker or Podman](all-in-one.md)

<!-- /tabs -->

## Before you start

- **Bragnan answers while your computer is on.** Asleep or turned off, it answers nobody. An automation missed meanwhile does what you chose for it: skipped, or
  done when the computer is back ([Automations](automations.md)). For an assistant that never sleeps, take a [server](install.md), or leave a small computer on at home.
- **Your computer**: 4 GB of memory and 10 GB free, on an Intel, AMD or ARM processor.
- **Nobody else reaches it** unless you ask for it: its address opens on this computer only.

## With the app

[The app for computers](../guide/desktop.md#install-it) can do all of what follows without a command: open it, choose **Install Bragnan on this computer**, tick
what you want, and press **Install**. Your system asks for your password. It is the same installer, and you can go on with its commands afterwards.

## Everything, with the installer

```sh
curl -fsSL @INSTALL_URL@ | sudo bash
```

1. Leave the domain empty when it asks for one: Bragnan is for this computer.
2. Accept Docker when it offers to install it, and choose the parts you want: programs, search, voice, models.
3. Create your account, and open the address it ends on.

It starts with the computer. [Installing](install.md) covers how to check the installer first, every option, updates and backups.

## Only to try it, in one container

With Docker or Podman, one line is enough. It has no programs run by the assistant, no browser of its own and no voice on this computer:

```sh
docker run -d --name bragnan --restart unless-stopped -p 127.0.0.1:3000:3000 -v bragnan-data:/data ghcr.io/<owner>/bragnan
docker exec -it bragnan bragnan admin create --email you@example.org --name "Your name"
```

Open `http://localhost:3000`. [All in one container](all-in-one.md) covers the rest, and a backup taken there is restored by the installer later.

## From your phone

This gives your Bragnan an address that your own devices reach, with nothing to open in your router:

```sh
sudo /opt/bragnan/install.sh way-in tailscale
```

It is explained in [A way in without an open port](way-in.md).

## Remove it

`sudo /opt/bragnan/install.sh uninstall` removes the containers. Your data stays, and it prints the commands that would delete it.
