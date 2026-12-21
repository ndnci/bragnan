---
name: symbolic-maths
description: "Solves, simplifies, differentiates or integrates exactly with SymPy, and checks the answer numerically."
tools: [workshop_run, workshop_files, workshop_batch]
category: learning
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: maths
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Write the problem in SymPy with `$KIT_MATHS/bin/python`: symbols with their assumptions (positive, real, integer) change what can be simplified.
3. Solve, simplify, differentiate, integrate, expand in series or find limits; print the result with `sympy.latex` for the answer.
4. Check it: substitute numbers, compare with a numerical computation (mpmath or SciPy), or differentiate an integral back.
5. Show the main steps, not only the result.
