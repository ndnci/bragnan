# Installing Bragnan on a Mac

Your Bragnan can live on your own Mac, with no server to rent.

<!-- tabs -->

- [Server or VPS](install.md)
- [Windows](install-windows.md)
- **Mac**
- [Linux computer](install-linux.md)
- [Coolify, Dokploy…](platforms.md)

<!-- /tabs -->

## Before you start

- **Bragnan answers while your Mac is on.** Asleep or turned off, it answers nobody. An automation missed meanwhile does what you chose for it: skipped, or done
  when the Mac is back ([Automations](automations.md)). For an assistant that never sleeps, take a [server](install.md).
- **Nobody else reaches it**: its address, `http://localhost:3000`, opens on this Mac only.

There are two ways:

- [**With the app**](#with-the-app), which has everything. It is **on trial**: nobody confirmed it on a real Mac yet.
- [**With Docker Desktop**](#with-docker-desktop), which lacks the programs run by the assistant, its own browser, voice on this computer, and updates with a
  button. Your conversations, memory, tasks, email and calendars are all there.

## With the app

1. Install [the app for Mac](../guide/desktop.md#install-it) and open it.
2. Choose **Install Bragnan on this computer**, tick what you want, and press **Install**. The app makes a small Linux machine for it, apart from your files.
3. Your browser opens to make your account.

The app then keeps Bragnan on and starts with your session. [The guide of the app](../guide/desktop.md#install-bragnan-itself-on-this-computer) says the rest. If
something goes wrong, [tell us](@REPOSITORY@/issues): that is what the trial is for.

## With Docker Desktop

1. Install [Docker Desktop](https://docs.docker.com/desktop/setup/install/mac-install/), for the processor of your Mac, and open it. In its settings, tick
   **Start Docker Desktop when you sign in to your computer**.
2. Open **Terminal** and paste this line:

   ```sh
   docker run -d --name bragnan --restart unless-stopped -p 127.0.0.1:3000:3000 -v bragnan-data:/data ghcr.io/<owner>/bragnan
   ```

3. Create your account. The password is asked without showing it:

   ```sh
   docker exec -it bragnan bragnan admin create --email you@example.org --name "Your name"
   ```

4. Open `http://localhost:3000` in your browser.

It comes back by itself with Docker Desktop. [All in one container](all-in-one.md) says how to back it up and update it.

## Models on this Mac

Do you run Ollama on this Mac? From Bragnan, its address is `http://host.docker.internal:11434`. Tick **Allow a private network address** when you add it
([Models](../guide/models.md)).

## Moving to a server later

Your backup goes with you: back up here, install on the server with the same version, and [restore the file](install.md#restoring).

## Remove it

With the app: **Remove Bragnan from this computer**, in its window.

With Docker Desktop: `docker rm -f bragnan` stops and removes it. Your data stays in the volume `bragnan-data` until you delete it in Docker Desktop.

## The app for Mac

[The app for computers](../guide/desktop.md) installs Bragnan here, and also opens one that already runs, here or elsewhere. If you installed yours another
way, give it the address `http://localhost:3000`. It also lets your assistant [work on this Mac](../guide/computers.md), if you want it to.
