---
name: molecule-properties
description: "Reads molecules from SMILES or files and computes their properties, similarity and pictures with RDKit."
tools: [workshop_run, workshop_files, workshop_batch]
category: learning
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: chemistry
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Use `$KIT_CHEMISTRY/bin/python` with RDKit: read SMILES, SDF or MOL; say which ones could not be read.
3. Compute what is asked: molecular weight, logP, polar surface area, hydrogen-bond donors and acceptors, rings, Lipinski's rule of five.
4. Compare molecules with Morgan fingerprints and Tanimoto similarity; find substructures with SMARTS.
5. Draw them as PNG with `Draw.MolsToGridImage`. Convert formats with `obabel` when asked.
