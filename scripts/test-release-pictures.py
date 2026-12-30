#!/usr/bin/env python3
"""Tests of release-pictures.py and of the pictures in the release list (release-list.sh). No network, nothing sent."""
import importlib.util
import json
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("release_pictures", SCRIPTS / "release-pictures.py")
tool = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tool)

try:
    from PIL import Image
except ImportError:
    Image = None


def address(n):
    return f"https://github.com/user-attachments/assets/{n:08d}-0000-4000-8000-000000000000"


def run(*args, cwd=None):
    return subprocess.run(
        [sys.executable, SCRIPTS / "release-pictures.py", *map(str, args)], cwd=cwd, capture_output=True, text=True
    )


VIEW = tool.block("The page “My day” & its widgets", (address(1), address(2)))
CHANGE = tool.block("The menu", (address(5), address(6)), (address(3), address(4)))
NOTES = f"""### Pages
- **Pages**: a first sentence
  on two lines.
{VIEW}
- **A second item.**

### Menus
- **The menu is shorter.**
{CHANGE}
- The last one.
"""


class Reading(unittest.TestCase):
    def test_pictures_leave_the_text_and_keep_their_place(self):
        text, pictures = tool.split_pictures(NOTES)
        self.assertEqual(
            text,
            "### Pages\n- **Pages**: a first sentence\n  on two lines.\n- **A second item.**\n\n"
            "### Menus\n- **The menu is shorter.**\n- The last one.",
        )
        self.assertEqual([p["item"] for p in pictures], [0, 2])
        self.assertEqual(pictures[0]["caption"], "The page “My day” & its widgets")
        self.assertNotIn("before", pictures[0])
        self.assertEqual(pictures[1]["before"], {"light": address(3), "dark": address(4)})
        self.assertEqual(pictures[1]["after"], {"light": address(5), "dark": address(6)})

    def test_notes_without_a_picture_do_not_change(self):
        notes = "### A\n- One.\n\n- Two.\n\nA paragraph.\n\n| a | b |\n| - | - |"
        self.assertEqual(tool.split_pictures(notes), (notes, []))

    def test_a_heading_after_a_picture_keeps_its_line(self):
        text, _ = tool.split_pictures(f"- One.\n{VIEW}\n### Next\n- Two.")
        self.assertEqual(text, "- One.\n\n### Next\n- Two.")

    def test_only_attachments_of_github_are_pictures(self):
        other = VIEW.replace("github.com", "example.test")
        self.assertEqual(tool.split_pictures(other)[1], [])


class Checking(unittest.TestCase):
    def said(self, files, notes=None):
        with tempfile.TemporaryDirectory() as folder:
            Path(folder, "changes").mkdir()
            if notes is not None:
                Path(folder, "changes/menu.md").write_text(notes, encoding="utf-8")
                files = [*files, "changes/menu.md"]
            Path(folder, "files.txt").write_text("\n".join(files), encoding="utf-8")
            done = run("check", "--changed-files", "files.txt", cwd=folder)
            self.assertEqual(done.returncode, 0, done.stderr)
            return done.stdout

    def test_it_warns_and_never_fails(self):
        screen = ["apps/web/src/components/Menu.tsx"]
        self.assertIn("changes/ has no file", self.said(screen))
        self.assertIn("no picture shows it: changes/menu.md", self.said(screen, "- The menu.\n"))
        self.assertIn("nothing is missing", self.said(screen, f"- The menu.\n{VIEW}"))
        self.assertIn("nothing is missing", self.said(screen, "- A.\n<!-- No picture: it is only faster -->\n"))
        self.assertIn("no picture shows it", self.said(screen, "- A.\n<!-- No picture: -->\n"))
        self.assertIn("nothing is missing", self.said(["crates/api/src/lib.rs", "apps/web/src/a.test.tsx"]))


class Gathering(unittest.TestCase):
    def gather(self, unreleased, **files):
        with tempfile.TemporaryDirectory() as folder:
            log, changes = Path(folder, "CHANGELOG.md"), Path(folder, "changes")
            changes.mkdir()
            Path(changes, "README.md").write_text("# Not a change\n", encoding="utf-8")
            log.write_text(f"# Changelog\n\n## Unreleased\n\n{unreleased}\n\n## 0.1.0 — 2026-01-01\n\n- Old.\n", "utf-8")
            for name, text in files.items():
                Path(changes, f"{name}.md").write_text(text, encoding="utf-8")
            done = run("gather", log, changes)
            return done, log.read_text(encoding="utf-8"), sorted(p.name for p in changes.iterdir())

    def test_the_same_headings_are_put_together(self):
        done, log, left = self.gather(
            "Nothing yet.",
            a=f"### Home\n- One.\n{VIEW}",
            b="### Vault\n- Two.\n<!-- No picture: only faster -->\n",
            c="### Home\n- Three.\n",
        )
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(left, ["README.md"])
        self.assertIn(f"## Unreleased\n\n### Home\n- One.\n{VIEW}\n- Three.\n\n### Vault\n- Two.\n\n## 0.1.0", log)
        self.assertNotIn("No picture", log)
        self.assertIn("changes/b.md: only faster", done.stdout)
        self.assertIn("changes/c.md: no picture", done.stdout)

    def test_what_is_there_already_stays(self):
        _, log, _ = self.gather("### Home\n- Zero.", a="### Home\n- One.\n")
        self.assertIn("## Unreleased\n\n### Home\n- Zero.\n- One.\n\n## 0.1.0", log)

    def test_nothing_to_gather_changes_nothing(self):
        _, log, _ = self.gather("Nothing yet.")
        self.assertIn("## Unreleased\n\nNothing yet.\n\n## 0.1.0", log)

    def test_a_heading_of_a_version_is_refused(self):
        done, log, left = self.gather("Nothing yet.", a="## 0.2.0\n- One.\n")
        self.assertNotEqual(done.returncode, 0)
        self.assertEqual(left, ["README.md", "a.md"])
        self.assertIn("Nothing yet.", log)


def png(width, height):
    return b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR" + struct.pack(">II", width, height) + b"\x08\x02\x00\x00\x00"


class Listing(unittest.TestCase):
    """release-list.sh, with the pictures in a folder instead of GitHub."""

    def entries(self, pictures, previous=None):
        with tempfile.TemporaryDirectory() as folder:
            for n, data in pictures.items():
                Path(folder, f"{address(n).rsplit('/', 1)[1]}.png").write_bytes(data)
            log = f"# Changelog\n\n## Unreleased\n\nNothing yet.\n\n## 0.2.0 — 2026-01-02\n\n{NOTES}\n"
            Path(folder, "CHANGELOG.md").write_text(log, encoding="utf-8")
            Path(folder, "bundle.tar.gz").write_bytes(b"x")
            args = ["v0.2.0", "--bundle", f"{folder}/bundle.tar.gz", "--repository", "a/b"]
            if previous:
                Path(folder, "previous.json").write_text(json.dumps(previous), encoding="utf-8")
                args += ["--previous", f"{folder}/previous.json"]
            env = {"PATH": "/usr/bin:/bin", "BRAGNAN_CHANGELOG": f"{folder}/CHANGELOG.md"}
            env["BRAGNAN_PICTURES_FROM"] = folder
            done = subprocess.run([SCRIPTS / "release-list.sh", *args], env=env, capture_output=True, text=True)
            self.assertEqual(done.returncode, 0, done.stderr)
            return json.loads(done.stdout), done.stderr

    def test_the_list_has_the_text_and_the_pictures_apart(self):
        found, _ = self.entries({n: png(1440, 900 + n) for n in range(1, 7)})
        release = found["releases"][0]
        self.assertNotIn("<picture>", release["notes"]["en"])
        self.assertEqual([p["item"] for p in release["pictures"]], [0, 2])
        light = release["pictures"][0]["after"]["light"]
        self.assertEqual((light["url"], light["width"], light["height"]), (address(1), 1440, 901))
        self.assertRegex(light["sha256"], r"^[0-9a-f]{64}$")
        self.assertEqual(release["pictures"][1]["before"]["dark"]["height"], 904)
        # They are not downloaded again for the next version.
        again, _ = self.entries({}, previous=found)
        self.assertEqual(again["releases"][0]["pictures"], release["pictures"])

    def test_a_picture_that_cannot_be_read_never_stops_a_version(self):
        found, said = self.entries({1: png(10, 10), 2: b"not a picture", **{n: png(10, 10) for n in range(3, 7)}})
        self.assertEqual([p["item"] for p in found["releases"][0]["pictures"]], [2])
        self.assertIn("::warning", said)


@unittest.skipIf(Image is None, "Pillow is not installed")
class Marking(unittest.TestCase):
    def marked(self, *args, size=(600, 400)):
        with tempfile.TemporaryDirectory() as folder:
            source, target = Path(folder, "in.png"), Path(folder, "out.png")
            image = Image.new("RGB", size, (240, 240, 240))
            for x in range(0, size[0], 4):
                image.paste((20, 20, 20), (x, 0, x + 2, size[1]))
            image.save(source)
            done = run("mark", source, target, *args)
            return done, image, Image.open(target).copy() if target.exists() else None

    def test_the_focus_stays_sharp_and_the_rest_is_blurred(self):
        done, before, after = self.marked("--focus", "200,100,200,100")
        self.assertEqual(done.returncode, 0, done.stderr)
        inside, outside = (250, 120, 350, 180), (20, 300, 120, 380)
        self.assertEqual(before.crop(inside).tobytes(), after.crop(inside).tobytes())
        low, high = after.crop(outside).convert("L").getextrema()
        self.assertLess(high - low, 60)

    def test_a_frame_goes_around_and_not_over(self):
        _, before, after = self.marked("--box", "200,100,200,100")
        place = (200, 100, 400, 200)
        self.assertEqual(before.crop(place).tobytes(), after.crop(place).tobytes())
        self.assertEqual(after.getpixel((300, 92)), tool.MARK)

    def test_the_arrow_comes_from_where_there_is_room(self):
        tip, tail = tool.arrow([10, 100, 50, 20], (600, 400), 1)
        self.assertTrue(60 < tip[0] < tail[0])
        _, before, after = self.marked("--arrow", "10,100,50,20")
        self.assertNotEqual(before.tobytes(), after.tobytes())

    def test_a_place_outside_is_refused(self):
        done, _, after = self.marked("--box", "700,10,20,20")
        self.assertNotEqual(done.returncode, 0)
        self.assertIsNone(after)

    def test_a_picture_can_be_cut(self):
        _, _, after = self.marked("--crop", "100,50,300,200")
        self.assertEqual(after.size, (300, 200))

    def test_two_screens_of_different_sizes_are_never_a_pair(self):
        with tempfile.TemporaryDirectory() as folder:
            for name, size in (("old", (600, 400)), ("new", (600, 300))):
                for theme in ("light", "dark"):
                    Image.new("RGB", size).save(Path(folder, f"{name}-{theme}.png"))
            # Refused before anything is sent.
            done = run("upload", "--caption", "The menu", "--before", "old", "--after", "new", "--issue", "0", cwd=folder)
            self.assertNotEqual(done.returncode, 0)
            self.assertIn("do not have the same size", done.stderr)


if __name__ == "__main__":
    unittest.main()
