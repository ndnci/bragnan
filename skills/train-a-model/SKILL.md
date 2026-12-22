---
name: train-a-model
description: "Trains and evaluates a machine-learning model on a table, with a fair test and the features that matter."
tools: [train_model, ask_trained_model, trainings, workshop_run, workshop_files, workshop_batch]
category: data
version: "1.1.0"
author: Bragnan
license: Apache-2.0
kit: ml
---

1. For one column of a table (CSV of Files), use `train_model`: it splits, compares methods and measures by itself. Ask first what must be foreseen and when; put in `ignore` every column that would not be known at that moment, and give `order` when rows follow time.
2. Say what the report says, its verdict first: better than a guess, not sure, or no better. Never present a model that is not better as useful. What counts most is not a cause.
3. Use it with `ask_trained_model`, and give the measured error along with the answers. For decisions about people, say that a person must decide.
4. For what it does not cover (text, pictures, several values per date, tuning), write a program in the workshop with `$KIT_ML/bin/python`: copy files with `workshop_files`, put a test set aside before anything else, compare with a simple baseline, tune on the training set only, and save the model as ONNX, never as a pickle.
