---
name: price-instruments
description: "Prices bonds and options and computes their risk measures with QuantLib."
tools: [workshop_run, workshop_files, workshop_batch]
category: finance
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: finance
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Use `$KIT_FINANCE/bin/python` with QuantLib: set the evaluation date, the day count and the calendar first.
3. Build the curve from the rates given, then the instrument (fixed-rate bond, European or American option) and its pricing engine.
4. Give the price with duration and convexity, or the Greeks, and the inputs used.
5. This is a calculation, not advice: say what the model assumes.
