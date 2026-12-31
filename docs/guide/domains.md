# Your own domain

Bragnan answers at one address, its **main domain**. You can add others: an old domain you are
leaving, a short one, the one your email will use. Each one sends its visitors to the main domain,
on the same page.

Bragnan runs at home and you have no domain? It can be opened
[without one, and without opening a port](../operations/way-in.md).

To add a domain, you need to be an administrator, and to manage the domain's DNS (where you
bought it, or a service such as Cloudflare):

1. Open **Administration → Domains** and choose **Add a domain**.
2. Type the domain, for example `ai.mydomain.com`, then **Continue**.
3. Create the two records shown, at your DNS host: a **TXT** record that proves the domain is
   yours, and an **A** record (or a **CNAME** for a subdomain) that points it to Bragnan. The copy
   buttons give the exact names and values.
4. Choose **Check now**. A new record can take a few minutes, sometimes a day, to be seen; each
   record says whether it is found, missing or different. Once both are found, the domain is
   **Verified**.

What happens next depends on how Bragnan is installed, and the screen says it: with the installer,
the domain works at once; on Coolify or Dokploy, **Serve on …** adds it there; behind another
proxy, add it there too. The details are in [Domains](../operations/domains.md).

## Making it the main domain

**Make it the main domain** changes the address of Bragnan. It shows you first everything that knows
the old one, with the new address to copy for each service: sign-in at Google or Microsoft, chat
apps, webhooks. Passkeys need to be added again. Bragnan changes by itself what it can.

**Keep the old domain.** It sends visitors to the new one, and Bragnan still answers the services
that call it, so you can change them one after the other. The screen marks those that still use the
old address, until you say that everything is changed.

## Using it for email

**Use for email** opens **Email domain** with this domain filled in, to give people addresses on it
([Addresses on your domain](../operations/own-addresses.md)).
