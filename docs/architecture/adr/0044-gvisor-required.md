# ADR-0044: gVisor is required for the code sandbox unless refused explicitly

Status: Accepted · Date: 2026-12-12

## Context
The code sandbox (ADR-0025) runs programs the model wrote in throwaway, locked-down containers.
It used gVisor (`runsc`) when the container engine had it and otherwise fell back to standard
containers, with a warning in the logs and the health center. Standard containers share the
host's kernel: a kernel vulnerability reachable from inside could let a program escape and reach
the server, its data and the engine socket. A warning that nobody reads made the weaker setup the
silent default on most servers, since installing gVisor was a manual step.

Running each request in a virtual machine was considered and rejected: most requests run no code
at all, and the danger of prompt injection is misuse of legitimate tools, which a VM does not
stop (ADR-0039). The risk worth closing is the one of the code that does run.

## Decision
- **The controller requires gVisor by default.** `BRAGNAN_SANDBOX_RUNTIME` defaults to `runsc`:
  without the runtime the controller does not start and says how to fix it.
- **Refusing it is explicit.** `runc` runs standard containers, for hosts where gVisor cannot run
  (no supported kernel, some nested virtualization); the health center keeps warning. `auto`
  (gVisor when present) remains for development and tests.
- **The installer sets it up.** `install.sh install --sandbox` (or yes to its question on a first
  install with a terminal) installs gVisor from gvisor.dev: its Debian package where apt is, which
  registers itself with Docker; elsewhere, and when the package cannot be downloaded (Google answers
  403 to the IPv6 addresses of some hosting companies), its release archive, checked against its
  SHA-512 and fetched over IPv4 if need be, then
  `runsc install`. It then creates the shared token, pins the runtime image to the release and
  turns the `sandbox` profile on. `--no-gvisor` is the explicit refusal.
- **Existing installs keep working.** An update of an install that ran the sandbox without gVisor
  tries to install it; when it cannot, it writes `BRAGNAN_SANDBOX_RUNTIME=runc` and warns, so the
  weaker setup is now written down rather than implied.
- MicroVMs (Kata Containers, Firecracker) stay out of scope: they need KVM, which many virtual
  servers do not offer.

## Consequences
- A new sandbox gets gVisor's isolation unless someone chose otherwise and it is visible in `.env`.
- Hand-made Docker Compose setups without gVisor stop at the next update until they install gVisor
  or set `BRAGNAN_SANDBOX_RUNTIME=runc`; the changelog and the error say so.
- gVisor costs some start-up time and system-call speed per run, accepted for a tool call.
- The installer gains a package source (gvisor.dev); the archive path checks its checksum.
- A package source that does not work is removed, since it makes every `apt update` of the server fail.
  For the same reason the package is not installed over IPv4 alone: its source would stay.
- Tested: gVisor's package, archive and failures with stand-ins (`scripts/test-install-units.sh`); the
  installer's dry run with `--sandbox` (`scripts/test-install.sh`); the controller's
  runtime choice is exercised by `make try` with `VM_SANDBOX=1`, where gVisor is installed.
