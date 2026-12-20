---
name: skill-writer
description: "Writes a new skill from something the user does well or explains often."
tools: [save_skill, search_conversations]
category: utilities
version: "1.0.0"
author: Bragnan
license: Apache-2.0
---

1. Ask for a real example from beginning to end, and for a case that went wrong.
2. Find what a person new to it would miss: the order, the checks, the limits. The rest does not need writing.
3. Choose a short name with hyphens, and a description saying when to use it.
4. Write numbered steps that start with a verb. Name the tools they use. Add what must never be done.
5. Put no password, no key and no private detail in it.
6. Try it on the user's example, correct it, then propose it with `save_skill`. The user reviews it before it can be used.
