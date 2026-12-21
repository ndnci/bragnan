---
name: openfoam-case
description: "Sets up, runs and reads a flow simulation with OpenFOAM, from a tutorial case or a mesh."
tools: [workshop_run, workshop_files, workshop_batch]
category: utilities
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: cfd
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Start from a case close to the problem, copied into the home: one of OpenFOAM's tutorials when the kit has them (`find $KIT_CFD -maxdepth 4 -type d -name tutorials`), or a minimal case written there.
3. Set the mesh (`blockMesh`, or a Gmsh mesh through `gmshToFoam`), the physical properties, the boundary conditions and the time step; check with `checkMesh`.
4. Run the solver (`simpleFoam`, `icoFoam`, `pisoFoam`…) within the time limit of one command: write results often, and go on from the last time written in the next call.
5. Read the results with PyVista or `postProcess`, and give the figures asked (drag, pressure drop, velocity) with a picture.
