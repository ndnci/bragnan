#!/usr/bin/env python3
"""Replace the screenshots section of a pull request description.

    pr-body.py REPO NUMBER SECTION.md

The section is delimited by `<!-- screenshots:start -->` and
`<!-- screenshots:end -->`; the rest of the description, written by the author,
is kept as it is. Needs the GitHub CLI with a token allowed to edit the PR.
"""
import subprocess
import sys
import tempfile

START, END = "<!-- screenshots:start -->", "<!-- screenshots:end -->"


def main():
    repo, number, section_path = sys.argv[1:4]
    number = str(int(number))
    section = open(section_path).read().strip()
    body = subprocess.run(
        ["gh", "pr", "view", number, "--repo", repo, "--json", "body", "--jq", ".body"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout.rstrip("\n")
    if START in body and END in body:
        head, rest = body.split(START, 1)
        tail = rest.split(END, 1)[1]
        new = head + section + tail
    else:
        new = (body + "\n\n" if body.strip() else "") + section
    if new == body:
        return
    with tempfile.NamedTemporaryFile("w", suffix=".md", delete=False) as out:
        out.write(new + "\n")
    subprocess.run(["gh", "pr", "edit", number, "--repo", repo, "--body-file", out.name], check=True)


if __name__ == "__main__":
    main()
