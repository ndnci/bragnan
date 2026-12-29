# ADR-0231: Bragnan on one's own computer, from the app

- Status: accepted
- Date: 2026-12-29

## Context

Bragnan needs Linux and Docker. On a server, one command installs it. On a computer, the guide asked for Docker Desktop or for commands in WSL, and
the simple way lacked programs, the browser and voice. Other assistants are an app that one downloads and opens. Our app for computers
([ADR-0143](0143-a-desktop-app-that-opens-the-instance.md)) only opened a Bragnan that existed.

## Decision

- **One installer.** The app carries `install.sh` of its own version and runs it. There is no second way to install, update, back up or repair, and nothing
  of a Bragnan installed so differs from one on a server.
- **Where it runs**

  | System | Linux |
  |---|---|
  | Windows | its own, in WSL 2, named `Bragnan`: Ubuntu 24.04 from Microsoft's list. It sees neither the disks nor the programs of Windows (`automount` and `interop` off) |
  | macOS | a small machine made by Lima, whose version and checksums are those of `deploy/vm/lima.lock`. Nothing of the Mac is shared |
  | Linux | this very system, through `pkexec` |

- **The installer says where it is.** With `--progress`, it also writes one line for each thing a program has to know (`@bragnan part download`). The app reads
  these lines and nothing else of what it prints: a text can change without breaking the app.
- **What the person sees**: what the computer has and what is needed, the parts to tick, then the step it is at. When it stops, the exact words of the
  program, and **Try again**, which goes on from there. Nothing tries again by itself.
- **When Windows has to restart**, the app keeps where it was, starts with the session, and goes on. It knows a restart from the time the computer started, not
  from its own.
- **The app keeps it on.** Windows stops a Linux that no program uses: the app keeps one there that does nothing. When it ends, it is started again
  five times at most, less and less often ([ADR-0127](0127-never-exhaust-the-host.md)). **Quit** says that Bragnan stops, and turns its Linux off
  as a computer is.
- **The account is made in the browser**, with the one-time link. Once it exists, the app connects this computer the usual way.
- **Only its own page can ask for any of it** (`capabilities/home.json`): the window of a Bragnan has no command, and cannot install or remove anything.
- **Its port is chosen on the computer**, the first free from 27246 (the first letters of Bragnan on the keys of a phone: 3000 is what many programs take), and is open on
  this computer alone. The app never shows it: this Bragnan is called "Bragnan on this computer", and a button opens it in the browser. For a phone, the app starts the way in through Tailscale
  ([ADR-0210](0210-a-way-in-without-an-open-port.md)), and opens the page where Tailscale asks to sign in: no other address said by a program is opened.
- **Its address is `http://localhost`**, not `127.0.0.1`: browsers keep a passkey for a name, never for a number.
- **Its disk is told the truth.** WSL says that a disk of 1 TB is free, whatever the computer has: Bragnan would never see it fill up. The disk of its Linux
  is made for what is free at the installation, a tenth of it left to the computer (15 GB at least, and 60 GB at most on a Mac). It grows when the app starts,
  once there is a quarter more room.
- **Removing it** deletes the Linux of Windows or of a Mac with all it holds, after a question that offers a copy first. On Linux the installer removes the
  programs and leaves the data, as it always did: no program of ours deletes data that lies among the system's.

## Consequences

- The app is updated on its own, and Bragnan on its own, by its manager. The installer of the app only serves the first installation; what follows uses
  the one beside Bragnan.
- A computer that is off or asleep answers nobody. The app and the guide say it before anything is installed.
- On a Mac it is on trial until somebody confirmed it on a real one.
- The files of Windows and macOS are not signed by Microsoft nor Apple: the warning of the first start stays.

## Not chosen

- **Docker Desktop**: another program to install and to accept the license of, and without gVisor.
- **Bragnan built for Windows**: PostgreSQL, the sandbox and the services are made for Linux. It would be a second product to keep.
- **The person's own Ubuntu in WSL**: what is there is theirs, and removing Bragnan would have to sort it out.
