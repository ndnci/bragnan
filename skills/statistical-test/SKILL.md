---
name: statistical-test
description: "Chooses and runs the right statistical test for a question, and explains the result in plain words."
tools: [workshop_run, workshop_files, workshop_batch]
category: data
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: data
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. State the question as a comparison or a relation, and the kind of each variable (numbers, categories, paired or not).
3. Choose the test: t-test or Mann-Whitney for two groups, ANOVA or Kruskal-Wallis for more, chi-squared or Fisher for counts, correlation or regression (statsmodels) for relations.
4. Check its conditions (normality, equal variances, enough per cell) and switch test when they fail.
5. Report the effect size with its confidence interval, not only the p-value, and say what the test cannot show (cause, other factors).
