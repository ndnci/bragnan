"""Bragnan, while the tests of a program run: nothing answers, a test gives its own answers."""


class Refused(Exception):
    """Bragnan did not do it: the message says why."""


def use(tool, **args):
    raise RuntimeError(f"no test answers for {tool}: put mock.patch('bragnan.use', return_value=...) around the call")
