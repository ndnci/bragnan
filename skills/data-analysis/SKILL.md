---
name: data-analysis
description: "Explores a table of data and answers a question with figures, a chart and what they can and cannot say."
tools: [workshop_run, workshop_files, workshop_batch]
category: data
version: "1.0.0"
author: Bragnan
license: Apache-2.0
kit: data
---

1. Work in the workshop: copy the person's files in with `workshop_files`, run with `workshop_run`, copy results back with `workshop_files`.
2. Load it with `$KIT_DATA/bin/python`: pandas for files that fit in memory, Polars or DuckDB (`duckdb` on the command line) for large CSV or Parquet files.
3. Look before computing: rows, columns, types, missing values, duplicates, odd values. Say what you cleaned and why.
4. Answer the question asked with the simplest figure that does it (a count, a mean with its spread, a share), then a chart with matplotlib or seaborn saved as PNG.
5. Give the numbers with their units and the size of the data they come from; say when a difference may be chance.
