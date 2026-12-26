# Your assistant in your own browser

Your assistant has a browser of its own, which is signed in nowhere. With the Bragnan extension, it can also use **yours**, on the
sites you choose, where you are signed in: read the state of an order, find a message, fill in a form
([ADR-0169](../architecture/adr/0169-your-own-browser.md)).

It is off at first. An administrator turns it on in **Administration → Features → Acting in people's own browsers**.

## Connect it

1. Install the Bragnan extension in your browser (Chrome, Edge, Firefox and those made from them), and pair it: **My Bragnan →
   Devices → Pair a device → Browser extension**.
2. Press the button of the extension, then **Act in this browser**, then **Turn on in this browser**.
3. Open a site, press the button again, and **allow this site**. Your browser asks you to confirm.

Nothing is allowed before that, and **only the extension can allow a site**: neither Bragnan nor a conversation can.

## What you choose for each site

| Choice | |
|---|---|
| **Read the pages** (the first choice) | It opens and reads pages. It presses nothing |
| **Read the pages and act in them** | It also presses, writes, chooses in lists |

And who asks you:

| Choice | What happens |
|---|---|
| In this browser (the first choice) | A window of the extension asks, once for each request |
| In Bragnan | You approve in the app or on your phone, once for each request |
| Never to read | It reads that site without asking. **To act, it always asks** |

Your yes holds for one request and one site, 15 minutes at most. `mail.example.com` is another site than `example.com`.

## What you see

A frame around the page says that Bragnan uses it, with a **Stop** button. Stop ends what it does and refuses everything
until you press **Start again** in the extension. **My Bragnan → My computers** shows each browser, what you allowed there and
what was done, and disconnects it.

## What it never does

- It does not read nor fill a field for a password, a code or a bank card, and does not send a form that holds one: you do that part.
  A site that names such a field in an unusual way may not be recognized. Do not let it act on the site of your bank.
- It does not see your other tabs, your private windows, your history or your cookies.
- It takes no picture of the pages.

## What to know before you allow a site

What you can do on that site, it can do too: send, buy, publish, delete. It is told to ask you in its answer before any of
these, but your yes covers all that it does there for that request. Allow **Read the pages** when reading is enough.

A page may hold a text written to deceive an assistant. This is why acting always asks, and why a yes never holds for
another site nor for another request.

## When it does not work

| What you see | Why |
|---|---|
| **Act in this browser** is not in the extension | An administrator has not turned it on |
| The browser is **Away** | It is closed, or has no connection. It comes back by itself within a minute |
| “the browser does not let this page be read” | The pages of the browser itself and its store are closed to all extensions |
| It does not find a button | It is in a frame of another site, or drawn as a picture |
