# ADR-0090: The workshop: software the assistant installs, kept, without touching the server

Status: Accepted · Date: 2026-12-20

## Context
People ask their assistant to install things ("install ffmpeg and convert these", "set up this
Python project") and to come back to them the next day. The code sandbox (ADR-0025) cannot: each run
starts from an empty container whose files cannot be executed, and everything is thrown away.

Other assistants solve this by giving the model a shell on the server. Bragnan does not: no host
shell and no container socket for the core or the agent, because what the model runs can be steered
by a page or an email it read. The question is how to keep installed software without giving that up.

## Decision

### One workshop per person, in the sandbox controller
- A workshop is a **home directory that stays** (`/home/workshop`) and containers that come and go
  around it. The controller (`bragnan-sandbox`) gets one more closed operation: open, measure, save,
  put back or delete the workshop of one identifier. The caller still chooses no image, no start
  command, no mount and no option; the volume's name is derived from the identifier, which must be a
  UUID.
- The container is the sandbox's: user `nobody`, read-only root file system, no capability,
  `no-new-privileges`, default seccomp, limits on memory, CPU and processes. Two differences: the
  home is a volume instead of a `tmpfs`, and files in it can be executed.
- **gVisor is required.** A run in the sandbox may be accepted on standard containers by an explicit
  choice (ADR-0044); a workshop may not. Programs downloaded from the internet and kept are a larger
  attack surface than a script that lives for 30 seconds.
- It reuses the sessions of ADR-0027: a small driver in the image answers JSON-RPC messages (run a
  command, install, uninstall, list, read and write files). Workshops have their own number of places,
  so an open one never keeps a code run waiting. Idle for ten minutes, or an hour old, the container
  is removed; the home stays. Every process a command started ends with it.

### Software without root
Nothing ever runs as root, at installation included. Three sources, all of them made to install in
a person's own directory:
- Python packages with `uv`, in an environment of the home;
- JavaScript packages with `npm`, in a prefix of the home;
- system tools (ffmpeg, pandoc, ImageMagick, R, compilers…) with `micromamba` from **conda-forge**,
  whose packages are built to be moved to any directory.

Rejected: installing Debian packages. It needs root in the container and a layer of image per
person (`docker commit`, which does not see what gVisor keeps in its own overlay); extracting them
by hand skips their configuration and breaks fixed paths.

### Five tools, and the network only where it is needed
- `workshop_run` runs a command with everything installed, and **no network**. Nothing it sees can
  leave, so it needs no approval.
- `workshop_install` takes a source and package names, never a command, and reaches only the
  package registries. It is external and sensitive: the person is asked, with the exact names.
- `workshop_run_online` runs a command with the sites the administrator allows. External,
  sensitive, asked like `run_code_online`.
- The three open the same home in different containers: changing from one to the other closes the
  previous container, so that a process left running without network never gains it.
- `workshop_files` copies one file of the person into the workshop, or a result back into their
  Files. Bragnan's Files are never mounted. What comes back is marked as made by the workshop.
- `workshop_manage` shows what is installed, uninstalls and saves. Putting the home back asks
  first; emptying it asks every time.
- The controller's `BRAGNAN_SANDBOX_WORKSHOP_REGISTRIES` lists the registries (PyPI, npm and
  conda-forge by default). No secret is ever put in a workshop: no environment from Bragnan, no vault
  value.

### Space
- Each home has a size limit (4 GiB by default). The engine's volumes have no quota on common file
  systems, so it is **watched, not enforced by the disk**: a second container, without network,
  measures it every two seconds while the workshop is open, and one over its limit is stopped. One
  command can therefore pass the limit for a few seconds. Folders closed to their own owner are opened
  again, so that they hide nothing. A workshop over its limit opens again only to delete: it may write
  16 MiB more, no further.
- The controller also refuses to open, and stops, any workshop when the disk has less than a set free
  space (5 GiB), which protects the server itself. A workshop stopped that way while over its own limit
  loses the largest files it wrote since it was opened, down to the limit: one person filling the disk
  does not close everyone's workshop.
- **Snapshots**: the home is archived before an installation, unless one was made less than ten
  minutes ago, and when the person asks. It is refused when the disk has no room for it. The last three
  are kept, compressed with Zstandard, in a second volume that the workshop's own container never sees,
  beside the limit of the home. With each one, the database keeps the list of what was installed then: putting the home back puts the list back.

### Off by default, switched by an administrator
- A fourth feature next to internet access, the browser and apps in Rust (ADR-0045): the image is
  pulled when it is turned on and removed when it is turned off. Turning it off keeps the homes.
- **My Bragnan, Workshop** shows what is installed and by which request, the space used, the
  snapshots, and **Start over**, which deletes the home. What the person asks there is done by a job
  of the worker, one at a time, and its failure is shown.
- The list of installations is in the database (tenant data, RLS). The homes are not in Bragnan's
  backups, which the screen says: the list is enough to install everything again, with a button.
- Deleting a person deletes their workshop: a trigger records the home to remove, and the worker
  removes it at once or at its next hourly round.

## Consequences
- The assistant can install and keep software, and the worst a malicious package can do is inside
  one person's home directory, without network, behind gVisor.
- While it is installed, a package may run its own code with the registries in reach, and some of
  them accept uploads: files the person left in the workshop could leave that way. Files are copied in
  one by one for this reason, and the approval says that anyone can publish there.
- A poisoned package can come back later in the same workshop: its output is untrusted data, as the
  output of any run, and **Start over** or a snapshot removes it.
- No services: a workshop is not a server. Nothing in it listens for the outside, and it stops when
  idle. Programs to keep running belong to Docker on the server, installed by its administrator.
- A server where gVisor cannot run has no workshop.
