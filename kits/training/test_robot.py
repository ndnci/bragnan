"""Tests of robot.py, short: `python -m unittest discover -s kits/training`, with the packages of the
`simulation` kit. The easiest robot learns in seconds."""

import json
import os
import subprocess
import sys
import tempfile
import unittest

SCRIPT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "robot.py")


class Home(tempfile.TemporaryDirectory):
    """The home of one robot."""

    def path(self, name):
        return os.path.join(self.name, name)

    def ask(self, word):
        done = subprocess.run([sys.executable, SCRIPT, word], cwd=self.name, capture_output=True, text=True)
        assert done.returncode == 0, done.stderr
        return json.loads(done.stdout.strip().splitlines()[-1])

    def read(self, name):
        with open(self.path(name), encoding="utf-8") as f:
            return json.load(f)

    def give(self, **job):
        with open(self.path("job.json"), "w", encoding="utf-8") as f:
            json.dump({"task": "balance", "name": "Pole", "seconds": 12, "varied": True, **job}, f)


class Robots(unittest.TestCase):
    def test_a_pole_is_kept_upright(self):
        home = Home()
        with home:
            home.give()
            first = home.ask("step")
            self.assertFalse(first["done"])
            self.assertGreater(len(first["curve"]), 2)
            last = home.ask("step")
            self.assertTrue(last["done"])
            self.assertEqual(last["part"], last["parts"])
            report = home.read("report.json")
            self.assertEqual((report["score"], report["better"]), ("seconds", "yes"))
            self.assertLess(report["nothing"]["seconds"], 2)
            self.assertGreater(report["trained"]["seconds"], 10)

            # The scene is what an answer plays back: bodies, one place for each frame.
            scene = home.read("episode.scene.json")
            moving = [b for b in scene["bodies"] if "path" in b]
            self.assertTrue(moving)
            self.assertEqual({len(p) for b in moving for p in b["path"]}, {7})
            self.assertLessEqual(len(moving[0]["path"]), 25 * 12 + 1)
            policy = home.read("policy.json")
            self.assertEqual(len(policy["weights"][0]), len(policy["mean"]))
            # Asked again, it does nothing more.
            self.assertTrue(home.ask("step")["done"])

    def test_it_goes_on_with_fewer_processors_until_there_is_one(self):
        home = Home()
        with home:
            home.give()
            for _ in range(4):
                answer = home.ask("skip")
            self.assertEqual(answer, {"refused": "too_slow"})

    def test_an_unknown_task_is_refused(self):
        home = Home()
        with home:
            home.give(task="fly")
            self.assertEqual(home.ask("step"), {"refused": "unknown_task"})


if __name__ == "__main__":
    unittest.main()
