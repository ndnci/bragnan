# Installing Bragnan on a Mac

Your Bragnan can live on your own Mac, with no server to rent. It runs in Docker, beside your other apps.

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
- **What is not there**: programs run by the assistant, its own browser, voice on this computer, and updates with a button. They need Linux. Your conversations,
  memory, tasks, email and calendars are all there.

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

`docker rm -f bragnan` stops and removes it. Your data stays in the volume `bragnan-data` until you delete it in Docker Desktop.

## The app for Mac

[The app for computers](../guide/desktop.md) is another thing: a window for a Bragnan that already runs, here or elsewhere. Give it the address
`http://localhost:3000`. It also lets your assistant [work on this Mac](../guide/computers.md), if you want it to.
