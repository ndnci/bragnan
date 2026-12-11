# ADR-0037: Real models in development only inside a disposable VM

Status: Accepted · Date: 2026-12-11

## Context
`make dev` runs the API, the worker and the web app on the contributor's own computer. With a
real model, the agent acts: it calls tools, follows instructions it finds in pages, mails and
files (prompt injection), and, with the code sandbox, runs code. In production that is what the
service hardening, the sandbox and the egress guard are for. On a workstation, a bug or a
malicious contribution under test reaches the contributor's files, keys and accounts.

Contributors use Linux, macOS and Windows, and should not have to set up isolation by hand.

## Decision
- **One VM tool for every OS: Lima.** It drives Apple's Virtualization framework on macOS and
  QEMU with KVM on Linux; on Windows it runs inside WSL 2. A pinned release
  (`deploy/vm/lima.lock`, with the SHA-256 of each archive) is downloaded into `.tools/`, with a
  `LIMA_HOME` of its own: a contributor's other Lima VMs are never touched. On Linux, QEMU comes
  from the distribution, after one confirmed `sudo`.
- **The VM shares nothing.** No mounts, no SSH agent, no host keys (`deploy/vm/bragnan.yaml`). The
  checkout goes in one way, with rsync: files git tracks or does not ignore, never `.git`, `.env`,
  `.agent` or `.tools`. Nothing comes back. Two ports return, on the host's loopback only: the
  web app of `make dev-vm` (3100) and that of `make try` (3180).
- **Sized from the computer**: half its memory within 4 to 8 GiB, half its processors within 2 to
  8, a sparse 40 GiB disk; refused below about 8 GiB of memory or 25 GiB free, with the other
  ways to work said. `VM_CPUS`, `VM_MEMORY` and `VM_DISK` override.
- **Three uses.** `make dev` stays on the computer, in demo mode, with the offline model.
  `make dev-vm` runs the same loop in the VM, where real models are allowed. `make try` installs
  Bragnan in the VM as on a server (images built there, the real installer) and resumes by
  default; `make vm-destroy` starts over.
- **A guard in the server, not only in the scripts.** `bragnan_core::isolation` recognises the VM
  by the root-owned marker `/etc/bragnan/dev-vm` that provisioning writes **and** a hypervisor
  (CPU flag or firmware vendor). In development and demo modes outside it:
  - `bragnan_providers::build`, the single point where providers are made, refuses every kind
    but the offline one; creating such a provider is refused (`dev_vm_only`);
  - the catalog still lists them, disabled, with the reason, so the screen says why;
  - `BRAGNAN_SANDBOX_URL` is refused at start, which also keeps the browser and app builds off.
  Production and test modes are never affected.

## Consequences
- A contributor gets a safe place for real models with one command and nothing to install by
  hand, on any of the three systems; the first start takes several minutes.
- Working on the agent with a real model costs a VM's memory and a copy of the checkout.
- The guard is a rail against accidents, not a boundary against someone who means to get around
  it: whoever can write `/etc/bragnan/dev-vm` is root on that machine already. It does not make a
  production instance any safer, and is not meant to.
- Lima's Windows driver (`hcs`) is still experimental; until it is not, Windows goes through
  WSL 2.
