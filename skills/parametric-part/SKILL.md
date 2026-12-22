---
name: parametric-part
description: "Designs a parametric 3D part with CadQuery and exports STEP and STL files to print or machine."
tools: [workshop_run, workshop_files, workshop_batch]
category: utilities
version: "1.1.0"
author: Bragnan
license: Apache-2.0
kit: cad
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Write the part in Python with CadQuery (`$KIT_CAD/bin/python`): dimensions as named parameters at the top, in millimetres.
3. Build from sketches and features (extrude, cut, fillet, holes), check the volume and bounding box, and print them.
4. Export `cq.exporters.export(part, 'part.step')` and `.stl`, copy both to the person's files, and show the part in the answer with the STL's file id: a `view:scene` block whose body is `{"title": "…", "file": "<id>"}`. People turn it around there.
5. For variants (thickness, diameter), run the same script through `workshop_batch` with the parameters.
