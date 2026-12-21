---
name: parameter-sweep
description: "Runs the same simulation for a range of parameters at once, and gathers the results in one table."
tools: [workshop_run, workshop_files, workshop_batch]
category: utilities
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: cfd
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Make the case take its parameter from the command line or a file, and print each result as `RESULT name=value`.
3. Run the series with `workshop_batch`, one row per value; keep each run's files in its own folder (`run-{value}`).
4. Check that each run converged before using its result.
5. Gather the table, draw the result against the parameter, and say where it changes most.
