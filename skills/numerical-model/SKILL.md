---
name: numerical-model
description: "Solves equations, optimises or simulates with NumPy and SciPy, or GNU Octave for MATLAB scripts."
tools: [workshop_run, workshop_files, workshop_batch]
category: learning
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: maths
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Use `$KIT_MATHS/bin/python` with NumPy and SciPy (`solve_ivp` for differential equations, `optimize` for roots and minima, `linalg` for matrices); run a MATLAB-style script with `octave --no-gui script.m`.
3. Choose a step and a tolerance, then check the result does not change when they are halved.
4. Draw the solution with matplotlib and save it as PNG.
5. For the same model with many parameter values, use `workshop_batch` and print `RESULT name=value` lines.
