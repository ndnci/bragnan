#!/usr/bin/python3
"""The driver of a workshop (ADR-0090): runs commands and installs software in a person's home.

Reads JSON-RPC requests on standard input, one per line, and answers on standard output. The
sandbox controller starts it; nothing it runs can read or write these two streams. It runs as the
same unprivileged user as the commands, so it protects nothing by itself: the container does.
"""

import base64
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time

HOME = "/home/workshop"
PYTHON = f"{HOME}/.python"
NPM = f"{HOME}/.npm-global"
CONDA = f"{HOME}/.conda"
CACHE = f"{HOME}/.cache"
# Each output stream is kept from its start and its end: an error is most often at the end.
HEAD = 16 * 1024
TAIL = 48 * 1024
MAX_SECONDS = 290
MAX_CHUNK = 2 * 1024 * 1024
MAX_LIST = 500

VERSION = r"(==|>=|<=|~=|!=|<|>)[A-Za-z0-9.*+!_-]+"
NAMES = {
    "python": re.compile(rf"[A-Za-z0-9][A-Za-z0-9._-]*(\[[A-Za-z0-9,._-]+\])?({VERSION}(,{VERSION})*)?"),
    "node": re.compile(r"(@[a-z0-9~-][a-z0-9._~-]*/)?[a-z0-9~][a-z0-9._~-]*(@[A-Za-z0-9.^~<>=*-]+)?"),
    "system": re.compile(r"[a-z0-9_][a-z0-9_.-]*((=|==|>=|<=|<|>)[A-Za-z0-9.*_-]+)?"),
}


class Refused(Exception):
    """A request that cannot be done, with a message for the assistant."""


def environment():
    env = {
        "HOME": HOME,
        "USER": "workshop",
        "LANG": "C.UTF-8",
        "TERM": "dumb",
        # The person's own tools first; those of conda-forge after the image's.
        "PATH": f"{PYTHON}/bin:{NPM}/bin:{HOME}/bin:{HOME}/.local/bin:/usr/local/bin:/usr/bin:/bin:{CONDA}/bin",
        "VIRTUAL_ENV": PYTHON,
        "NPM_CONFIG_PREFIX": NPM,
        "NPM_CONFIG_CACHE": f"{CACHE}/npm",
        "NPM_CONFIG_UPDATE_NOTIFIER": "false",
        "NPM_CONFIG_FUND": "false",
        "NPM_CONFIG_AUDIT": "false",
        "MAMBA_ROOT_PREFIX": f"{HOME}/.mamba",
        "UV_CACHE_DIR": f"{CACHE}/uv",
        "UV_PYTHON_DOWNLOADS": "never",
        "UV_LINK_MODE": "copy",
        "TMPDIR": f"{CACHE}/tmp",
    }
    # The way out, when the controller gave one.
    env.update({k: v for k, v in os.environ.items() if "proxy" in k.lower()})
    return env


def kept(stream):
    """What is kept of an output stream, and whether some was left out."""
    size = stream.seek(0, os.SEEK_END)
    stream.seek(0)
    if size <= HEAD + TAIL:
        return stream.read().decode("utf-8", "replace"), False
    head = stream.read(HEAD).decode("utf-8", "replace")
    stream.seek(size - TAIL)
    tail = stream.read().decode("utf-8", "replace")
    return f"{head}\n[… {size - HEAD - TAIL} bytes left out …]\n{tail}", True


def execute(command, cwd, seconds):
    """Runs a command to its end or its time limit, then ends every process it left."""
    os.makedirs(f"{CACHE}/tmp", exist_ok=True)
    started = time.monotonic()
    with tempfile.TemporaryFile(dir=f"{CACHE}/tmp") as out, tempfile.TemporaryFile(dir=f"{CACHE}/tmp") as err:
        try:
            p = subprocess.Popen(
                command,
                cwd=cwd,
                env=environment(),
                stdin=subprocess.DEVNULL,
                stdout=out,
                stderr=err,
                start_new_session=True,
            )
        except OSError as e:
            raise Refused(f"The command could not be started: {e.strerror}.") from e
        timed_out = False
        try:
            p.wait(seconds)
        except subprocess.TimeoutExpired:
            timed_out = True
        try:
            os.killpg(p.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        code = p.wait()
        stdout, cut_out = kept(out)
        stderr, cut_err = kept(err)
    return {
        "exit_code": None if timed_out else code,
        "timed_out": timed_out,
        "stdout": stdout,
        "stderr": stderr,
        "truncated": cut_out or cut_err,
        "duration_ms": int((time.monotonic() - started) * 1000),
    }


def inside(path):
    """A path of the home, given relative to it."""
    if not isinstance(path, str) or "\0" in path:
        raise Refused("The path is not valid.")
    full = os.path.realpath(os.path.join(HOME, path))
    if full != HOME and not full.startswith(HOME + "/"):
        raise Refused("The path is outside the workshop.")
    return full


def limit(params):
    return max(1, min(int(params.get("timeout_secs") or 60), MAX_SECONDS))


def run(params):
    command = params.get("command")
    if not isinstance(command, str) or not command.strip():
        raise Refused("The command is empty.")
    cwd = inside(params.get("cwd") or ".")
    if not os.path.isdir(cwd):
        raise Refused("This folder does not exist in the workshop.")
    return execute(["bash", "-c", command], cwd, limit(params))


def packages(params):
    source = params.get("source")
    names = params.get("packages")
    if source not in NAMES:
        raise Refused("The source is python, node or system.")
    if not isinstance(names, list) or not 1 <= len(names) <= 50:
        raise Refused("Name 1 to 50 packages.")
    for name in names:
        if not isinstance(name, str) or len(name) > 200 or not NAMES[source].fullmatch(name):
            raise Refused(f"{str(name)[:80]!r} is not the name of a package.")
    return source, names


def install(params):
    source, names = packages(params)
    if source == "python":
        if not os.path.exists(f"{PYTHON}/bin/python"):
            made = execute(["uv", "venv", "--quiet", PYTHON], HOME, 60)
            if made["exit_code"] != 0:
                return made
        command = ["uv", "pip", "install", "--python", f"{PYTHON}/bin/python", *names]
    elif source == "node":
        command = ["npm", "install", "--global", *names]
    else:
        verb = "install" if os.path.isdir(f"{CONDA}/conda-meta") else "create"
        command = ["micromamba", verb, "--yes", "--prefix", CONDA, "--override-channels"]
        command += ["--channel", "conda-forge", *names]
    done = execute(command, HOME, limit({"timeout_secs": params.get("timeout_secs") or MAX_SECONDS}))
    # Downloads are not kept: they would count in the person's space. Those of an installation that
    # ran out of time are, for the next attempt to go on from there.
    if not done["timed_out"]:
        for path in (CACHE, f"{HOME}/.mamba/pkgs"):
            shutil.rmtree(path, ignore_errors=True)
    return done


def uninstall(params):
    source, names = packages(params)
    command = {
        "python": ["uv", "pip", "uninstall", "--python", f"{PYTHON}/bin/python"],
        "node": ["npm", "uninstall", "--global"],
        "system": ["micromamba", "remove", "--yes", "--offline", "--prefix", CONDA],
    }[source]
    return execute([*command, *names], HOME, MAX_SECONDS)


def entries(params):
    folder = inside(params.get("path") or ".")
    if not os.path.isdir(folder):
        raise Refused("This folder does not exist in the workshop.")
    found = []
    with os.scandir(folder) as scan:
        for e in sorted(scan, key=lambda e: e.name):
            # What installations write is not the person's work.
            if folder == HOME and e.name.startswith("."):
                continue
            s = e.stat(follow_symlinks=False)
            directory = e.is_dir(follow_symlinks=False)
            found.append(
                {
                    "name": e.name,
                    "directory": directory,
                    "size": None if directory else s.st_size,
                    "modified": int(s.st_mtime),
                }
            )
            if len(found) > MAX_LIST:
                break
    return {"entries": found[:MAX_LIST], "more": len(found) > MAX_LIST}


def read(params):
    path = inside(params.get("path"))
    if not os.path.isfile(path):
        raise Refused("This file does not exist in the workshop.")
    with open(path, "rb") as f:
        f.seek(max(0, int(params.get("offset") or 0)))
        data = f.read(MAX_CHUNK)
        return {"size": os.fstat(f.fileno()).st_size, "content_base64": base64.b64encode(data).decode()}


def write(params):
    path = inside(params.get("path"))
    if path == HOME or os.path.isdir(path):
        raise Refused("This is a folder.")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "ab" if params.get("append") else "wb") as f:
        f.write(base64.b64decode(params.get("content_base64") or "", validate=True))
        return {"size": f.tell()}


METHODS = {
    "run": run,
    "install": install,
    "uninstall": uninstall,
    "list": entries,
    "read": read,
    "write": write,
    "ping": lambda _: {},
}


def answer(line):
    request = json.loads(line)
    reply = {"jsonrpc": "2.0", "id": request.get("id")}
    try:
        method = METHODS.get(request.get("method"))
        if method is None:
            raise Refused("No such method.")
        reply["result"] = method(request.get("params") or {})
    except Refused as e:
        reply["error"] = {"code": -32000, "message": str(e)}
    except OSError as e:
        reply["error"] = {"code": -32001, "message": f"The workshop could not do it: {e.strerror}."}
    except (TypeError, ValueError):
        reply["error"] = {"code": -32602, "message": "The request is not valid."}
    return reply


def main():
    # Nothing a command starts gets these two: they are closed when it starts.
    requests = os.fdopen(os.dup(0), "r", encoding="utf-8")
    answers = os.fdopen(os.dup(1), "w", encoding="utf-8")
    nothing = os.open(os.devnull, os.O_RDWR)
    os.dup2(nothing, 0)
    os.dup2(nothing, 1)
    for line in requests:
        if line.strip():
            answers.write(json.dumps(answer(line)) + "\n")
            answers.flush()


if __name__ == "__main__":
    sys.exit(main())
