---
layout: home

hero:
  name: Bragnan
  text: Your own intelligence
  tagline: A private assistant with memory, files, tasks, mail, voice and apps, that runs on your server with the language models you choose.
  image:
    src: /logo.png
    alt: Bragnan

heroActions:
  - theme: brand
    text: Get started
    link: /guide/quickstart
    icon: rocket
  - theme: alt
    text: Try the demo
    link: /demo/
    target: _blank
    icon: play
  - theme: alt
    text: What it is
    link: /guide/what-is-bragnan
    icon: book
  - theme: alt
    text: View on GitHub
    link: https://github.com/ndnci/bragnan
    icon: github

featureCards:
  - icon: server
    title: Yours, on your machine
    details: One install script on Linux with Docker. Your data stays in your PostgreSQL and your volumes; nothing reports home.
    link: /operations/install
  - icon: cpu
    title: Any model
    details: OpenAI, Anthropic, Gemini, Mistral, DeepSeek, Grok, OpenRouter, Vercel AI Gateway, Groq and many more, any OpenAI-compatible server, or Ollama on your own hardware. Budgets that really stop.
    link: /guide/models
  - icon: package-import
    title: Bring your assistant with you
    details: Conversations, memory, skills, automations and files from OpenClaw, Hermes Agent, ChatGPT, Claude, Gemini and 19 others. You see everything before anything is imported.
    link: /guide/import-from-another-assistant
  - icon: brain
    title: It remembers, and forgets on request
    details: Memory by context, with sources. You see what it knows, correct it, export it or delete it.
    link: /guide/features#memory
  - icon: list-check
    title: It works, and asks first
    details: Tasks, automations, mail, files, a code sandbox and a browser. Anything with an effect outside waits for your approval.
    link: /guide/features#asking-and-approving
  - icon: shield-lock
    title: Safe by design
    details: Tenant isolation in the database, deny-by-default tools, an egress guard, encrypted secrets, a published threat model.
    link: /security/threat-model
  - icon: devices
    title: Everywhere you are
    details: Web app, phone app and browser extension, paired straight to your instance. No account with anyone else.
    link: /operations/mobile
---
