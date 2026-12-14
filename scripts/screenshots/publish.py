#!/usr/bin/env python3
"""Publish captured screenshots to a checkout of the `screenshots` branch.

The branch holds `current/` (the screens of main) and `pr-<n>/` (pull request
previews: `after/` every capture, `before/` and `diff/` for the changed ones).
Screens are compared with a tolerance, so anti-aliasing noise is not a change.

    publish.py current CAPTURES BRANCH_DIR --sha SHA --tree TREE [--presentation SCRIPT --screen NAME]
    publish.py pr N CAPTURES BRANCH_DIR --repo OWNER/NAME --sha SHA --tree TREE --summary OUT.md [--trusted]
               [--changed-files FILES.txt]
    publish.py remove N BRANCH_DIR

Prints `changed=true|false` for GitHub Actions outputs. Captures are untrusted
data (they may come from a fork): only `<name>-<light|dark>.png` files are read,
and `demo-data.json` (the static demo's recording, ADR-0047) when it is a
recording of the expected shape, of main or of a branch of this repository.
"""
import argparse
import importlib.util
import json
import re
import shutil
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageFilter

NAME = re.compile(r"^[a-z0-9][a-z0-9-]{0,60}-(light|dark)\.png$")
PIXEL_THRESHOLD = 24  # per-channel difference below this is rendering noise
MIN_PIXELS = 50
MIN_FRACTION = 0.0002
MAX_PIXELS = 40_000_000
DEMO_DATA = "demo-data.json"
MAX_DEMO_BYTES = 8 * 1024 * 1024
START, END = "<!-- screenshots:start -->", "<!-- screenshots:end -->"
# Files whose change can show on a screen: the web app's code and styles, and the English texts.
INTERFACE = re.compile(r"^(apps/web/src/.+(?<!\.test)\.(tsx|ts|css)|packages/i18n/messages/en\.json)$")
# Above this many rows, new screens are folded so that the description stays readable.
FOLD_NEW = 6


def captures(folder: Path) -> dict:
    found = {}
    for path in sorted(folder.glob("*.png")):
        if NAME.match(path.name) and path.is_file() and not path.is_symlink():
            found[path.name] = path
    return found


def demo_data(folder: Path):
    """The static demo's recording in `folder`, or None when there is none or it is not one."""
    path = folder / DEMO_DATA
    if not path.is_file() or path.is_symlink() or path.stat().st_size > MAX_DEMO_BYTES:
        return None
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (ValueError, UnicodeDecodeError):
        return None
    accounts = data.get("accounts") if isinstance(data, dict) else None
    shaped = (
        data.get("version") == 1
        and isinstance(data.get("recordedAt"), str)
        and isinstance(data.get("runs"), list)
        and isinstance(accounts, dict)
        and all(isinstance(accounts.get(a, {}).get("responses"), dict) for a in ("fresh", "lived"))
    )
    if not shaped:
        print(f"ignored {DEMO_DATA}: not a recording", file=sys.stderr)
        return None
    return path


def load(path: Path) -> Image.Image:
    image = Image.open(path)
    if image.width * image.height > MAX_PIXELS:
        raise ValueError(f"{path.name} is too large")
    return image.convert("RGB")


def compare(before: Path, after: Path):
    """Return (changed, diff image or None)."""
    a, b = load(before), load(after)
    if a.size != b.size:
        return True, None
    delta = ImageChops.difference(a, b).convert("L")
    mask = delta.point(lambda v: 255 if v > PIXEL_THRESHOLD else 0)
    count = mask.histogram()[255]
    if count < max(MIN_PIXELS, MIN_FRACTION * b.width * b.height):
        return False, None
    faded = Image.blend(b.convert("L").convert("RGB"), Image.new("RGB", b.size, "white"), 0.6)
    faded.paste(Image.new("RGB", b.size, (220, 38, 38)), (0, 0), mask.filter(ImageFilter.MaxFilter(5)))
    return True, faded


def publish_current(args) -> bool:
    new = captures(Path(args.captures))
    if not new:
        sys.exit("No captures to publish.")
    current = Path(args.branch_dir) / "current"
    current.mkdir(parents=True, exist_ok=True)
    old = captures(current)
    changed = False
    for name, path in new.items():
        if name not in old or compare(old[name], path)[0]:
            shutil.copyfile(path, current / name)
            changed = True
            print(f"updated {name}", file=sys.stderr)
    for name in old.keys() - new.keys():
        (current / name).unlink()
        changed = True
        print(f"removed {name}", file=sys.stderr)
    recording = demo_data(Path(args.captures))
    if recording is not None:
        shutil.copyfile(recording, current / DEMO_DATA)
        changed = True
        print(f"updated {DEMO_DATA}", file=sys.stderr)
    presentation = current / "presentation.png"
    if args.presentation and (changed or not presentation.exists()):
        light, dark = current / f"{args.screen}-light.png", current / f"{args.screen}-dark.png"
        if light.exists() and dark.exists():
            spec = importlib.util.spec_from_file_location("presentation", args.presentation)
            module = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(module)
            module.compose(str(light), str(dark), str(presentation))
            changed = True
    if changed:
        (current / "meta.json").write_text(json.dumps({"sha": args.sha, "tree": args.tree}) + "\n")
    return changed


def publish_pr(args) -> bool:
    new = captures(Path(args.captures))
    root = Path(args.branch_dir)
    old = captures(root / "current")
    target = root / f"pr-{int(args.number)}"
    shutil.rmtree(target, ignore_errors=True)
    for sub in ("after", "before", "diff"):
        (target / sub).mkdir(parents=True)
    rows, added = [], []
    for name, path in new.items():
        shutil.copyfile(path, target / "after" / name)
        if name not in old:
            added.append(name)
            continue
        changed, diff = compare(old[name], path)
        if changed:
            shutil.copyfile(old[name], target / "before" / name)
            if diff is not None:
                diff.save(target / "diff" / name, optimize=True)
            rows.append(name)
    removed = sorted(old.keys() - new.keys())
    # Kept so that main reuses it with the captures; a fork's is never published.
    recording = demo_data(Path(args.captures)) if args.trusted else None
    if recording is not None:
        shutil.copyfile(recording, target / "after" / DEMO_DATA)
    (target / "meta.json").write_text(
        json.dumps(
            {"sha": args.sha, "tree": args.tree, "trusted": args.trusted, "changed": rows, "added": added, "removed": removed}
        ) + "\n"
    )
    base = f"https://raw.githubusercontent.com/{args.repo}/screenshots/pr-{int(args.number)}"
    stamp = args.sha[:7]

    def img(kind, name):
        if not (target / kind / name).exists():
            return "—"
        url = f"{base}/{kind}/{name}?v={stamp}"
        return f'<a href="{url}"><img src="{url}" width="260"></a>'

    views = sorted({screen(name) for name in new})
    unchanged = sorted({screen(n) for n in new} - {screen(n) for n in rows + added})
    lines = [START, "### Screenshots", ""]
    lines.append(
        f"{len(views)} screens captured at `{stamp}` in light and dark by the Screenshots workflow, "
        f"compared with `main`: {count(rows, 'changed')}, {count(added, 'new')}, {count(removed, 'removed')}."
    )
    if rows:
        lines += ["", "Red marks the pixels that changed.", ""]
        lines += ["| Screen | Before | After | Difference |", "| --- | --- | --- | --- |"]
        for name in rows:
            lines.append(f"| `{name[:-4]}` | {img('before', name)} | {img('after', name)} | {img('diff', name)} |")
    if added:
        table = ["| New screen | Light | Dark |", "| --- | --- | --- |"]
        for view in sorted({screen(n) for n in added}):
            table.append(f"| `{view}` | {img('after', view + '-light.png')} | {img('after', view + '-dark.png')} |")
        if len({screen(n) for n in added}) > FOLD_NEW:
            lines += ["", f"<details><summary>New screens ({len({screen(n) for n in added})})</summary>", ""]
            lines += table + ["", "</details>"]
        else:
            lines += [""] + table
    if removed:
        lines += ["", "Removed: " + ", ".join(f"`{n[:-4]}`" for n in removed)]
    interface = [f for f in changed_files(args.changed_files) if INTERFACE.match(f)]
    if interface and not rows and not added:
        shown = interface[:20] + ([f"… and {len(interface) - 20} more"] if len(interface) > 20 else [])
        lines += [
            "",
            f"**Not shown:** this pull request changes {len(interface)} interface "
            f"file{'s' if len(interface) != 1 else ''} but no captured screen differs. "
            "The capture (`apps/web/screenshots/`) does not reach what changed: "
            "add the step that opens it.",
            "",
        ]
        lines += [f"- `{f}`" for f in shown]
    if unchanged:
        lines += ["", f"<details><summary>Unchanged screens ({len(unchanged)})</summary>", ""]
        lines += [", ".join(f"`{v}`" for v in unchanged), "", "</details>"]
    lines.append(END)
    Path(args.summary).write_text("\n".join(lines) + "\n")
    return True


def screen(name: str) -> str:
    """`presence-dark.png` -> `presence`: one screen, captured in both themes."""
    return re.sub(r"-(light|dark)\.png$", "", name)


def count(names, label: str) -> str:
    return f"{len({screen(n) for n in names})} {label}"


def changed_files(path):
    """The files the pull request changes, one per line, or none when the list was not given."""
    if not path or not Path(path).is_file():
        return []
    return [line.strip() for line in Path(path).read_text(encoding="utf-8").splitlines() if line.strip()]


def remove_pr(args) -> bool:
    target = Path(args.branch_dir) / f"pr-{int(args.number)}"
    if target.exists():
        shutil.rmtree(target)
        return True
    return False


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    current = sub.add_parser("current")
    current.add_argument("captures")
    current.add_argument("branch_dir")
    current.add_argument("--sha", required=True)
    current.add_argument("--tree", required=True)
    current.add_argument("--presentation", help="script whose compose(light, dark, out) draws presentation.png")
    current.add_argument("--screen", default="overview", help="the screen shown in the presentation image")
    pr = sub.add_parser("pr")
    pr.add_argument("number")
    pr.add_argument("captures")
    pr.add_argument("branch_dir")
    pr.add_argument("--repo", required=True)
    pr.add_argument("--sha", required=True)
    pr.add_argument("--tree", required=True)
    pr.add_argument("--summary", required=True)
    pr.add_argument("--trusted", action="store_true", help="captured from a branch of this repository, not a fork")
    pr.add_argument("--changed-files", help="the files the pull request changes, one per line")
    remove = sub.add_parser("remove")
    remove.add_argument("number")
    remove.add_argument("branch_dir")
    args = parser.parse_args()
    for key in ("sha", "tree"):
        if getattr(args, key, None) is not None and not re.fullmatch(r"[0-9a-f]{40}", getattr(args, key)):
            sys.exit(f"Invalid --{key}")
    changed = {"current": publish_current, "pr": publish_pr, "remove": remove_pr}[args.command](args)
    print(f"changed={'true' if changed else 'false'}")


if __name__ == "__main__":
    main()
