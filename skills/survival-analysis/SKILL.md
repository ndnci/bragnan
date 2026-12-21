---
name: survival-analysis
description: "Analyses time to an event in a study with Kaplan-Meier curves and Cox models, for research only."
tools: [workshop_run, workshop_files, workshop_batch]
category: health
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: medicine
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. This is for research and teaching, not to decide anyone's care: Bragnan is not a medical device. Say so in the answer.
3. Use `$KIT_MEDICINE/bin/python` with lifelines: Kaplan-Meier curves by group, the log-rank test, Cox regression with hazard ratios and their confidence intervals.
4. Check proportional hazards (`check_assumptions`) and say how censoring was handled.
5. Never put names or identifiers of patients in results; work on what the person gave, de-identified.
