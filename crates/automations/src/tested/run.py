"""Runs the tests written with a program, beside it, and says how they ended."""

import json
import os
import sys
import unittest

sys.path.insert(0, os.path.abspath("in"))


def name_of(test):
    return test.shortDescription() if isinstance(test, unittest.FunctionTestCase) else str(test)


class Told(unittest.TextTestResult):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self.wrong = []

    def addSubTest(self, test, subtest, err):
        super().addSubTest(test, subtest, err)
        if err is not None:
            self.wrong.append(str(subtest))

    def addFailure(self, test, err):
        super().addFailure(test, err)
        self.wrong.append(name_of(test))

    def addError(self, test, err):
        super().addError(test, err)
        self.wrong.append(name_of(test))


def plain(module):
    """Tests written as functions, without a class around them."""
    for name, what in vars(module).items():
        if name.startswith("test") and callable(what) and not isinstance(what, type):
            yield unittest.FunctionTestCase(what, description=name)


suite = unittest.defaultTestLoader.loadTestsFromName("program_test")
if "program_test" in sys.modules:
    suite.addTests(plain(sys.modules["program_test"]))
result = unittest.TextTestRunner(resultclass=Told, stream=sys.stderr, verbosity=1).run(suite)
os.makedirs("out", exist_ok=True)
with open("out/tests.json", "w", encoding="utf-8") as f:
    json.dump({"ran": result.testsRun, "failed": result.wrong[:20]}, f)
