#!/usr/bin/env python3
# cspell:ignore calt ccmp locl tnum pnum opsz wght cmap glyf fvar
"""Writes the files of the Inter font that Bragnan serves (packages/client/fonts) and puts in the phone
app (apps/mobile/assets/fonts), from the package `inter-ui` of npm, at the version below.

The zero is slashed in the files themselves: it is so everywhere, in a page, a picture, on paper and on
the phone, without asking for it in each style. The browser takes only the files of the letters it shows.

Needs fontTools and brotli:

    python3 -m venv /tmp/fonts && /tmp/fonts/bin/pip install fonttools==4.69.1 brotli==1.2.1
    /tmp/fonts/bin/python scripts/inter-font.py && pnpm prettier --write packages/client/fonts/inter.css
"""

import base64
import copy
import hashlib
import io
import pathlib
import tarfile
import urllib.request

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

VERSION = "4.1.1"
PACKAGE = f"https://registry.npmjs.org/inter-ui/-/inter-ui-{VERSION}.tgz"
SHA512 = "451h0J29HyOmA+JXgSi/6M12tL7ZCZ8arYKZUXiOXTJpJbAKqJvFh3k5SiV3x7tKe0C0KyrKUUiQIvvZ2PQDcA=="

HOME = pathlib.Path(__file__).resolve().parent.parent
WEB = HOME / "packages/client/fonts"
PHONE = HOME / "apps/mobile/assets/fonts"

# The letters of each file, and what `unicode-range` says of them. The digits are in the first one, which
# every page takes: they are Inter's in Chinese, Arabic or Hindi too.
PARTS = {
    "latin": "U+0000-00FF, U+0131, U+0152-0153, U+02BB-02BC, U+02C6, U+02DA, U+02DC, U+0304, U+0308, U+0329, "
    "U+2000-206F, U+20AC, U+2122, U+2190-2193, U+2212, U+2215, U+FEFF, U+FFFD",
    "latin-ext": "U+0100-0130, U+0132-0151, U+0154-02BA, U+02BD-02C5, U+02C7-02CC, U+02CE-02D7, U+02DD-02FF, "
    "U+1D00-1DBF, U+1E00-1E9F, U+1EF2-1EFF, U+20A0-20AB, U+20AD-20C0, U+2113, U+2C60-2C7F, U+A720-A7FF",
    "cyrillic": "U+0301, U+0400-045F, U+0490-0491, U+04B0-04B1, U+2116",
}
FEATURES = ["calt", "case", "ccmp", "locl", "kern", "mark", "mkmk", "tnum", "pnum"]
# What the app writes in, by the name React Native gives a weight.
WEIGHTS = {"Regular": 400, "Medium": 500, "SemiBold": 600, "Bold": 700}


def fetched() -> bytes:
    with urllib.request.urlopen(PACKAGE) as answer:
        package = answer.read()
    if base64.b64encode(hashlib.sha512(package).digest()).decode() != SHA512:
        raise SystemExit("inter-ui is not the expected file")
    return package


def slashed(font: TTFont) -> None:
    """The plain zeros become the slashed ones, alone and in columns of figures."""
    glyphs, metrics = font["glyf"], font["hmtx"]
    variations = font["gvar"].variations if "gvar" in font else None
    for plain in ("zero", "zero.tf"):
        glyphs[plain] = copy.deepcopy(glyphs[f"{plain}.slash"])
        metrics[plain] = metrics[f"{plain}.slash"]
        if variations is not None:
            variations[plain] = copy.deepcopy(variations[f"{plain}.slash"])


def cut(font: TTFont, letters: str) -> TTFont:
    options = subset.Options(layout_features=FEATURES, name_IDs=["*"], notdef_outline=True, hinting=False)
    tool = subset.Subsetter(options)
    tool.populate(unicodes=subset.parse_unicodes(letters.replace("U+", "")))
    tool.subset(font)
    return font


def main() -> None:
    package = tarfile.open(fileobj=io.BytesIO(fetched()))
    source = package.extractfile("package/variable/InterVariable.woff2").read()
    licence = package.extractfile("package/LICENSE.txt").read()

    def variable() -> TTFont:
        font = TTFont(io.BytesIO(source))
        # Tables that only a change of size or of slant would read are gone with their axis.
        font = instancer.instantiateVariableFont(font, {"opsz": 14, "wght": (400, 700)})
        slashed(font)
        # The widths of each weight are with the shapes too: one place says them, the changed zeros included.
        if "HVAR" in font:
            del font["HVAR"]
        whole = io.BytesIO()
        font.save(whole)
        return TTFont(io.BytesIO(whole.getvalue()))

    for folder in (WEB, PHONE):
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "LICENSE.txt").write_bytes(licence)

    css = [f"/* Written by scripts/inter-font.py: Inter {VERSION}, its zero slashed. SIL Open Font License 1.1. */"]
    for part, letters in PARTS.items():
        font = cut(variable(), letters)
        font.flavor = "woff2"
        font.save(WEB / f"inter-{part}.woff2")
        css.append(
            "@font-face {\n"
            '  font-family: "Inter";\n'
            "  font-style: normal;\n"
            "  font-weight: 400 700;\n"
            "  font-display: swap;\n"
            f'  src: url("./inter-{part}.woff2") format("woff2");\n'
            "  unicode-range: " + letters.lower().replace("u+", "U+") + ";\n"
            "}"
        )
    (WEB / "inter.css").write_text("\n".join(css) + "\n")

    for name, weight in WEIGHTS.items():
        font = instancer.instantiateVariableFont(variable(), {"wght": weight})
        cut(font, ", ".join(PARTS.values()))
        for record in font["name"].names:
            if record.nameID in (1, 16):
                record.string = f"Inter {name}"
            elif record.nameID in (2, 17):
                record.string = "Regular"
            elif record.nameID == 4:
                record.string = f"Inter {name}"
            elif record.nameID == 6:
                record.string = f"Inter-{name}"
        font.flavor = None
        font.save(PHONE / f"Inter-{name}.ttf")

    for folder in (WEB, PHONE):
        for file in sorted(folder.iterdir()):
            print(f"{file.stat().st_size:>8} {file.relative_to(HOME)}")


if __name__ == "__main__":
    main()
