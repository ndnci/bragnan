#!/bin/sh
# Check that a pull request description fills its "## AI assistance" section: "None", or each AI
# tool and model used and what for (CONTRIBUTING.md). HTML comments, such as the template's
# guidance, do not count. Used by the "PR title" workflow.
#
#   check-ai-disclosure.sh FILE
set -eu

body=$(perl -0pe 's/<!--.*?-->//gs; s/\r//g' "$1")
if ! section=$(printf '%s\n' "$body" | awk '
  /^#+[[:space:]]/ {
    if (inside) exit
    if (tolower($0) ~ /^##[[:space:]]+ai assistance[[:space:]]*$/) { inside = 1; found = 1; next }
  }
  inside { print }
  END { if (!found) exit 1 }
'); then
  echo 'The description has no "## AI assistance" section; add it (CONTRIBUTING.md, "AI assistance").' >&2
  exit 1
fi
if [ -z "$(printf '%s' "$section" | tr -d '[:space:]')" ]; then
  echo 'The "## AI assistance" section is empty: write "None", or each AI tool and model you used and what for.' >&2
  exit 1
fi
