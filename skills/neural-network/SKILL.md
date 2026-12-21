---
name: neural-network
description: "Trains a small neural network with PyTorch on the server's processors, and knows when not to."
tools: [workshop_run, workshop_files, workshop_batch]
category: data
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: ml
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. PyTorch runs on the processors here, without a graphics card: keep models and data small, or use gradient boosting for tables.
3. Use `$KIT_ML/bin/python`; set `torch.manual_seed` for runs that can be repeated, and `torch.set_num_threads` to the workshop's processors.
4. Watch the loss on a validation set each epoch and stop when it no longer improves; a run must end within the time limit, so save checkpoints and go on in the next call.
5. Report the test metric and the time it took.
