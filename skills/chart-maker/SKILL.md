---
name: chart-maker
description: "Draws a clear chart from figures, with the form that fits the message."
tools: [run_code, read_file, find_files]
category: data
version: "1.0.0"
author: Bragnan
license: Apache-2.0
---

1. Find the message: what should one see in three seconds? It becomes the title.
2. Choose the form: bars to compare, a line for time, points for a relation between two things, a single number when there is only one. A pie only for two or three shares.
3. Draw with `run_code` and save a PNG in `out/`. Start bars at zero, label directly instead of a legend when possible, give the units and the source.
4. Use few colours: one for what matters, grey for the rest. They must stay readable in black and white.
5. Check the values against the data before showing it.
