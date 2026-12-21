---
name: r-analysis
description: "Analyses data in R with the tidyverse and writes a short report with R Markdown."
tools: [workshop_run, workshop_files, workshop_batch]
category: data
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: r
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Run R scripts with `Rscript script.R` (R and its packages are in the kit).
3. Read the data with readr or data.table, shape it with dplyr and tidyr, draw with ggplot2 and save with `ggsave`.
4. For models: `lm`/`glm`, mixed models with lme4, survival with survival.
5. For a report, write an `.Rmd` and render it with `Rscript -e 'rmarkdown::render("report.Rmd")'` (HTML needs no LaTeX).
