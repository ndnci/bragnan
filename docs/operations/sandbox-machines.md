# The sandbox on other machines

Programs, browsers and apps being made take memory and processors. They can run on other machines of yours, which spares the server of
Bragnan: a bigger computer, a small server rented for this, or both. Design: [ADR-0209](../architecture/adr/0209-the-sandbox-on-other-machines.md).

Nothing changes until you add a machine. The assistant and the people who use it see no difference.

**Whoever runs one of those machines can see what runs there**: the programs, the files they are given, the pages the browser opens and the
sign-ins it uses there. Add only machines you trust as much as your server.

## What runs where

- **Programs, browsers, MCP servers that are a program, and apps being built** go to the first machine that has room, in the order of the list.
  When none has room, or answers, they run on this server, as before.
- **Workshops** stay on this server: each one is a home that is kept there.
- What goes out by [a tunnel of this server](../guide/ways-out.md) runs on this server: no other machine reaches that tunnel.
- A program that may have started is never run again elsewhere. When its machine is switched off in the middle, it fails and the assistant
  says so.
- **A server without a sandbox of its own** uses the first machine for everything, workshops included. This is how to give one to a server that
  cannot have gVisor. When that machine is off, nothing runs.

The features you turned on in **Administration → Instance → Code sandbox** and the [sites you allow](sandbox.md#internet-access) apply to every machine. Each one
follows its own memory and processors for its [limits](sandbox.md#limits); those you choose in the app are for the sandbox of this server, or for the
main machine when it has none.

## Add a machine

It needs Linux, Docker, about 1 GB of disk (2 GB more with the browser), and an address that the server of Bragnan reaches. Best is a private network they
share (Tailscale, WireGuard, the private network of your host): nobody else then sees the port.

1. **On that machine**, run:

   ```sh
   curl -fsSL @REPOSITORY@/releases/latest/download/install.sh | sudo bash -s -- machine --name "Workshop" --address 100.64.0.7
   ```

   It installs gVisor when it is missing, after asking, then the sandbox alone, in `/opt/bragnan-machine`. It prints a code that starts with `bgm_`.
   Without `--name` and `--address`, it asks.
2. **In Bragnan**, open **Administration → Instance → Other machines → Add a machine** and paste the code. Bragnan tries it before it keeps it.

The code holds the address, a token and the certificate of that machine: **treat it as a password**. Bragnan keeps it encrypted and never shows it
again. The command shows it again on the machine itself.

| Option | What it does |
|---|---|
| `--name NAME` | what administrators call this machine; its host name otherwise |
| `--address HOST[:PORT]` | where the server of Bragnan reaches it; port 8443 when none is given |
| `--bind ADDR` | the address of this machine to listen on; all of them otherwise |
| `--new-code` | make another code; the one before opens nothing any more |
| `--no-gvisor` | standard containers instead of gVisor (weaker: [why](sandbox.md#gvisor-required)) |

## The firewall

The machine listens on one port, encrypted, and says nothing to whoever has no token, not even that a sandbox is there. Still, let only the server of
Bragnan in:

- On a **private network**, listen on its address alone: `--address 100.64.0.7 --bind 100.64.0.7`.
- On the **Internet**, set the rule in the firewall of your host (its console), for that port and the address of your server. **`ufw` does not
  see ports that Docker publishes**: a rule written there changes nothing.

No other port is needed, and the machine never calls the server of Bragnan. It goes out to the Internet itself for its images, and for the programs and
the browser when you allowed them: sites then see the address of that machine.

## Updates

After you update Bragnan, run the same command on each machine, without options: it keeps its name, its address and its code.

```sh
curl -fsSL @REPOSITORY@/releases/latest/download/install.sh | sudo bash -s -- machine
```

A machine of an earlier version goes on running programs. The browser waits until it is updated when the two versions do not have the same ones: pages open
on this server meanwhile.

## When a machine does not answer

**Administration → Health** names it, and **Administration → Instance → Other machines** says what is wrong:

| It says | What to do |
|---|---|
| Not answering | Is it on? Does its firewall let your server in? On your server: `curl -k https://ADDRESS:8443/healthz` answers `unauthorized` when all is well. |
| Code refused | A new code was made there. Remove the machine in Bragnan, then add it with the new code. |
| Stopped | Its sandbox starts nothing. On that machine: `docker logs bragnan-sandbox-machine`, then [When nothing starts](sandbox.md#when-nothing-starts). |

Meanwhile its programs run elsewhere. Bragnan asks it again a minute later at the earliest, so that a machine that is off slows nobody down.

## Remove a machine

In Bragnan, the bin beside its name: it stops sending programs there. On that machine:

```sh
sudo /opt/bragnan-machine/install.sh machine remove
```

It stops the sandbox and what runs in it, removes its container, and says what stays (its code, its images) with the commands that delete it.

## Without the app

`BRAGNAN_SANDBOX_MACHINES`, or `BRAGNAN_SANDBOX_MACHINES_FILE`, holds the codes, separated by spaces or one per line, eight at most. Set there, the app shows
the list and cannot change it. In the terminal, `bragnan api GET /admin/sandbox/machines` shows it.

Without the installer, run the server image yourself on that machine with `BRAGNAN_SANDBOX_MACHINE_DIR` set to a folder that the user 10001 can write in:
`bragnan-sandbox code NAME ADDRESS` makes the code, then `bragnan-sandbox` serves on port 8443, or on `BRAGNAN_SANDBOX_MACHINE_BIND`. The other variables are those of
[the controller](sandbox.md#settings).
