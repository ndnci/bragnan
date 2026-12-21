---
name: what-if
description: "Explores how the best plan changes when costs, capacities or demands change."
tools: [workshop_run, workshop_files, workshop_batch]
category: data
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: optimisation
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Solve the base case first, then change one input at a time.
3. Run the variants with `workshop_batch`, printing `RESULT objective=…` and the decisions that change.
4. Read shadow prices or reduced costs for linear models: what one more unit of a resource is worth.
5. Summarise which inputs matter and from which value the plan changes.
