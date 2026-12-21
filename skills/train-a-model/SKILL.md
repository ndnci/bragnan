---
name: train-a-model
description: "Trains and evaluates a machine-learning model on a table, with a fair test and the features that matter."
tools: [workshop_run, workshop_files, workshop_batch]
category: data
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: ml
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Use `$KIT_ML/bin/python`. Split the data before anything else: a test set the model never sees, by time when rows follow time.
3. Start with a simple baseline (the majority class, a linear model), then scikit-learn pipelines, then gradient boosting (XGBoost, LightGBM).
4. Tune with cross-validation on the training set only; report the metric that matches the cost of errors (recall, F1, mean absolute error), with the baseline beside it.
5. Show which features matter (permutation importance) and where the model fails. Save it with joblib in the workshop.
