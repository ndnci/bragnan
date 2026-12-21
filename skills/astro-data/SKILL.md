---
name: astro-data
description: "Reads FITS files and catalogs, converts coordinates and units with Astropy."
tools: [workshop_run, workshop_files, workshop_batch, workshop_run_online]
category: learning
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: astronomy
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Use `$KIT_ASTRONOMY/bin/python` with Astropy: `fits.open` for images and tables, `SkyCoord` for coordinates, `units` for every quantity.
3. Query catalogs (SIMBAD, VizieR, Gaia) with astroquery through `workshop_run_online`, save the results, and analyse offline.
4. Show images with a sensible stretch and their world coordinates.
5. Give every number with its unit.
