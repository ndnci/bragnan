---
name: convert-data
description: "Converts or cleans data: CSV, JSON, dates, units, lists."
tools: [run_code, read_file, find_files]
category: data
version: "1.0.0"
author: Bragnan
license: Apache-2.0
---

1. Look at a sample of what comes in, and ask for an example of what must come out if it is not obvious.
2. Write the program and run it with `run_code` on the whole file.
3. Never drop a line in silence. Count what came in, what went out, and list what could not be converted with the reason.
4. Keep the text as it is: accents, spaces inside values, zeros at the start of codes and phone numbers.
5. Return the file, and show the first lines to check.
