---
name: latex-document
description: "Writes a scientific article or report in LaTeX and compiles it to PDF with Tectonic."
tools: [workshop_run, workshop_files, workshop_batch, workshop_run_online]
category: writing
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: writing
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Write the `.tex` file with a standard class (`article`, `report`), and the bibliography in a `.bib` file.
3. Compile with `tectonic main.tex`. Tectonic downloads the LaTeX packages it needs the first time: run that first compilation with `workshop_run_online`, then work offline.
4. Read the errors from the end of the log and fix them one at a time.
5. Copy the PDF back to the person's files.
