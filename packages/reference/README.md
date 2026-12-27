# Reference lists

The values Bragnan accepts where the complete list is known: people pick them from a list, and the
server refuses anything else. The server compiles these files in
(`crates/core/src/reference.rs`), the app reads the same ones (`apps/web/src/lib/reference.ts`).

| File | What it holds | Where it comes from |
|---|---|---|
| `licenses.json` | Every license of SPDX, its name and what it allows | The [SPDX license list](https://spdx.org/licenses/) and, for the kinds, [ScanCode LicenseDB](https://scancode-licensedb.aboutcode.org/) (nexB, CC-BY-4.0), grouped by `scripts/licenses.mjs` |
| `currencies.json` | The currencies in use | ISO 4217, without funds, metals and codes for tests |
| `countries.json` | Countries and territories | ISO 3166-1 |
| `languages.json` | Languages, their English name and their own | ISO 639-1; the names are those of the Unicode CLDR |
| `regions.json` | The regions of Amazon S3 | The AWS documentation |

`node scripts/licenses.mjs` writes `licenses.json` again from the current lists. Names of currencies
and countries in other languages are not here: browsers know them in every language (`Intl.DisplayNames`).
