---
layout: home

hero:
  name: Bragnan
  text: Votre propre intelligence
  tagline: Un assistant privé, avec mémoire, fichiers, tâches, courrier, voix et apps, qui tourne sur votre serveur avec les modèles de langage que vous choisissez.
  image:
    src: /logo.png
    alt: Bragnan

heroActions:
  - theme: brand
    text: Commencer
    link: /fr/guide/demarrage-rapide
    icon: rocket
  - theme: alt
    text: Documentation complète (anglais)
    link: /guide/what-is-bragnan
    icon: book
  - theme: alt
    text: Voir sur GitHub
    link: https://github.com/ndnci/bragnan
    icon: github

featureCards:
  - icon: server
    title: Chez vous
    details: Un script d’installation sur Linux avec Docker. Vos données restent dans votre PostgreSQL et vos volumes ; rien n’est envoyé ailleurs.
    link: /operations/install
  - icon: cpu
    title: N’importe quel modèle
    details: OpenAI, Anthropic, Gemini, Mistral, DeepSeek, Grok, OpenRouter, Vercel AI Gateway, Groq et bien d’autres, tout serveur compatible OpenAI, ou Ollama sur votre matériel. Des budgets qui arrêtent vraiment.
    link: /guide/models
  - icon: brain
    title: Il se souvient, et oublie sur demande
    details: Une mémoire par contexte, avec ses sources. Vous voyez ce qu’il sait, vous le corrigez, l’exportez ou le supprimez.
    link: /guide/features#memory
  - icon: list-check
    title: Il agit, et demande d’abord
    details: Tâches, automatisations, courrier, fichiers, bac à sable de code et navigateur. Toute action qui a un effet à l’extérieur attend votre accord.
    link: /guide/features#asking-and-approving
  - icon: shield-lock
    title: Sûr par conception
    details: Isolation des comptes dans la base, outils refusés par défaut, garde sur les accès réseau, secrets chiffrés, modèle de menaces publié.
    link: /security/threat-model
  - icon: devices
    title: Partout où vous êtes
    details: Application web, application mobile et extension de navigateur, appairées directement à votre instance. Aucun compte chez quelqu’un d’autre.
    link: /operations/mobile
---
