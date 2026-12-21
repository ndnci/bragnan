---
name: linear-programme
description: "Models a planning, allocation or scheduling problem and solves it exactly with HiGHS, Pyomo or OR-Tools."
tools: [workshop_run, workshop_files, workshop_batch]
category: data
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: optimisation
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Write down the decisions, the objective and the constraints in words, and confirm them with the person when it is unclear.
3. Use `$KIT_OPTIMISATION/bin/python`: Pyomo or `highspy` for linear and integer programmes, OR-Tools CP-SAT for scheduling and assignment, CVXPY for convex problems.
4. Solve, check the status (optimal, feasible, infeasible) and explain an infeasible model by the constraints that conflict.
5. Give the solution in a table and the value of the objective; say how far from optimal it is when it stopped early.
