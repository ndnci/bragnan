# Bragnan on your computer

The app for computers opens your Bragnan in a window of its own. It stays by the clock, shows your
notifications, and comes to the front with a shortcut from any program. What you see is your own Bragnan, always
in the version of your server
([ADR-0143](../architecture/adr/0143-a-desktop-app-that-opens-the-instance.md)).

## Install it

| Computer | File |
|---|---|
| Windows 10 and 11 | [Installer](@REPOSITORY@/releases/latest/download/bragnan-desktop-windows-setup.exe) |
| macOS 14 and later, any Mac | [Disk image](@REPOSITORY@/releases/latest/download/bragnan-desktop-macos.dmg) |
| Ubuntu, Debian and their relatives | [Package `.deb`](@REPOSITORY@/releases/latest/download/bragnan-desktop-linux.deb) |
| Fedora, openSUSE and their relatives | [Package `.rpm`](@REPOSITORY@/releases/latest/download/bragnan-desktop-linux.rpm) |
| Another Linux | [AppImage](@REPOSITORY@/releases/latest/download/bragnan-desktop-linux.AppImage) |

The files for Linux are for x86-64 processors. To check that a file comes from the project's releases:
`gh attestation verify <file> --repo OWNER/REPO`.

### What your system says the first time

These files do not have the paid signature of Microsoft or Apple yet, and are not in the store of a Linux
system, so you may be warned:

- **Windows** shows “Windows protected your PC”. Choose **More info**, then **Run anyway**.
- **macOS** says that the app cannot be checked. Close the message, open **System Settings → Privacy &
  Security**, go down to **Security**, and choose **Open Anyway**. It asks once.
- **Ubuntu**'s App Center says “Potentially unsafe” and “unknown publisher” of any `.deb` that does not come from
  its store, whoever made it. Press **Install** if you took the file from the links above.

## Install Bragnan itself on this computer

No Bragnan yet, and no server? The app installs one here, with your data on this computer. You type no command.

1. Open the app and choose **Install Bragnan on this computer**.
2. It says what this computer has and what is needed. Tick the parts you want: search on the web, programs and a browser, memory that finds by meaning, voice.
3. Press **Install**. It takes 10 to 30 minutes, depending on your connection. You can close the window meanwhile.
4. Your browser opens to make your account. This computer is then connected by itself.

| Computer | Where Bragnan lives | What you are asked |
|---|---|---|
| Windows 11, or 10 from version 2004 | a small Linux of its own that Windows runs, apart from your files | the agreement of an administrator, and one restart, if this part of Windows was off |
| Mac, **on trial** | a small Linux machine of its own | nothing |
| Linux | this system, with Docker | your password |

**Bragnan answers while the computer is on.** Asleep or turned off, it answers nobody, not even on your phone. On Windows and on a Mac, the app keeps it on: it
starts with your session, and **Quit Bragnan** turns both off, after telling you.

The window **Connections and options** then has **Bragnan on this computer**:

- **Open it in my browser**, if you prefer it to the window of the app. Its address, `http://localhost:27246`, opens on this computer only: nothing of it goes
  through the internet. If another program uses that number, the app takes the next free one.
- **Open it on my phone** gives it an address that your own devices reach, with [Tailscale](../operations/way-in.md). You need a Tailscale account, and its app
  on your phone and on this computer.
- **Save a copy** writes everything it holds in one file among your documents. The key of your vault is in it: keep it in a safe place. It holds a backup
  and that key, which [restoring](../operations/install.md#restoring) asks for.
- **Remove Bragnan from this computer** asks first. On Windows and on a Mac, all it holds is deleted. On Linux your data stays, and
  [the guide](../operations/install-linux.md) says how to delete it. Install it again from the app and you find everything as it was.

Updates and backups are in Bragnan, in **Administration → Updates** and **Administration → Backups**, as on a server.

If it stops, the window shows the exact reason. **Try again** goes on from there, and **Show everything it said** opens the whole log.

## Connect it

1. Open the app and type the address of your Bragnan, the one you type in your browser.
2. Your browser opens, where you are signed in already. Press **Connect this computer**.
3. The browser asks whether it may open Bragnan: accept.
4. The app asks whether your assistant may also [work on this computer](computers.md). Answer now or later: your Bragnan opens
   either way.

If the browser cannot open the app, type in the app the code that the page shows. A code works once, for ten
minutes, and only in the app that asked for it.

You can also start from **My Bragnan → Devices → Pair a device → Computer**. The app then shows which Bragnan
the link is for, and waits for you to accept. If the link does not open the app, paste it in the place of the address.

The app can be connected to several Bragnan, each in its own window: **Connections and options**, in the menu of
the icon by the clock.

## By the clock

Closing the window leaves the app by the clock. Its menu opens Bragnan, says how many notifications are unread, and
stops the app (**Quit Bragnan**). On GNOME, the icon needs the **AppIndicator** extension, which Ubuntu has.
Without it, right-click Bragnan among your programs to open **Connections and options**, or start `bragnan-desktop --options`.

If you [turned on your phrase](../operations/voice.md#a-phrase-that-wakes-bragnan) in the app, it listens for it with the window
closed, and from the start of the computer if you chose **Start with the computer**. The window comes to the front when it hears
it. **Stop listening for my phrase**, in the same menu, pauses it. On macOS, open the window once after the app started: the
system gives the microphone to a window that was seen.

In **Connections and options**:

| Option | What it does |
|---|---|
| Show notifications | The same ones as your phone: **My Bragnan → Notifications** chooses the kinds and the quiet hours. A click opens what it is about |
| Start with the computer | Without a window |
| Stay by the clock when the window is closed | Turned off, closing the window stops the app |
| Shortcut to talk to Bragnan | The window comes to the front, ready to write or to talk. On Linux with Wayland, your system asks you to accept the keys and lets you change them in its settings |
| Shortcut to dictate in any program | See below. None until you choose one |
| Shortcut to ask about what is selected | See below. None until you choose one |

## Dictate in any program

Choose a **Shortcut to dictate in any program** in **Connections and options**. Then, wherever your cursor is:

- **hold the keys, speak, and let go**; or
- **press them once, speak, and press them again**, for something longer.

A band at the bottom of the screen says **Speak now** once the microphone is open, and shows how loud it hears you. **Cancel** throws everything away.

What you said is written by the voice service of **My Bragnan → Voice**, on the Bragnan you opened last. If you left dictation to your browser there, choose a service
first: an app has no browser to ask. The sound is not kept.

On Windows, and on Linux with X11, the words are typed where your cursor is, on one line: Bragnan never presses Enter for you. On macOS and on Linux with Wayland,
the system lets no app type in another one: the band shows the words, with a button to copy them.

## Ask about what is selected

Choose a **Shortcut to ask about what is selected**. Select a text in any program, press the keys: your Bragnan opens with it in the message box. Write your question under it, or remove it. Nothing is
sent before you send it. This works on Windows, and on Linux with X11; elsewhere, copy the text and paste it in the message box.

## Update it

When your Bragnan has a later version than the app, the menu of the icon and **Connections and options** say so.
**Update now** takes the app from the releases of the project, checks its signature, installs it and starts it
again. Nothing is downloaded before you press it.

- A file that the project did not sign, or an older version presented as a new one, is refused.
- With the `.deb` and `.rpm` packages, your system asks for your password: the app never sees it.
- An AppImage replaces its own file: it has to be in a folder where you may write.
- While Bragnan is doing something on this computer, the app waits for you to let it finish or stop it.

If it does not work, **Download it myself** opens this page: install the new file over the old one. You stay
connected.

## Disconnect it

**Disconnect** in the app, **Sign out** in its window, or **Sign out** in **My Bragnan → Devices** from any other
device: each closes the window and removes the keys of this computer.

## Uninstall it

Open **Connections and options** in the menu of the icon by the clock, then **Uninstall Bragnan…** at the bottom. In a terminal,
`bragnan-desktop uninstall` opens the same question. Once you agree, the app:

1. removes itself: your system asks for your password for a `.deb` or `.rpm` package; on macOS, the Finder shows the app and you move
   it to the Trash;
2. signs this computer out of each Bragnan it was connected to;
3. deletes its keys, its options, what its windows kept and the list of what your assistant did here.

Nothing is deleted on your Bragnan. One that is [on this computer](#install-bragnan-itself-on-this-computer) stays there too, turned off, with all it holds: remove
it first if you do not want it any more. If you say no to your system, nothing changes.

Without the app, `sudo apt remove bragnan` (or `sudo dnf remove bragnan`) removes the program only. What it kept is in
`~/.local/share/com.bragnan.desktop` and `~/.config/com.bragnan.desktop`; sign this computer out in **My Bragnan → Devices**.

## What it can do on your computer

The page of your Bragnan has no access to your computer: it can open no file, start no program and read no
setting, exactly as in a browser. What you select in another program is given to it only when you press the keys you chose for that. Your assistant works on it only if you turn that on in the app, under **This
computer**, in the folders and with the programs you choose there: see [your computer](computers.md). It can also give work to a
[coding agent](coding-agents.md) that you installed.

The app itself keeps its keys in a folder only you can read, talks to the Bragnan you connected and to no other
server, except GitHub when you press **Update now**.
