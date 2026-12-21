---
name: r-mixed-models
description: "Fits a mixed model in R with lme4 for repeated or grouped measures, and explains its effects."
tools: [workshop_run, workshop_files, workshop_batch]
category: data
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: r
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Use a mixed model when measures repeat on the same subjects, sites or batches: `lmer(y ~ treatment + (1 | subject))` in lme4, `glmer` for counts or yes/no.
3. Start simple, add random slopes only when the data support them; read warnings about convergence or singular fits and simplify.
4. Report fixed effects with confidence intervals (`confint`) and the variance of each random effect.
5. Check residuals against fitted values and say what the model assumes.
