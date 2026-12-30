# What Bragnan is

Bragnan is an assistant you run yourself. It answers, remembers and works for the people of your
instance: a family, a team, or just you. It runs on a server you control, with the language
models you choose: hosted ones with your own API keys, or local ones on your own hardware.

<script setup>
import { withBase } from "vitepress";
</script>

<img :src="withBase('/screenshots/presence-light.png')" alt="The home screen: the sphere, a greeting and the composer">

## The assistant

Each person has their own **agent**, which they name. You ask it something in the web app, on
your phone or from the browser extension. It works as a **run**: it reads what it needs, uses
tools, and answers. You see each step as it comes, with what it [thinks and says on the way](answers.md#while-it-works). While it works, the sphere shows
above it, as a hologram, what it is doing: the calendar it reads, the page it opens, the file it writes.

<img :src="withBase('/screenshots/hologram-dark.png')" alt="The sphere at work, projecting a calendar and a web search as holograms">

The home screen shows one answer at a time, under the sphere. You can arrange it another way in **My Bragnan → Profile →
Arrangement of the home screen**: the conversation as a thread, your requests in a column, what Bragnan is doing beside the answer, or
the answer alone, with or without the sphere. A phone can have another one than your computer. You can
also ask for it: "show my conversations as a thread".

The sphere, the buttons and the links are violet. In **My Bragnan → Profile → General → Colour** you choose among ten colours, for
every device you use, and an administrator chooses the one of people who choose none.

- **Memory.** It keeps what matters in **contexts** (a project, a trip, a client), with the source
  of each memory. You can see it, correct it, export it and delete it.
- **Files.** It reads your documents, and the files you attach to a request.
- **Tasks and automations.** It writes down what has to be done, reminds you, and runs requests on
  a schedule or when something happens.
- **Mail and chat apps.** It reads and drafts mail in the accounts you connect, and answers in the
  [chat apps](chat-apps.md) your instance has (Telegram, WhatsApp, Signal, Slack, Teams and many
  more).
- **Hands.** If an administrator enables them, a code sandbox runs code and a browser reads web
  pages. Apps from registries add more, each with only the permissions it declares.
- **Voice.** You can talk to it and hear it, with your browser's speech, a voice service on your
  server, or a provider.

Anything that has an effect outside, like sending mail, paying, publishing or deleting, waits for
your approval. You decide per tool what is allowed, what asks first and what is never allowed.

## The platform

- **Rust server**: an API, a worker for background jobs, PostgreSQL with pgvector as the only
  database.
- **Clients**: the Next.js web app, an Expo phone app, a browser extension for Chrome and Firefox,
  the `bragnan` command line, and an OpenAPI document with a TypeScript SDK.
- **Apps**: WebAssembly modules with declared permissions, signed and distributed through
  registries.
- **Optional services**: a sandbox controller (the only process that reaches the container
  engine), a voice service with no route out, and Prometheus metrics.

[Architecture](../architecture/overview.md) shows how they fit together; the
[threat model](../security/threat-model.md) explains what it defends against.

## What it is not

- **Not tied to a hosted service.** You run it on your own server: there is no Bragnan account to
  create, and no data sent to anyone without your agreement. If you would rather not run a server,
  [Bragnan Cloud](https://www.bragnan.com) is an optional managed hosting of this same open-source
  software; nothing here depends on it.
- **Not tied to a model vendor.** Prices are what you enter, so costs are never invented.
- **Not a promise of compliance.** It gives you the controls (retention, export, deletion, audit);
  whether a deployment complies with a law is for its operator to assess.
