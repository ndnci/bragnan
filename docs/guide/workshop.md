# The workshop

Some requests need a program: convert a video, turn a document into a PDF, run a project. In its
workshop, your assistant installs what it needs and finds it again next time. Nothing is installed on
the server itself.

It is off until someone needs it. Just ask for what you want: if the workshop is off, your assistant
proposes to turn it on. An administrator approves and the request goes on; anyone else sends the
administrators a request, also possible from **My Bragnan → Workshop**. Administrators find the switch in
[Administration → Instance → Code sandbox](../operations/sandbox.md#workshops).

## Ask for it

You do not need to name the software:

- "Turn this video into an MP3."
- "Make a PDF of these notes, with a table of contents."
- "Get this project from GitHub and tell me why its tests fail."
- "Install pandas and compare these two spreadsheets."

Your assistant copies the files it needs into the workshop, works there, and saves the result in your
**Files**.

## What it asks you first

| What it does | Does it ask? |
| --- | --- |
| Run a command in the workshop | No: there is no internet there, so nothing can leave |
| Copy a file in, or a result out | No |
| Install software | Yes, with the exact names |
| Run a command that reaches the internet | Yes, and only the sites your administrator allows |
| Uninstall software, or save the workshop | No |
| Put the workshop back as it was | Yes: what was done since is lost |
| Empty the workshop | Yes, every time |

You can change this in **My Bragnan → Permissions**, except for emptying it.

## Where the software comes from

| Source | For | Examples |
| --- | --- | --- |
| PyPI | Python | pandas, yt-dlp, openpyxl |
| npm | Node.js | prettier, typescript |
| conda-forge | Programs | ffmpeg, pandoc, ImageMagick, R |

Anyone can publish a package in these places. Before you agree to one you do not know, check its name:
a letter changed is an old trick.

Python, Node.js, Git and a C compiler are there from the start.

### Science kits

Your administrator can also install [science kits](../operations/kits.md) for everyone: data and
statistics, mathematics, R, machine learning, 3D and CAD, physics and robots, fluid simulation, chemistry,
biology, medicine, maps, finance, optimisation, astronomy, image and signal, writing. A kit is in every workshop at once,
read-only, and comes with skills that tell your assistant how to use it. Software you install yourself
comes first: a newer pandas in your workshop wins over the kit's.

## Run a series

To try many values of a parameter, or run the same analysis on many files, your assistant runs the
series at once, several runs side by side on the server's processors, and shows the results in a table:
"Run the simulation for angles from 0 to 20 degrees, every 2 degrees, and compare the drag." Like the
rest of the workshop, it has no internet and does not ask first. A series stops after five minutes at
most; a longer one is split. When the work also means reading many sources, ask for
[deep research](deep-research.md).

## See what is there

**My Bragnan → Workshop** shows:

- **What is installed**, where it comes from and when, with a button to uninstall it.
- **The space it takes.** Each workshop holds 4 GB, unless your administrator chose otherwise. One that
  goes over is stopped, and opens again so that your assistant can delete something.
- **Saved copies.** The workshop is saved before an installation (once in ten minutes at most) and when
  you ask. The latest three are kept. **Put back** returns to one of them, software included.
- **Start over** empties it: the software, the files left there and the saved copies. Your Files are not
  touched.

## Automations that use it

An automation can run a program that uses the software of your workshop: read pages with a real parser, keep a small database, convert
files every night. Ask for it as for any automation. Your assistant installs what the program needs, writes it, tries it, and you approve it
once.

- It runs **beside** your workshop: it can read what is there and use its software, and cannot change anything.
- It keeps files of its own from one run to another, 1 GB at most. They are deleted with the automation.
- It may last up to 30 minutes, instead of one.
- The approval says which sites it reaches. What is in your workshop could be sent to them.

## What it cannot do

- **See your files or your passwords.** Files are copied in one by one, and nothing of your vault ever
  goes there.
- **Keep something running.** A command and everything it started end together, after five minutes at
  most, or thirty for the program of an automation. The workshop is not a server: a website or a bot that must stay on belongs on the server itself,
  with whoever looks after it.
- **Use `apt` or `sudo`.** Nothing runs as an administrator; programs come from conda-forge instead.

## If the server changes

Bragnan's backups hold the list of what is installed, not the workshop itself. When the list is there and
the software is not, the page says so and offers **Install everything again**. Keep your results in
**Files**, which the backups do hold.
