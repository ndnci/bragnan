---
name: medical-images
description: "Reads DICOM and NIfTI images, their metadata and measures, without identifying anyone."
tools: [workshop_run, workshop_files, workshop_batch]
category: health
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: medicine
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. This is for research and teaching, not for diagnosis: Bragnan is not a medical device. Say so in the answer.
3. Read DICOM with pydicom and NIfTI with NiBabel (`$KIT_MEDICINE/bin/python`); give dimensions, spacing and modality.
4. Remove or never show tags that identify a patient (name, birth date, identifiers).
5. Save slices or projections as PNG with matplotlib, with their scale.
