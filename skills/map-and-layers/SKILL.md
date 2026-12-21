---
name: map-and-layers
description: "Reads geographic layers, joins them, measures and draws a map with GeoPandas."
tools: [workshop_run, workshop_files, workshop_batch]
category: data
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: maps
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Use `$KIT_MAPS/bin/python` with GeoPandas for vector files (GeoJSON, Shapefile, GeoPackage) and Rasterio for rasters (GeoTIFF).
3. Check the coordinate system of each layer and reproject to the same one; use a projected system in metres for distances and areas.
4. Join by location (`sjoin`), buffer, clip, dissolve; give areas and lengths with their units.
5. Draw the map with matplotlib, with a legend and a scale, and save it as PNG; `ogr2ogr` and `gdalwarp` convert formats.
