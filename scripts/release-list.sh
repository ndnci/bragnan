#!/usr/bin/env bash
# Writes the release list instances read to offer updates (H-003, ADR-0063, crates/releases): one
# entry for every version of CHANGELOG.md up to the one being released, with its notes, date,
# channel and page. The version being released also names its deployment files
# (bragnan-deploy-<v>.tar.gz and its SHA-256), the digest of each image and the SHA-256 of each
# version without containers (ADR-0262), which the manager checks before it updates an install.
# The previous list, when given, keeps the files of older versions. Sign the result with
# `bragnan release sign`.
# The pictures of the notes (ADR-0279) leave the text, which older instances show as it is, for a list of
# their own, with the SHA-256 of each. One that cannot be read is left out with a warning: it never stops
# a version. BRAGNAN_PICTURES_FROM (a folder) and BRAGNAN_CHANGELOG replace GitHub and CHANGELOG.md in tests.
#
#   scripts/release-list.sh v0.3.0 --bundle dist/release/v0.3.0/bragnan-deploy-0.3.0.tar.gz \
#     --image server=sha256:… --image web=sha256:… [--native x86_64=<sha256>] [--previous releases.json] \
#     [--repository owner/name] > releases.json
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$BRAGNAN_ROOT"

tag="" bundle="" previous="" images="" native="" repository="${GITHUB_REPOSITORY:-}" server="${GITHUB_SERVER_URL:-https://github.com}"
while [ $# -gt 0 ]; do
  case "$1" in
    --bundle) bundle="$2"; shift ;;
    --previous) previous="$2"; shift ;;
    --image)
      [[ "$2" =~ ^[a-z][a-z-]*=sha256:[0-9a-f]{64}$ ]] || die "--image needs name=sha256:<64 hex digits>, not $2"
      images="$images $2"; shift ;;
    --native)
      [[ "$2" =~ ^(x86_64|aarch64)=[0-9a-f]{64}$ ]] || die "--native needs x86_64=<64 hex digits> or aarch64=<64 hex digits>, not $2"
      native="$native $2"; shift ;;
    --repository) repository="$2"; shift ;;
    -*) die "unknown option $1" ;;
    *) tag="$1" ;;
  esac
  shift
done
[ -n "$tag" ] || die "usage: $0 vX.Y.Z --bundle FILE [--previous releases.json] [--repository owner/name]"
[ -n "$bundle" ] && [ -f "$bundle" ] || die "--bundle needs the bragnan-deploy archive of this version"
[ -z "$previous" ] || [ -f "$previous" ] || die "$previous does not exist"
if [ -z "$repository" ]; then
  repository="$(git remote get-url origin 2>/dev/null | sed -E 's#^(git@[^:]+:|https?://[^/]+/)##; s#\.git$##')"
fi
version="${tag#v}"
sha="$(sha256sum "$bundle" | awk '{print $1}')"

PICTURES_TOOL="$BRAGNAN_ROOT/scripts/release-pictures.py" python3 -I - "$version" "$server/$repository" "$(basename "$bundle")" "$sha" "${previous:-}" "$images" "$native" <<'EOF'
import hashlib, importlib.util, json, os, re, sys, time, urllib.request

version, repo_url, bundle_name, bundle_sha, previous, images, native = sys.argv[1:8]
images = dict(i.split("=", 1) for i in images.split())
native = dict(i.split("=", 1) for i in native.split())

def key(v):
    core, _, pre = v.partition("-")
    return (tuple(int(x) for x in core.split(".")), pre == "", pre)

spec = importlib.util.spec_from_file_location("release_pictures", os.environ["PICTURES_TOOL"])
tool = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tool)

# Sections of CHANGELOG.md: "## 0.2.0 — 2026-12-11", up to the next "## ".
text = open(os.environ.get("BRAGNAN_CHANGELOG", "CHANGELOG.md"), encoding="utf-8").read()
heading = re.compile(r"^## (\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?) [—-] (\d{4}-\d{2}-\d{2})\s*$", re.M)
found = list(heading.finditer(text))
if not any(m.group(1) == version for m in found):
    sys.exit(f"CHANGELOG.md has no section for {version}: add '## {version} — YYYY-MM-DD'")

old = {}
if previous:
    for r in json.load(open(previous, encoding="utf-8")).get("releases", []):
        old[r["version"]] = r

# What the previous list says of a picture stays: its address never gives anything else.
known = {
    side["url"]: side
    for r in old.values()
    for p in r.get("pictures", [])
    for view in (p.get("before"), p["after"])
    if view
    for side in view.values()
}

def read(url):
    folder = os.environ.get("BRAGNAN_PICTURES_FROM")
    if folder:
        return open(os.path.join(folder, url.rsplit("/", 1)[1] + ".png"), "rb").read()
    for wait in (2, 8, None):
        try:
            with urllib.request.urlopen(url, timeout=30) as answer:
                return answer.read(tool.MAX_BYTES + 1)
        except OSError:
            if wait is None:
                raise
            time.sleep(wait)

def described(url):
    if url not in known:
        data = read(url)
        size = tool.png_size(data)
        if not size or len(data) > tool.MAX_BYTES:
            raise ValueError("not a PNG, or too large")
        known[url] = {
            "url": url, "sha256": hashlib.sha256(data).hexdigest(), "width": size[0], "height": size[1],
        }
    return known[url]

def pictures_of(version, found):
    out = []
    for p in found:
        try:
            for view in ("before", "after"):
                if view in p:
                    p[view] = {theme: described(url) for theme, url in p[view].items()}
            out.append(p)
        except (OSError, ValueError) as error:
            print(f"::warning title=Release list::a picture of {version} is left out ({p['caption']}): {error}",
                  file=sys.stderr)
    return out

releases = []
for i, m in enumerate(found):
    v, date = m.group(1), m.group(2)
    if key(v) > key(version):
        continue
    end = found[i + 1].start() if i + 1 < len(found) else len(text)
    nxt = re.search(r"^## ", text[m.end():end], re.M)
    body = text[m.end(): m.end() + nxt.start() if nxt else end].strip()
    body, pictures = tool.split_pictures(body)
    r = {
        "version": v,
        "channel": "beta" if "-" in v else "stable",
        "date": date,
        "notes": {"en": body},
        "url": f"{repo_url}/releases/tag/v{v}",
        # Database changes are one-way: going back means restoring the backup made before.
        "rollback": "restore",
        "breaking": bool(re.search(r"^### (Breaking|Removed)", body, re.M)),
    }
    pictures = pictures_of(v, pictures)
    if pictures:
        r["pictures"] = pictures
    if v == version:
        r["bundle"] = {"url": f"{repo_url}/releases/download/v{v}/{bundle_name}", "sha256": bundle_sha}
        if images:
            r["images"] = images
        if native:
            r["native"] = native
    elif v in old:
        for kept in ("bundle", "images", "native"):
            if old[v].get(kept):
                r[kept] = old[v][kept]
    releases.append(r)

releases.sort(key=lambda r: key(r["version"]), reverse=True)
json.dump({"schema": 1, "releases": releases}, sys.stdout, indent=2, ensure_ascii=False)
sys.stdout.write("\n")
EOF
