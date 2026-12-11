#!/bin/sh
# English spelling of the repository (cspell.json): code, comments and documentation are written
# in English; translation catalogs and sample translations are the only exceptions.
#
#   spellcheck.sh        check every file of the repository (tracked, or new and not ignored)
#   spellcheck.sh -      check the text read from standard input (a pull request title)
set -eu
cd "$(dirname "$0")/../.."
cspell="npx --yes cspell@10.7.0"
if [ "${1:-}" = - ]; then
  exec $cspell lint --no-progress --no-summary stdin
fi
git ls-files --cached --others --exclude-standard | $cspell lint --no-progress --file-list stdin
