# Ways out

Some sites refuse everything that comes from a server, however politely it asks: shops, supermarkets,
ticket offices. Your assistant then cannot read them, although they open normally at home. With a way
out, these sites see another address than the server's: your home's, for example.

Everything here is under **My Bragnan → Ways out**. An administrator sets one up for everyone under
**Administration → Ways out**; a member's own is taken first, and nobody else sees it.

## Which one to choose

| Way out | Price | What sites see | What it needs |
| --- | --- | --- | --- |
| **My home, with Tailscale** | Free for personal use | Your home | A computer, an Apple TV or a small box that stays on at home |
| **My home, with my internet box** | Free | Your home | A box with a WireGuard server: Freebox, FRITZ!Box, ASUS, GL.iNet… |
| **My home, with a Raspberry Pi** | Free | Your home | PiVPN, and a port of your box sent to it |
| **My own proxy** | Free | Its address | An HTTP or SOCKS5 proxy at a public address |
| **Proton VPN**, **Webshare** | Free with limits | A VPN | An account |
| **Mullvad VPN, IVPN, AirVPN, Surfshark, Windscribe, NordVPN, Private Internet Access** | Paid | A VPN | A subscription |

**Try your home first.** It is free, and it is what these sites expect. They know the addresses of VPN
services, and strict ones refuse them too: a subscription may change nothing.

Bragnan lists no "residential proxy" service. Some sell the connection of people whose devices were
infected and who know nothing about it.

Tailscale and WireGuard need the **Tunnels** part of the server. An administrator installs it under
**Administration → Server**; it uses little memory, and has no special right on the server.

### If your provider shares its addresses

Some internet providers give one address to several homes. Your box can then not be reached from outside,
and its WireGuard file does not work. Use Tailscale, which needs nothing on the box, or ask your provider
for an address of your own: it is often free.

## Setting it up

1. **Add a way out**, choose the service and follow its steps.
2. Choose **what goes through it**:

   | | At first | |
   | --- | --- | --- |
   | Reading pages, the browser | On | What your assistant reads and opens |
   | Searches | On | The web, by the search engine installed with Bragnan (SearXNG), and scientific papers |
   | Connected APIs, programs | Off | The APIs you connected, and the programs of the sandbox that may reach the internet |
   | Email, calendars and contacts | Off | The mailboxes, calendars and address books you connected |
   | AI models | Off | What is sent to the AI services on the internet, never to models on your own network |

3. Choose **when**, for all of them, or for each one with **Choose when for each one**:
   - **When a site refuses the server**: the server tries first, and the way out is tried once if its address is
     refused. Nothing gets slower. Programs do not say that a site refused them, so they go out by the server. Email,
     calendars and models never say it at all: with this choice, they always take the way out.
   - **Only for some sites**: those of your list always see the way out. For email or models, write the name of their
     server, such as `imap.example.com`.
   - **Always**.
4. Choose what happens **if it stops working**:
   - **Stop, and say why**, at first: nothing goes out by the server in its place. For someone who wants to keep the
     server's address to themselves.
   - **Go on without it**: Bragnan goes out by the server, and tries the way out again a moment later. For email,
     calendars and models, this is what keeps them working when your home or your VPN is down.
5. **Save and check**. Bragnan goes out by it once and says which address and which country sites see. If they
   still see the server's, it says so, and does not use this way out.

## What Bragnan does with it

- When a site refuses the address of the server, a card under the answer says so and offers to set a way
  out up, or to use the one you have. Your assistant explains it; it never adds or turns one on by itself.
- **If a way out stops working, the request fails and says why**, unless you chose to go on without it. When a page or a
  search then went out by the server, your assistant is told, and can tell you.
- It is not made to get round a site's decision: Bragnan answers no "are you a person?" test for you, slows
  down when a site asks it to, and you still answer for the rules of the sites you use.
- Searches with a service that has a key (Brave, Tavily…) go out by the server: these services do not refuse it. So do
  those of a SearXNG that is not the one installed with Bragnan.
- The sign-in with Google or Microsoft itself, and the emails the server sends in its own name, go out by the server.
- Your home network stays closed: only addresses of the internet can be reached through it.

Whoever runs the way out sees which sites are visited and how much is exchanged, never what HTTPS protects:
what you read, write or sign in with. With your home, that is your internet provider, as usual.

The password, the file or the key is kept encrypted, and nobody can read it in the app again. Design:
[ADR-0137](../architecture/adr/0137-ways-out.md).

## From a terminal

`bragnan api get /ways-out` lists them, and `bragnan api post /ways-out/<id>/check` checks one.

WireGuard is a registered trademark of Jason A. Donenfeld.
