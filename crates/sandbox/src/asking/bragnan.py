"""Bragnan, for the program of an automation: bragnan.use("find_rows", table="Books") gives what it found.

What may be used was written with this version of the program and approved by its person. Anything else is refused.
"""

import json
import os
import threading
import time

_HERE = os.path.dirname(os.path.abspath(__file__))
_ONE = threading.Lock()
_asked = 0


class Refused(Exception):
    """Bragnan did not do it: the message says why."""


def use(tool, **args):
    global _asked
    # One at a time, in the order they were asked.
    with _ONE:
        _asked += 1
        asked = os.path.join(_HERE, "out", f"ask-{_asked}.json")
        with open(asked + ".part", "w", encoding="utf-8") as f:
            json.dump({"tool": tool, "args": args}, f, default=str)
        os.replace(asked + ".part", asked)
        answer = os.path.join(_HERE, "in", f"answer-{_asked}")
        while not os.path.exists(answer + ".ready"):
            time.sleep(0.02)
        with open(answer + ".json", encoding="utf-8") as f:
            said = json.load(f)
    if "error" in said:
        raise Refused(said["error"])
    return said["result"]
