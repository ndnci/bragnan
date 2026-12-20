---
name: spreadsheet-analysis
description: "Analyses a table: cleans it, answers a question with it, and shows the result."
tools: [find_files, read_file, run_code]
category: data
version: "1.0.0"
author: Bragnan
license: Apache-2.0
---

1. Read the first lines of the file and describe it: columns, number of rows, period, units. Ask what question it must answer.
2. Check it before using it: empty cells, duplicates, dates and numbers written in several ways, impossible values. Say what you corrected and how many lines it concerns.
3. Compute with `run_code`. Never estimate a figure that can be computed.
4. Answer in one sentence, then give the table or the chart that proves it.
5. Say what the data cannot show: a small sample, missing months, two things that move together without one causing the other.
6. Return the cleaned file if the user may need it again.

Only text files such as CSV can be read. Ask for an export when it is a spreadsheet file.
