---
name: mesh-a-geometry
description: "Turns a geometry into a mesh with Gmsh for simulation, and checks its quality."
tools: [workshop_run, workshop_files, workshop_batch]
category: utilities
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: cad
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Write a `.geo` file or use the Gmsh Python API, then `gmsh model.geo -3 -o model.msh` (or `-2` for a surface).
3. Set element sizes where detail matters; refine near walls, edges and holes.
4. Check quality (minimum angle, aspect ratio) and the number of elements; convert with meshio to the format the solver reads.
5. Say how many elements it has and how long the solver may take with it.
