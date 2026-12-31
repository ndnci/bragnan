#!/bin/sh
# Whether the images failed because the registry lost a part of what it had just received (images-again.yml): asked
# for the list of an image, it answers "blob unknown to registry" about a layer it accepted a second before. Nothing
# was wrong with what was built, and sending it again is enough.
#
#   sh .github/scripts/lost-upload.sh ATTEMPT < the log of the failed jobs    prints again, or nothing
#
# Only once: whatever fails a second time is left for somebody to read, and so is every other failure.
set -eu

if [ "${1:?the attempt that failed}" -gt 1 ]; then
  echo nothing
  exit 0
fi
if grep -q 'blob unknown to registry'; then echo again; else echo nothing; fi
