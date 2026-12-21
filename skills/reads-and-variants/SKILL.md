---
name: reads-and-variants
description: "Maps sequencing reads to a reference and calls variants with minimap2, samtools and bcftools."
tools: [workshop_run, workshop_files, workshop_batch]
category: learning
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: biology
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Map with `minimap2 -ax sr ref.fa reads_1.fq reads_2.fq` (`map-ont` or `map-hifi` for long reads), then `samtools sort` and `samtools index`.
3. Check the mapping with `samtools flagstat` and the depth with `samtools depth`.
4. Call variants with `bcftools mpileup -f ref.fa sorted.bam | bcftools call -mv -Oz -o calls.vcf.gz`, filter on quality and depth.
5. Large genomes may not fit in a workshop's memory or time limit: say so and work on a region.
