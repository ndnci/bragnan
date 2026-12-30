# Sign-in security

What stops somebody, or a program, from guessing passwords on the sign-in page. Everything here is in **Administration → Members →
Sign-in security** (`/admin/sign-in-protection`), and applies at once.
Design: [ADR-0278](../architecture/adr/0278-protecting-the-sign-in.md).

## Wrong passwords

After 10 wrong passwords in 5 minutes, whoever tries has to wait: 5 minutes, then twice as long each time, up to an hour. Both numbers can
be changed. The page says how long is left.

Tries are counted for **each address** they come from, and for **each account** they are about, so that trying one account from many
addresses does not work either.

**Nobody can lock you out by typing your email.** A browser that signed in to your account before is counted apart from the others: while
strangers wait, it does not. It is recognized by a cookie that only this server can write, kept for a year.

**Held back now** shows who waits, and **Let in** ends a wait. A server that starts again forgets the waits.

::: warning Everybody waits together?
If Bragnan is behind a proxy it does not know, all visitors seem to come from the address of that proxy. The page says so when the address
is one of a private network. Name the proxy in **Network and trust → Proxies**.
:::

## A check against robots

Off by default. It is passed before the password is looked at.

| Check | What people see | What it needs |
|---|---|---|
| **Bragnan's own** (recommended) | Nothing: the browser makes a calculation of about a second | Nothing. Nobody outside hears of it |
| **Cloudflare Turnstile** | A box that ticks itself most of the time | A free Cloudflare account |
| **hCaptcha** | A box to tick, sometimes pictures | An account |
| **Google reCAPTCHA** (version 2, with the box) | A box to tick, sometimes pictures | A Google account. Paid past a number of checks a month |
| **Friendly Captcha** | A box that fills by itself | An account. Paid after a trial |

**When**: only after wrong passwords (recommended: people who type the right password never see it), or at every sign-in.

### Setting up an outside service

1. At the service, add a site with the address of this Bragnan, for example `bragnan.example.com`. For reCAPTCHA, choose version 2 with the
   box "I'm not a robot".
2. Copy the **site key** and the **secret key** into the setting.
3. Pass the check that appears in the same window. **It is saved only once it worked there**: a key made for another address would
   keep everybody out.

Bragnan does not send the address of visitors to the service. The service sees it all the same, because its box is loaded by their browser. Its
program runs on the sign-in page: choose one you trust, and name it in your privacy notice if you have one.

### When the service stops working

If it does not answer, or no longer knows the secret key, Bragnan's own check replaces it by itself, and
[Health](health.md) says so. It is asked again five minutes later.

If a blocker in somebody's browser stops the box, they can sign in with a passkey or with
[single sign-on](single-sign-on.md), which do not need it. If nobody can sign in any more, from the server:

```sh
docker compose exec api bragnan admin robot-check-off
```

## What protects best

A second step: an authenticator app or a passkey, in **My Bragnan → Security**. Even a stolen password is not enough then. The page says how many
accounts have one.

## What is limited besides

Passkeys, single sign-on, the first setup, the pairing of devices and confirming a password have limits of their own, which are not settings. All requests of an address
together are limited in **Limits and retention → Requests per minute**.

These counts are kept in the memory of the server. If you run several API servers behind one address, each one counts apart: put a limit in the
proxy too.

A program that signs in with a password through the API meets the same check: give it an
[API token](../reference/api.md) instead.
