# Installing Bragnan on Windows

Your Bragnan can live on your own PC, with no server to rent. Bragnan is made for Linux, which Windows 10 and 11 can run by themselves:
nothing of Windows is replaced.

<!-- tabs -->

- [Server or VPS](install.md)
- **Windows**
- [Mac](install-mac.md)
- [Linux computer](install-linux.md)
- [Coolify, Dokploy…](platforms.md)

<!-- /tabs -->

## Before you start

- **Bragnan answers while your PC is on.** Asleep or turned off, it answers nobody, not even on your phone. An automation missed meanwhile does what
  you chose for it: skipped, or done when the PC is back ([Automations](automations.md)). For an assistant that never sleeps, take a [server](install.md).
- **Your PC**: Windows 11, or Windows 10 version 2004 and later, with 8 GB of memory and 20 GB free. Virtualization has to be on: the Task Manager says so in
  **Performance → CPU**.
- **Nobody else reaches it**: its address, `http://localhost:3000`, opens on this PC only.

| | [With the app](#with-the-app) | [Docker Desktop](#quick-with-docker-desktop) | [By hand, in WSL](#complete-in-wsl) |
|---|---|---|---|
| What you do | press **Install** | install Docker Desktop, then type one command | type the commands yourself |
| Conversations, memory, tasks, email, calendars | yes | yes | yes |
| Programs, the browser of the assistant, voice on this PC | yes | no | yes |
| Updates and backups with a button | yes | no | yes |
| Open it from your phone, away from this PC | yes | no | [yes](#from-your-phone) |

The first is the simplest, and has everything. You can [move](#moving) from one to another later, with everything you have.

## With the app

1. Install [the app for Windows](../guide/desktop.md#install-it) and open it.
2. Choose **Install Bragnan on this computer**, tick what you want, and press **Install**.
3. If Windows asks for your agreement, accept: it turns on the Linux it already has. It then has to restart once, and the app goes on by itself.
4. Your browser opens to make your account.

The app then keeps Bragnan on and starts with your session. [The guide of the app](../guide/desktop.md#install-bragnan-itself-on-this-computer) says the rest:
your phone, copies, and how to remove it.

## Quick, with Docker Desktop

1. Install [Docker Desktop](https://docs.docker.com/desktop/setup/install/windows-install/) and open it. In its settings, tick **Start Docker Desktop when you
   sign in to your computer**.
2. Open **PowerShell** from the Start menu and paste this line:

   ```powershell
   docker run -d --name bragnan --restart unless-stopped -p 127.0.0.1:3000:3000 -v bragnan-data:/data ghcr.io/<owner>/bragnan
   ```

3. Create your account. The password is asked without showing it:

   ```powershell
   docker exec -it bragnan bragnan admin create --email you@example.org --name "Your name"
   ```

4. Open `http://localhost:3000` in your browser.

It comes back by itself with Docker Desktop. [All in one container](all-in-one.md) says how to back it up and update it.

## Complete, in WSL

WSL is the Linux that Microsoft makes for Windows.

1. Open **PowerShell** as an administrator (right click on it, in the Start menu) and paste this line. On a PC that never had WSL, it only turns WSL on: restart
   the PC when it says so, then paste **the same line again** to get Ubuntu.

   ```powershell
   wsl --install -d Ubuntu-24.04
   ```

2. **Ubuntu** opens, or open it from the Start menu. It asks for a name and a password, for this Linux only.
3. In the window of Ubuntu, start the installer:

   ```sh
   curl -fsSL @INSTALL_URL@ | sudo bash
   ```

4. Leave the domain empty when it asks for one: Bragnan is for this PC. Accept Docker when it offers to install it, and choose the parts you want.
5. It ends on the address to open in your browser, on Windows.

### Keep it running

Windows stops a Linux that no window uses, and Bragnan with it. To start it when you sign in, and keep it, paste this once in PowerShell:

```powershell
$run = 'wscript.shell'
$file = Join-Path ([Environment]::GetFolderPath('Startup')) 'Bragnan.lnk'
$link = (New-Object -ComObject $run).CreateShortcut($file)
$link.TargetPath = 'wsl.exe'
$link.Arguments = '-d Ubuntu-24.04 --exec sleep infinity'
$link.WindowStyle = 7
$link.Save()
Start-Process $file
```

It puts **Bragnan** among the programs that start with your session: it answers about a minute after you sign in. Its window, a penguin, stays small in the
taskbar: leave it there, closing it stops Bragnan. To go back, delete the shortcut (`shell:startup` in the Run window).

### From your phone

In the window of Ubuntu, this gives your Bragnan an address that your own devices reach, with nothing to open in your router:

```sh
sudo /opt/bragnan/install.sh way-in tailscale
```

It is explained in [A way in without an open port](way-in.md). The PC has to be on.

## Models on this PC

Do you run Ollama on Windows? Bragnan is in its own Linux: `localhost` is not your Windows there. In Ollama's settings, allow it to be reached from the network, then
add it in Bragnan with the address of your PC on your network, and tick **Allow a private network address** there ([Models](../guide/models.md)). The complete
install can also [run models by itself](local-models.md).

## Moving

A backup goes from one way of running Bragnan to any other: from the quick one to the complete one, or from this PC to a server later. Back up here, install there with the same
version, and [restore the file](install.md#restoring).

## Remove it

- Quick: `docker rm -f bragnan` stops and removes it. Your data stays in the volume `bragnan-data` until you delete it in Docker Desktop.
- Complete: `sudo /opt/bragnan/install.sh uninstall` in Ubuntu, and delete the shortcut above. Your data stays there too.
- With the app: **Remove Bragnan from this computer**, in its window.
- `wsl --unregister Ubuntu-24.04` deletes this Linux **and everything in it, your data included**.

## The app for Windows

[The app for computers](../guide/desktop.md) installs Bragnan here, and also opens one that already runs, here or elsewhere. If you installed yours another
way, give it the address `http://localhost:3000`. It also lets your assistant [work on this PC](../guide/computers.md), if you want it to.
