---
name: volatility-model
description: "Studies the returns of a series, fits a GARCH model with arch and estimates value at risk."
tools: [workshop_run, workshop_files, workshop_batch]
category: finance
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: finance
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Use `$KIT_FINANCE/bin/python`: compute returns, then describe them (mean, volatility, skew, fat tails).
3. Fit a GARCH model with arch (`arch_model`), check its residuals, and forecast volatility.
4. Estimate value at risk and expected shortfall, and backtest them on the past.
5. Say the period used and that the past does not guarantee the future.
