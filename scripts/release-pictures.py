#!/usr/bin/env python3
"""Pictures of the release notes (ADR-0279): what a pull request changes on a screen, shown.

A pull request that people notice has a file of its own, `changes/<topic>.md`: a part of the
changelog, with its pictures. `release-prepare.sh` gathers these files into CHANGELOG.md.

    release-pictures.py mark IN.png OUT.png [--box X,Y,W,H] [--arrow X,Y,W,H] [--focus X,Y,W,H]
                                            [--crop X,Y,W,H] [--marks FILE.json]
    release-pictures.py upload --caption TEXT --after PREFIX [--before PREFIX] [--issue N]
    release-pictures.py check [--base origin/main | --changed-files FILES.txt]
    release-pictures.py gather CHANGELOG.md changes/

`mark` draws a frame around what matters (`--box`), an arrow to it (`--arrow`: give the place it
points at), and blurs the rest (`--focus`: what stays sharp). Places are in pixels of IN.png, and each
option can be given several times. There is never a word in a picture: Bragnan has 22 languages.

`upload` takes PREFIX-light.png and PREFIX-dark.png, stores them on GitHub as attachments of a comment
and prints the lines to paste under an item of `changes/<topic>.md`. What is uploaded is PUBLIC and can
never be deleted: fictional data only, never a screen of a real instance.

`check` warns when an interface file changed and no picture shows it. It never fails.
"""
import argparse
import html
import json
import os
import re
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

ISSUE_LABEL = "version-pictures"
ATTACHMENT = r"https://github\.com/user-attachments/assets/[0-9a-f-]{36}"
# One picture, on one line, exactly as `block` writes it: the readers of the changelog
# (release-list.sh, announce-discord.mjs) know no other form.
PICTURE = re.compile(
    rf'<picture><source media="\(prefers-color-scheme: dark\)" srcset="(?P<dark>{ATTACHMENT})">'
    rf'<img src="(?P<light>{ATTACHMENT})" alt="(?P<alt>[^"<>]*)" width="\d+"></picture>'
)
NO_PICTURE = re.compile(r"<!--\s*No picture:\s*(\S.*?)\s*-->")
# What shows on a screen: the components and styles of the web app and of the phone app.
INTERFACE = re.compile(r"^apps/(web/src|mobile/(app|src))/.+(?<!\.test)\.(tsx|css)$")
CHANGE = re.compile(r"^changes/(?!README\.md$)[^/]+\.md$")

MARK = (255, 90, 54)
WIDE, HALF = 720, 340


# ---- reading the notes -------------------------------------------------------------------------


def split_pictures(notes):
    """The notes without their pictures, and the pictures with the item each belongs to.

    A line that holds pictures is a picture alone, or the row of a Before / After table, whose two
    first lines go with it. `item` counts the "- " items of the notes from 0.
    """
    kept, found = [], []
    item = -1
    just_shown = False
    for line in notes.split("\n"):
        pictures = list(PICTURE.finditer(line))
        if pictures:
            sides = [
                {"light": m["light"], "dark": m["dark"], "caption": html.unescape(m["alt"])} for m in pictures
            ]
            after = sides[-1]
            entry = {"item": max(item, 0), "caption": after.pop("caption"), "after": after}
            if len(sides) == 2:
                entry["before"] = {side: sides[0][side] for side in ("light", "dark")}
                # The two first lines of the table.
                while kept and re.match(r"\s*\|", kept[-1]):
                    kept.pop()
            found.append(entry)
            while kept and not kept[-1].strip():
                kept.pop()
            just_shown = True
            continue
        is_item = re.match(r"[-*] ", line)
        item += bool(is_item)
        if just_shown:
            if not line.strip():
                continue
            # Items that only a picture kept apart follow each other again.
            if not is_item:
                kept.append("")
            just_shown = False
        kept.append(line)
    return "\n".join(kept).strip(), found


def png_size(data):
    """Width and height of a PNG, or None when it is not one."""
    if len(data) < 24 or data[:8] != b"\x89PNG\r\n\x1a\n" or data[12:16] != b"IHDR":
        return None
    return struct.unpack(">II", data[16:24])


# ---- mark --------------------------------------------------------------------------------------


def place(text):
    values = [float(v) for v in text.split(",")]
    if len(values) != 4 or values[2] <= 0 or values[3] <= 0:
        raise argparse.ArgumentTypeError("a place is X,Y,WIDTH,HEIGHT in pixels")
    return values


def mark(args):
    from PIL import Image, ImageDraw, ImageEnhance, ImageFilter

    marks = {"box": list(args.box), "arrow": list(args.arrow), "focus": list(args.focus), "crop": args.crop}
    if args.marks:
        given = json.loads(Path(args.marks).read_text(encoding="utf-8"))
        for kind in ("box", "arrow", "focus"):
            marks[kind] += given.get(kind, [])
        marks["crop"] = marks["crop"] or given.get("crop")
    image = Image.open(args.source).convert("RGB")
    size = image.size
    for kind in ("box", "arrow", "focus"):
        for x, y, w, h in marks[kind]:
            if x >= size[0] or y >= size[1] or x + w <= 0 or y + h <= 0:
                sys.exit(f"--{kind} {x:g},{y:g},{w:g},{h:g} is outside of the picture ({size[0]}x{size[1]})")
    # Drawn three times larger, then reduced: smooth edges.
    fine = 3
    unit = max(1.0, size[0] / 1440)

    def layer():
        return Image.new("L", (size[0] * fine, size[1] * fine), 0)

    def around(rect, by):
        x, y, w, h = rect
        return [(x - by) * fine, (y - by) * fine, (x + w + by) * fine, (y + h + by) * fine]

    if marks["focus"]:
        sharp = layer()
        draw = ImageDraw.Draw(sharp)
        for rect in marks["focus"]:
            draw.rounded_rectangle(around(rect, 8 * unit), radius=14 * unit * fine, fill=255)
        sharp = sharp.resize(size, Image.LANCZOS).filter(ImageFilter.GaussianBlur(2 * unit))
        rest = ImageEnhance.Brightness(image.filter(ImageFilter.GaussianBlur(5 * unit))).enhance(0.8)
        image = Image.composite(image, rest, sharp)

    def paint(shape):
        nonlocal image
        for colour, extra in (((255, 255, 255), 1.5 * unit), (MARK, 0)):
            mask = layer()
            shape(ImageDraw.Draw(mask), extra)
            image.paste(Image.new("RGB", size, colour), (0, 0), mask.resize(size, Image.LANCZOS))

    line = 3 * unit
    for rect in marks["box"]:

        def frame(draw, extra, rect=rect):
            draw.rounded_rectangle(
                around(rect, 8 * unit + line / 2 + extra),
                radius=14 * unit * fine,
                outline=255,
                width=round((line + 2 * extra) * fine),
            )

        paint(frame)
    for rect in marks["arrow"]:
        tip, tail = arrow(rect, size, unit)

        def drawn(draw, extra, tip=tip, tail=tail):
            dx, dy = tip[0] - tail[0], tip[1] - tail[1]
            length = (dx * dx + dy * dy) ** 0.5
            ux, uy = dx / length, dy / length
            head = 20 * unit
            neck = (tip[0] - ux * head * 0.8, tip[1] - uy * head * 0.8)
            width = (5 * unit + 2 * extra) * fine
            start = (tail[0] - ux * extra, tail[1] - uy * extra)
            draw.line([(start[0] * fine, start[1] * fine), (neck[0] * fine, neck[1] * fine)], 255, round(width))
            point = (tip[0] + ux * extra * 2, tip[1] + uy * extra * 2)
            base = (tip[0] - ux * (head + extra), tip[1] - uy * (head + extra))
            side = head * 0.6 + extra * 1.6
            corners = [point, (base[0] - uy * side, base[1] + ux * side), (base[0] + uy * side, base[1] - ux * side)]
            draw.polygon([(x * fine, y * fine) for x, y in corners], fill=255)

        paint(drawn)
    if marks["crop"]:
        x, y, w, h = marks["crop"]
        image = image.crop((max(0, round(x)), max(0, round(y)), min(size[0], round(x + w)), min(size[1], round(y + h))))
    Path(args.target).parent.mkdir(parents=True, exist_ok=True)
    image.save(args.target, optimize=True)
    print(f"{args.target} {image.width}x{image.height}")


def arrow(rect, size, unit):
    """From the side of `rect` with the most room: the end of the arrow, and where it starts."""
    x, y, w, h = rect
    gap, long = 14 * unit, 90 * unit
    middle = (x + w / 2, y + h / 2)
    room = {"left": x, "right": size[0] - x - w, "top": y, "bottom": size[1] - y - h}
    side = max(room, key=room.get)
    slope = long * 0.35
    if side == "left":
        return (x - gap, middle[1]), (x - gap - long, middle[1] + slope)
    if side == "right":
        return (x + w + gap, middle[1]), (x + w + gap + long, middle[1] + slope)
    if side == "top":
        return (middle[0], y - gap), (middle[0] + slope, y - gap - long)
    return (middle[0], y + h + gap), (middle[0] + slope, y + h + gap + long)


# ---- upload ------------------------------------------------------------------------------------


def gh(args, cwd=None):
    done = subprocess.run(["gh", *args], cwd=cwd, capture_output=True, text=True)
    if done.returncode:
        sys.exit(f"gh {args[0]} {args[1]}: {(done.stderr or done.stdout).strip()}")
    return done.stdout.strip()


def tag(light, dark, caption, width):
    return (
        f'<picture><source media="(prefers-color-scheme: dark)" srcset="{dark}">'
        f'<img src="{light}" alt="{html.escape(caption, quote=True)}" width="{width}"></picture>'
    )


def block(caption, after, before=None):
    """The lines to paste under an item. `after` and `before` are (light, dark)."""
    if not before:
        return f"\n  {tag(*after, caption, WIDE)}\n"
    return (
        "\n  | Before | After |\n  | --- | --- |\n"
        f"  | {tag(*before, caption, HALF)} | {tag(*after, caption, HALF)} |\n"
    )


def upload(args):
    caption = " ".join(args.caption.split())
    if not caption or re.search(r"[|<>]", caption):
        sys.exit("--caption: one sentence that says what the picture shows, without |, < or >")
    files, sizes = [], {}
    for prefix in filter(None, (args.before, args.after)):
        for theme in ("light", "dark"):
            path = Path(f"{prefix}-{theme}.png")
            data = path.read_bytes() if path.is_file() else sys.exit(f"{path} does not exist")
            if not png_size(data):
                sys.exit(f"{path} is not a PNG")
            if len(data) > MAX_BYTES:
                sys.exit(f"{path} is larger than {MAX_BYTES // 1024 // 1024} MB: crop it (mark --crop)")
            files.append(path.resolve())
            sizes[path] = png_size(data)
    if len(set(sizes.values())) > 1:
        said = ", ".join(f"{path} {w}x{h}" for path, (w, h) in sizes.items())
        sys.exit(
            f"these pictures do not have the same size: {said}. Before and after show the same screen, cut at the same "
            "place. If the screen did not exist before, send one picture, without --before"
        )
    issue = args.issue or gh(
        ["issue", "list", "--label", ISSUE_LABEL, "--state", "all", "--json", "number", "--jq", ".[0].number"]
    )
    if not issue:
        sys.exit(f"no issue has the label {ISSUE_LABEL}: give --issue")
    with tempfile.TemporaryDirectory() as folder:
        # Plain names: `gh` finds each reference of the text among the files it is given.
        body = [caption, ""]
        for i, path in enumerate(files):
            Path(folder, f"{i}.png").write_bytes(path.read_bytes())
            body.append(f"![{path.stem}](./{i}.png)")
        Path(folder, "body.md").write_text("\n".join(body), encoding="utf-8")
        attach = [a for i in range(len(files)) for a in ("--attach", f"./{i}.png")]
        repo = gh(["repo", "view", "--json", "nameWithOwner", "--jq", ".nameWithOwner"])
        url = gh(["issue", "comment", str(issue), "--repo", repo, "--body-file", "body.md", *attach], cwd=folder)
    comment = url.rsplit("issuecomment-", 1)[-1].split()[0]
    said = gh(["api", f"repos/{repo}/issues/comments/{comment}", "--jq", ".body"])
    sent = re.findall(ATTACHMENT, said)
    if len(sent) != len(files):
        sys.exit(f"{len(sent)} of {len(files)} pictures were uploaded: see {url}")
    pairs = [tuple(sent[i : i + 2]) for i in range(0, len(sent), 2)]
    print(block(caption, pairs[-1], pairs[0] if args.before else None))


# ---- check -------------------------------------------------------------------------------------


def check(args):
    if args.changed_files:
        files = Path(args.changed_files).read_text(encoding="utf-8").split("\n")
    else:
        run = ["git", "diff", "--name-only", f"{args.base}...HEAD"]
        files = subprocess.run(run, check=True, capture_output=True, text=True).stdout.split("\n")
    interface = [f for f in files if INTERFACE.match(f)]
    notes = [f for f in files if CHANGE.match(f) and Path(f).is_file()]
    text = "\n".join(Path(f).read_text(encoding="utf-8") for f in notes)
    if not interface or PICTURE.search(text) or NO_PICTURE.search(text):
        print("pictures of the release notes: nothing is missing")
        return
    what = f"{len(interface)} interface file{'s' if len(interface) != 1 else ''} changed ({interface[0]}…)"
    where = ", ".join(notes) if notes else "changes/ has no file for this change"
    said = (
        f"{what} and no picture shows it: {where}. Add one with scripts/release-pictures.py, "
        "or say why there is nothing to show: <!-- No picture: the reason --> (AGENTS.md, Pictures of a version)"
    )
    print(f"::warning title=Release notes::{said}" if os.environ.get("GITHUB_ACTIONS") else f"warning: {said}")


# ---- gather ------------------------------------------------------------------------------------


def sections(text):
    """[(heading or "", lines)], in order; what comes before the first heading has none."""
    out = [("", [])]
    for line in text.strip().split("\n"):
        if line.startswith("### "):
            out.append((line, []))
        else:
            out[-1][1].append(line)
    return [(h, "\n".join(lines).strip()) for h, lines in out if h or "\n".join(lines).strip()]


def gather(args):
    """Moves changes/*.md into the Unreleased section; the same headings are put together."""
    changelog = Path(args.changelog)
    text = changelog.read_text(encoding="utf-8")
    found = re.search(r"^## Unreleased[^\n]*\n(.*?)(?=^## |\Z)", text, re.M | re.S)
    if not found:
        sys.exit(f"{changelog} has no '## Unreleased' section")
    files = sorted(p for p in Path(args.folder).glob("*.md") if p.name != "README.md")
    if not files:
        return
    merged, without = {}, []
    present = found[1]
    if present.strip() == "Nothing yet.":
        present = ""
    for name, body in [("", present), *((p.name, p.read_text(encoding="utf-8")) for p in files)]:
        if re.search(r"^#{1,2} ", body, re.M):
            sys.exit(f"changes/{name}: its headings start with ###")
        if name and not PICTURE.search(body):
            reason = NO_PICTURE.search(body)
            without.append(f"changes/{name}: {reason[1] if reason else 'no picture'}")
        for heading, lines in sections(NO_PICTURE.sub("", body)):
            merged.setdefault(heading, []).append(lines)
    parts = []
    for heading, bodies in sorted(merged.items(), key=lambda part: part[0] != ""):
        body = bodies[0]
        for more in bodies[1:]:
            # An item that ends with a picture keeps an empty line after it.
            apart = "\n\n" if PICTURE.search(body.split("\n")[-1]) or not more.startswith("- ") else "\n"
            body += apart + more
        parts.append(f"{heading}\n{body}" if heading else body)
    new = "\n" + "\n\n".join(parts) + "\n\n"
    changelog.write_text(text[: found.start(1)] + new + text[found.end(1) :], encoding="utf-8")
    for path in files:
        path.unlink()
    print(f"{len(files)} files of changes/ are in the Unreleased section")
    for line in without:
        print(f"  without a picture: {line}")


MAX_BYTES = 2 * 1024 * 1024


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    m = sub.add_parser("mark")
    m.add_argument("source")
    m.add_argument("target")
    for kind in ("box", "arrow", "focus"):
        m.add_argument(f"--{kind}", action="append", type=place, default=[])
    m.add_argument("--crop", type=place)
    m.add_argument("--marks", help="the places as JSON, written by apps/web/screenshots/mark.ts")
    u = sub.add_parser("upload")
    u.add_argument("--caption", required=True)
    u.add_argument("--after", required=True, help="PREFIX of PREFIX-light.png and PREFIX-dark.png")
    u.add_argument("--before", help="the same screen before the change")
    u.add_argument("--issue", type=int)
    c = sub.add_parser("check")
    c.add_argument("--base", default="origin/main")
    c.add_argument("--changed-files", help="the files the pull request changes, one per line")
    g = sub.add_parser("gather")
    g.add_argument("changelog")
    g.add_argument("folder")
    args = parser.parse_args()
    {"mark": mark, "upload": upload, "check": check, "gather": gather}[args.command](args)


if __name__ == "__main__":
    main()
