---
name: convert-documents
description: "Converts documents between Markdown, Word, HTML, LaTeX and PDF with Pandoc, keeping citations."
tools: [workshop_run, workshop_files, workshop_batch]
category: writing
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: writing
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Use `pandoc in.md -o out.docx` (or `.html`, `.tex`, `.odt`); for PDF, `--pdf-engine=tectonic`.
3. Keep citations with `--citeproc --bibliography refs.bib`, and a style with `--csl` when asked.
4. Use `--reference-doc` for the person's Word template.
5. Check the result opens and keeps tables, pictures and equations.
