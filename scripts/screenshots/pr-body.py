#!/usr/bin/env python3
"""Replace the screenshots section of a pull request description, with its images.

    pr-body.py REPO NUMBER SECTION.md PREVIEW_DIR

The section is delimited by `<!-- screenshots:start -->` and
`<!-- screenshots:end -->`; the rest of the description, written by the author,
is kept as it is. Images are referred to in the section by paths relative to
PREVIEW_DIR (`![alt](./after/name.png)`): `gh pr edit --attach` uploads them to
the pull request as attachments and rewrites each path to the uploaded address,
at most 50 files at a time (ADR-0058). The images are then shown at a fixed width.

GH_TOKEN edits the description. GitHub accepts uploads only from a user's token,
never from an app installation such as the workflow's own token: UPLOAD_TOKEN is
the token of the account that uploads. Without it, or when an upload fails, the
section names what was not shown and why.
"""
import os
import re
import subprocess
import sys
import tempfile

START, END = "<!-- screenshots:start -->", "<!-- screenshots:end -->"
BATCH = 50  # the most files `gh --attach` takes in one command
LOCAL = re.compile(r"!\[([^\]]*)\]\(\./((?:after|before|diff)/[a-z0-9-]+\.png)\)")
UPLOADED = re.compile(r"!\[([^\]]*)\]\((https://github\.com/user-attachments/assets/[0-9a-f-]+)\)")
WIDTH = 260


def gh(args, token=None, cwd=None, check=True):
    env = dict(os.environ)
    if token:
        env["GH_TOKEN"] = token
    return subprocess.run(["gh", *args], env=env, cwd=cwd, check=check, capture_output=True, text=True)


def read_body(repo, number):
    return gh(["pr", "view", number, "--repo", repo, "--json", "body", "--jq", ".body"]).stdout.rstrip("\n")


def edit(repo, number, body, attach=(), token=None, cwd=None):
    """Set the description, uploading `attach` (paths relative to `cwd`). Returns gh's error, if any."""
    with tempfile.NamedTemporaryFile("w", suffix=".md", delete=False) as out:
        out.write(body + "\n")
    args = ["pr", "edit", number, "--repo", repo, "--body-file", out.name]
    for path in attach:
        args += ["--attach", f"./{path}"]
    result = gh(args, token=token, cwd=cwd, check=False)
    os.unlink(out.name)
    if result.returncode != 0:
        lines = [line.strip() for line in (result.stderr or result.stdout).splitlines() if line.strip()]
        return lines[0] if lines else "gh failed"
    return None


def with_section(body, section):
    if START in body and END in body:
        head, rest = body.split(START, 1)
        return head + section + rest.split(END, 1)[1]
    return (body + "\n\n" if body.strip() else "") + section


def section_of(body):
    if START in body and END in body:
        return START + body.split(START, 1)[1].split(END, 1)[0] + END
    return None


def finish(section, problem):
    """Show uploaded images at a fixed width, and name those that could not be uploaded."""

    def sized(match):
        url = match.group(2)
        return f'<a href="{url}"><img src="{url}" alt="{match.group(1)}" width="{WIDTH}"></a>'

    section = UPLOADED.sub(sized, section)
    missing = len(LOCAL.findall(section))
    section = LOCAL.sub("—", section)
    if missing:
        note = f"**{missing} image{'s' if missing != 1 else ''} not shown:** {problem}"
        section = section.replace(END, f"\n{note}\n{END}")
    return section


def main():
    repo, number, section_path, preview = sys.argv[1:5]
    number = str(int(number))
    section = open(section_path).read().strip()
    body = read_body(repo, number)
    files = list(dict.fromkeys(m.group(2) for m in LOCAL.finditer(section)))
    for path in files:
        if not os.path.isfile(os.path.join(preview, path)):
            sys.exit(f"{path} is referred to but not in {preview}")

    token = os.environ.get("UPLOAD_TOKEN", "").strip()
    problem = None
    if files and not token:
        problem = "the `SCREENSHOTS_UPLOAD_TOKEN` secret is not set (ADR-0058)."
    actual, wanted = body, with_section(body, section)
    for start in range(0, len(files) if token else 0, BATCH):
        error = edit(repo, number, wanted, files[start : start + BATCH], token=token, cwd=preview)
        after = read_body(repo, number)
        # gh writes the description with what it uploaded, even when some files failed; when it
        # wrote nothing, the section still to show is the one it was given.
        if after != actual:
            actual = wanted = after
        if error:
            problem = f"the upload failed (`{error}`); check `SCREENSHOTS_UPLOAD_TOKEN` (ADR-0058)."
            print(f"upload failed: {error}", file=sys.stderr)
            break

    final = with_section(actual, finish(section_of(wanted), problem or "the upload did not finish."))
    if final != body:
        error = edit(repo, number, final)
        if error:
            sys.exit(f"could not edit the description: {error}")
    if problem:
        print(f"::warning::Screenshots: {problem}")


if __name__ == "__main__":
    main()
