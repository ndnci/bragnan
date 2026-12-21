---
name: coordinates
description: "Converts coordinates between systems and computes distances and bearings with pyproj."
tools: [workshop_run, workshop_files, workshop_batch]
category: data
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: maps
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Use pyproj (`$KIT_MAPS/bin/python`): `Transformer.from_crs(..., always_xy=True)` to convert, `Geod` for distances and bearings on the ellipsoid.
3. Say which system each coordinate is in (EPSG code) and the order of the axes.
4. Give results with a sensible precision (a metre is about 0.00001 degree).
5. For many points, read and write CSV.
