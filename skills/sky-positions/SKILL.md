---
name: sky-positions
description: "Computes where the Sun, Moon, planets and satellites are, their rise and set times, with Skyfield."
tools: [workshop_run, workshop_files, workshop_batch, workshop_run_online]
category: learning
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: astronomy
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Use `$KIT_ASTRONOMY/bin/python` with Skyfield. Its ephemeris files are downloaded: run the first step with `workshop_run_online`, keep them in the home, then work offline.
3. Give positions as altitude and azimuth for a place and time, with the time zone.
4. Find rise, set, transit and twilight times with `almanac`.
5. Say the precision of the result.
