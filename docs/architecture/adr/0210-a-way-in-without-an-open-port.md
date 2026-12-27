# ADR-0210: A way in without an open port

- Status: Accepted (2026-12-26)
- Completes: [ADR-0075](0075-instance-domains.md) (domains)
- Uses: [ADR-0127](0127-never-exhaust-the-host.md) (never exhaust the host), [ADR-0137](0137-ways-out.md) (Tailscale in user space)

## Context

Many people run Bragnan at home. Their router lets nobody in, their address changes, and some providers share one address between houses. The installer
offered a domain with ports 80 and 443, or this machine only. The phone app then had nothing to connect to.

## Decision

**Two ways, off by default: Tailscale and a tunnel of Cloudflare.** Both call out and need nothing from the router. Tailscale serves the person's own devices, or
anyone with `--public`. Cloudflare serves anyone on a domain of theirs. They were chosen because each does something the other does not: one is closed to everybody
else and needs no domain, the other needs no app on the devices. A relay run by the project was refused: it would see everyone's traffic and be one more
thing to trust and to pay for.

**The installer turns it on, not the app.** What decides who can reach the server is decided on the server. `install.sh way-in` signs in, writes the settings, changes the
address of Bragnan, and goes back when it does not start. Administration → Domains says what is on, and the assistant knows the command.

**The official images, pinned by digest, without any privilege**: no capability, a read-only disk, an ordinary user, Tailscale in user space. They are on the network of
the web app alone, never on the one of the database and the API.

**The key of Tailscale is used once and not kept.** The installer signs in with a container that ends, and the folder of the service keeps the identity and what is served. The
service is then the daemon alone. The entry program of Tailscale's image was refused for it: signed out, it leaves after a minute and Docker starts it again without
end. The daemon stays and waits.

**A Cloudflare tunnel tries again by itself**, later and later. A token it cannot read makes it leave, and Docker starts it again at most once a minute: one light call, nothing
left behind. It has no last try, because a server at a distance has no other way to be reached once its line is back.

**Neither can stop Bragnan.** The installer does not count them when it waits for the services: an expired sign-in at Tailscale must not undo an update. `install.sh status` says
what is wrong.

**The visitor's address stays right.** Both services write it in `X-Forwarded-For` in place of what the visitor sent, and Bragnan already passes over the private network
and Cloudflare's own.

## Verified

With the pinned image of Tailscale and a control server of our own (Headscale 0.29.9), on 2026-12-26: a container without privileges serves another container's port, a
second device opens it, a forged `X-Forwarded-For` is replaced, the service finds its sign-in again after a restart, and it stays up once its sign-in has expired. With the
pinned image of `cloudflared` and the token of a tunnel that does not exist: it stays up, tries again and says that it is not ready.

## Not done

- HTTPS by Tailscale, Funnel and a real tunnel of Cloudflare were not tried here: they need accounts.
- Another control server than Tailscale's own: Headscale gives no certificate, and Bragnan needs HTTPS.
- Turning it on from the app.
