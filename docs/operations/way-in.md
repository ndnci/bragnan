# A way in without an open port

A server at home is behind a router: your phone cannot reach it from outside, and often no certificate can be had for it. Instead of opening a
port in the router, a small service on the server calls **Tailscale** or **Cloudflare**, and people come back through that call. Nothing changes in
the router, the address of your house may change, and the page is served over HTTPS. Design: [ADR-0210](../architecture/adr/0210-a-way-in-without-an-open-port.md).

It is off until you ask for it, on the server itself.

| | Tailscale | Tailscale, public | Cloudflare tunnel |
|---|---|---|---|
| Who can open the address | the devices signed in to your Tailscale | anyone | anyone |
| Your own domain | no: `bragnan.<your network>.ts.net` | no | yes, one you have at Cloudflare |
| Who can read what goes through | nobody else | nobody else | Cloudflare, which opens it to serve it |
| Files sent | no limit of its own | no limit of its own, but slower | 100 MB a request on the free and Pro plans |
| What people need | the Tailscale app, turned on | nothing | nothing |

**Tailscale is the safest choice for you alone or a family**: nobody else even sees the sign-in page. With the other two, anyone who finds the address
sees it, so ask for a [second step at sign-in](health.md) and long passwords.

## With Tailscale

You need a [Tailscale](https://tailscale.com) account and its app on the devices that will open Bragnan.

```sh
./install.sh way-in tailscale
```

It asks for a key, or shows a link to open in a browser. A key comes from **Settings → Keys → Generate auth key** in
[Tailscale's console](https://login.tailscale.com/admin/settings/keys): one use is enough. It is used once and not kept.

When your network has no HTTPS certificates yet, or no names, Tailscale gives a link to turn them on, and the command waits for you. It ends on the address,
such as `https://bragnan.tail1a2b3c.ts.net`. That name, and nothing of what it serves, is then in the public list of certificates, like every address with one.

| Option | What it does |
|---|---|
| `--public` | anyone who has the address reaches the sign-in page (Tailscale calls it Funnel, and limits its speed) |
| `--name NAME` | the first word of the address; `bragnan` otherwise |
| `--key-file FILE` | the key, in a file, for a server without a terminal |

**Tailscale signs a machine out after some months**, 180 days by default, and nobody can then reach it that way. To avoid it, open
[your machines](https://login.tailscale.com/admin/machines), find this one, and choose **Disable key expiry** in its menu. The command says the date.

## With Cloudflare

You need a [Cloudflare](https://www.cloudflare.com) account that has your domain.

1. In [Cloudflare's dashboard](https://dash.cloudflare.com), open **Networking → Tunnels** and create a tunnel. It shows a command that holds a long token.
2. In the routes of the tunnel, add a **published application**: the address you want, such as `bragnan.example.org`, and the service
   `http://web:3000`.
3. On the server, run this and paste the token, or the whole command:

   ```sh
   ./install.sh way-in cloudflare --domain bragnan.example.org
   ```

The token is kept in `way-in/cloudflare`, readable by the tunnel alone. For a server without a terminal, `--key-file FILE` reads it from a file.

[Other domains](domains.md) work too: once verified, add each one to the routes of the tunnel, to the same service.

## What changes

The address of Bragnan becomes the new one, as when you [change the main domain](domains.md#making-a-domain-the-main-one): people sign in again
there, add their passkeys again, and sign-in apps at Google or Microsoft need the new return address. If Bragnan does not start with it, everything goes back
as it was.

With Caddy in front, Caddy is turned off: its two open ports are not needed any more. It comes back with `way-in off`.

What calls Bragnan from outside, such as [chat apps](chat-apps.md) that use a webhook, needs an address anyone can open: `--public`, or Cloudflare.

**Administration → Domains** says which way in is on. So do `./install.sh way-in` and `./install.sh status`, with what is wrong when Tailscale or
Cloudflare does not answer. Bragnan itself keeps running meanwhile, and [updates](updates.md) do not wait for them.

## Turn it off

```sh
./install.sh way-in off
```

Bragnan goes back to the address it had before, the machine signs out of Tailscale, and the key or the token is deleted. Remove the machine or the
tunnel in their own console if you do not come back.

## At installation

The installer asks for a domain name: type `tailscale` or `cloudflare` instead. Without a terminal:

```sh
curl -fsSL @INSTALL_URL@ | sudo bash -s -- --yes --install-deps --way-in tailscale --key-file /root/tailscale-key
```

If the way in cannot be had, Bragnan is installed all the same and answers on the server only.

## Without the installer

On a [platform](platforms.md), use the way in it offers. With the [Compose file](docker-compose.md) alone, or the [all-in-one image](all-in-one.md), run
Tailscale or `cloudflared` beside it, send people to the port of the web app, and set `BRAGNAN_PUBLIC_URL` to the new address.
