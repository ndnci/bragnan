---
name: sequence-analysis
description: "Reads, translates, aligns and compares DNA, RNA or protein sequences with Biopython."
tools: [workshop_run, workshop_files, workshop_batch]
category: learning
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: biology
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Use `$KIT_BIOLOGY/bin/python` with Biopython: read FASTA or GenBank with `SeqIO`, translate, find open reading frames, compute GC content.
3. Align pairs with `PairwiseAligner`, and give identity and score.
4. For many sequences, scikit-bio computes distances and diversity.
5. Say which genetic code and which scoring were used.
