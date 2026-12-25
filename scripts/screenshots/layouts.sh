#!/bin/sh
# The pictures of the arrangements of the home screen (ADR-0156), from the `screenshots` branch into the web app
# (apps/web/public/layouts, ignored by Git): images.yml and docs.yml run it before they build the app. An
# arrangement without a picture is drawn by the app, so a missing one stops nothing.
# Usage: scripts/screenshots/layouts.sh [FOLDER with layout-*.png]   needs python3 with PIL
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
target="$root/apps/web/public/layouts"
from="${1:-}"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
if [ -z "$from" ]; then
  if ! git -C "$root" fetch -q --depth 1 origin screenshots; then
    echo "No screenshots branch: the app draws its arrangements." >&2
    exit 0
  fi
  git -C "$root" archive FETCH_HEAD current | tar -x -C "$tmp"
  from="$tmp/current"
fi
rm -rf "$target"
mkdir -p "$target"
python3 -I - "$root/contracts/layouts.json" "$from" "$target" <<'PYTHON'
import json, sys
from pathlib import Path
from PIL import Image

contract, source, target = json.loads(Path(sys.argv[1]).read_text()), Path(sys.argv[2]), Path(sys.argv[3])
names = [l["id"] for l in contract["layouts"]] + [f"phone-{l['id']}" for l in contract["phones"]]
total = 0
for name in names:
    both = [source / f"layout-{name}-{theme}.png" for theme in ("light", "dark")]
    if not all(p.is_file() for p in both):
        print(f"no picture of {name} yet: the app draws it")
        continue
    for path in both:
        to = target / (path.name.removeprefix("layout-").removesuffix(".png") + ".webp")
        Image.open(path).convert("RGB").save(to, "WEBP", quality=82, method=6)
        total += to.stat().st_size
print(f"{len(list(target.iterdir()))} pictures, {total // 1024} KB")
PYTHON
