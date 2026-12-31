#!/usr/bin/python3
"""The driver of a workshop (ADR-0090): runs commands and installs software in a person's home.

Reads JSON-RPC requests on standard input, one per line, and answers on standard output. The
sandbox controller starts it; nothing it runs can read or write these two streams. It runs as the
same unprivileged user as the commands, so it protects nothing by itself: the container does.
"""

import base64
import concurrent.futures
import glob
import json
import os
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

# Where the software is. A program of an automation (ADR-0234) has a home of its own beside it, and
# only reads this one.
SOFTWARE = "/home/workshop"
HOME = os.environ.get("BRAGNAN_OWN_HOME") or SOFTWARE
PYTHON = f"{SOFTWARE}/.python"
NPM = f"{SOFTWARE}/.npm-global"
CONDA = f"{SOFTWARE}/.conda"
CACHE = f"{HOME}/.cache"
# Each output stream is kept from its start and its end: an error is most often at the end.
HEAD = 16 * 1024
TAIL = 48 * 1024
MAX_SECONDS = 290
# A program started without waiting for its end, and the longest one request waits for it.
MAX_PROGRAM_SECONDS = 1800
MAX_WAIT_SECONDS = 60
MAX_CHUNK = 2 * 1024 * 1024
MAX_LIST = 500
# The science kits of the instance (ADR-0100): one folder each, read-only in a workshop.
KITS = "/opt/kits"
KIT_DIR = re.compile(r"[a-z][a-z0-9]{0,30}-[0-9][0-9a-z.]{0,30}")
KIT_SECONDS = 3600
MAX_ROWS = 200
MAX_AT_ONCE = 16
PLACE = re.compile(r"\{([A-Za-z_][A-Za-z0-9_]{0,40})\}")
RESULT = re.compile(r"^RESULT ([A-Za-z][A-Za-z0-9_.-]{0,40})=(.{0,200})$")

VERSION = r"(==|>=|<=|~=|!=|<|>)[A-Za-z0-9.*+!_-]+"
NAMES = {
    "python": re.compile(rf"[A-Za-z0-9][A-Za-z0-9._-]*(\[[A-Za-z0-9,._-]+\])?({VERSION}(,{VERSION})*)?"),
    "node": re.compile(r"(@[a-z0-9~-][a-z0-9._~-]*/)?[a-z0-9~][a-z0-9._~-]*(@[A-Za-z0-9.^~<>=*-]+)?"),
    "system": re.compile(r"[a-z0-9_][a-z0-9_.-]*((=|==|>=|<=|<|>)[A-Za-z0-9.*_-]+)?"),
}


class Refused(Exception):
    """A request that cannot be done, with a message for the assistant."""


def kits():
    """The kits this workshop was opened with, as the controller named them: folder and settings."""
    found = []
    for folder in os.environ.get("BRAGNAN_KITS", "").split(":"):
        if not KIT_DIR.fullmatch(folder):
            continue
        try:
            with open(f"{KITS}/{folder}/kit.json", encoding="utf-8") as f:
                kit = json.load(f)
        except (OSError, ValueError):
            continue
        found.append((folder, kit))
    return found


# What activating a kit may not set: they belong to the workshop, or would change every program.
KEPT = {"PATH", "HOME", "USER", "SHELL", "PWD", "TMPDIR", "VIRTUAL_ENV", "PYTHONPATH", "PYTHONHOME"}


def kit_environment():
    """What the kits add: their programs on the path, where each one is, and the variables that
    activating their environment sets, all inside their own folder."""
    paths, env = [], {}
    for folder, kit in kits():
        root = f"{KITS}/{folder}/"
        prefix = f"{root}env"
        mine = lambda value, root=root: all(  # noqa: E731
            part.startswith(root) and ".." not in part for part in value.split(":") if part
        )
        paths += [p for p in (kit.get("paths") or [f"{prefix}/bin"]) if isinstance(p, str) and mine(p)]
        env[f"KIT_{folder.split('-')[0].upper()}"] = prefix
        for name, value in (kit.get("activated") or {}).items():
            if (
                isinstance(value, str)
                and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]{0,60}", name)
                and name not in KEPT
                and not name.startswith(("LD_", "CONDA", "MAMBA"))
                and mine(value)
            ):
                env[name] = value
    return paths, env


def activated(prefix, env):
    """What activating an environment changes: its own folders on the path, and variables."""

    def variables(command):
        # Read whole: the output of a command run for people is cut, and a variable with it.
        try:
            done = subprocess.run(command, cwd=KITS, env=env, capture_output=True, timeout=120, check=False)
        except (OSError, subprocess.TimeoutExpired):
            return {}
        if done.returncode != 0:
            return {}
        items = done.stdout.decode("utf-8", "replace").split("\0")
        return dict(item.split("=", 1) for item in items if "=" in item)

    before = variables(["env", "-0"])
    after = variables(["micromamba", "run", "--prefix", prefix, "env", "-0"])
    paths = [p for p in after.get("PATH", "").split(":") if p.startswith(prefix + "/")]
    changed = {
        k: v for k, v in after.items() if before.get(k) != v and prefix in v and k != "PATH" and len(v) < 2000
    }
    return list(dict.fromkeys(paths or [f"{prefix}/bin"]))[:20], dict(list(changed.items())[:50])


def environment():
    kit_paths, kit_env = kit_environment()
    env = {
        "HOME": HOME,
        "USER": "workshop",
        "LANG": "C.UTF-8",
        "TERM": "dumb",
        # The person's own tools first, then the kits of the instance; those of conda-forge after
        # the image's.
        "PATH": ":".join(
            [f"{PYTHON}/bin", f"{NPM}/bin", f"{SOFTWARE}/bin", f"{SOFTWARE}/.local/bin", *kit_paths]
            + ["/usr/local/bin", "/usr/bin", "/bin", f"{CONDA}/bin"]
        ),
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
    env.update(kit_env)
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


def follow(p, out, seconds):
    """Waits for a program, and says on the way what it writes: the controller shows it to whoever waits."""
    ends = time.monotonic() + seconds
    read = 0
    while True:
        left = ends - time.monotonic()
        try:
            p.wait(min(1, max(left, 0)))
            ended = True
        except subprocess.TimeoutExpired:
            ended = False
        # Where the program writes in the file is its own: reading does not move it.
        while piece := os.pread(out.fileno(), 65536, read):
            read += len(piece)
            os.write(2, piece)
        if ended:
            return
        if left <= 0:
            raise subprocess.TimeoutExpired(p.args, seconds)


def execute(command, cwd, seconds, env=None, scratch=None, aloud=False):
    """Runs a command to its end or its time limit, then ends every process it left."""
    scratch = scratch or f"{CACHE}/tmp"
    os.makedirs(scratch, exist_ok=True)
    started = time.monotonic()
    with tempfile.TemporaryFile(dir=scratch) as out, tempfile.TemporaryFile(dir=scratch) as err:
        try:
            p = subprocess.Popen(
                command,
                cwd=cwd,
                env=env or environment(),
                stdin=subprocess.DEVNULL,
                stdout=out,
                stderr=err,
                start_new_session=True,
            )
        except OSError as e:
            raise Refused(f"The command could not be started: {e.strerror}.") from e
        timed_out = False
        try:
            if aloud:
                follow(p, out, seconds)
            else:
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


class Program:
    """The one program started without waiting for its end: an automation's, in a home of its own."""

    thread = None
    result = None


def start(params):
    """Starts a program and answers at once: `state` says how it goes."""
    command = params.get("command")
    if HOME == SOFTWARE:
        raise Refused("Only the program of an automation runs this way.")
    if not isinstance(command, list) or not command or not all(isinstance(c, str) for c in command):
        raise Refused("The command is empty.")
    if Program.thread is not None and Program.thread.is_alive():
        raise Refused("A program already runs.")
    cwd = inside(params.get("cwd") or ".")
    seconds = max(1, min(int(params.get("timeout_secs") or 60), MAX_PROGRAM_SECONDS))
    # Node.js looks for packages from the folder of the program up: those of the workshop are there.
    modules = f"{HOME}/node_modules"
    if os.path.isdir(f"{NPM}/lib/node_modules") and not os.path.lexists(modules):
        os.symlink(f"{NPM}/lib/node_modules", modules)
    Program.result = None

    def work():
        try:
            Program.result = execute(command, cwd, seconds)
        except (Refused, OSError) as e:
            Program.result = {"exit_code": None, "timed_out": False, "stdout": "", "stderr": str(e), "truncated": False}

    Program.thread = threading.Thread(target=work, daemon=True)
    Program.thread.start()
    return {"running": True}


def state(params):
    """How the program goes, after waiting a little for its end."""
    if Program.thread is None:
        raise Refused("No program was started.")
    Program.thread.join(max(0, min(int(params.get("wait_secs") or 0), MAX_WAIT_SECONDS)))
    if Program.thread.is_alive():
        return {"running": True}
    return {"running": False, **(Program.result or {})}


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


def writable():
    if HOME != SOFTWARE:
        raise Refused("The software of the workshop is only read here.")


def install(params):
    writable()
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
    writable()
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


def batch(params):
    """The same command for each row of values, a few at a time: a sweep of parameters.

    Each value is put in the command where its name is in braces, quoted for the shell. Lines that
    a run prints as `RESULT name=value` become columns of its row.
    """
    command = params.get("command")
    rows = params.get("rows")
    if not isinstance(command, str) or not command.strip():
        raise Refused("The command is empty.")
    if not isinstance(rows, list) or not 1 <= len(rows) <= MAX_ROWS:
        raise Refused(f"Give 1 to {MAX_ROWS} rows of values.")
    commands = []
    for row in rows:
        if not isinstance(row, dict) or not row:
            raise Refused("Each row is an object of values.")
        for name, value in row.items():
            if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]{0,40}", name) or isinstance(value, (dict, list)):
                raise Refused(f"{str(name)[:40]!r} is not a name of a value.")
        missing = set(PLACE.findall(command)) - set(row)
        if missing:
            raise Refused(f"A row has no value for {sorted(missing)[0]}.")
        # Once, from the command: a value that holds braces is not read again.
        commands.append(PLACE.sub(lambda m, row=row: shlex.quote(str(row[m.group(1)])), command))
    cwd = inside(params.get("cwd") or ".")
    if not os.path.isdir(cwd):
        raise Refused("This folder does not exist in the workshop.")
    at_once = max(1, min(int(params.get("at_once") or os.cpu_count() or 1), MAX_AT_ONCE, os.cpu_count() or 1))
    deadline = time.monotonic() + limit(params)

    def one(text):
        left = int(deadline - time.monotonic())
        if left < 1:
            return {"exit_code": None, "timed_out": True, "skipped": True, "stdout": "", "stderr": "", "results": {}}
        done = execute(["bash", "-c", text], cwd, left)
        done["results"] = dict(
            m.groups() for m in (RESULT.match(line) for line in done["stdout"].splitlines()) if m
        )
        # The end is what tells most: the whole output of every run would not fit.
        for stream in ("stdout", "stderr"):
            done[stream] = done[stream][-2000:]
        return done

    with concurrent.futures.ThreadPoolExecutor(at_once) as pool:
        done = list(pool.map(one, commands))
    return {"at_once": at_once, "runs": [{"values": row, **d} for row, d in zip(rows, done)]}


def packages_of(prefix):
    """What an environment holds, from its own records (one file per package in conda-meta): a
    command's output would be cut, as every output is."""
    found = []
    for entry in sorted(glob.glob(f"{prefix}/conda-meta/*.json")):
        try:
            with open(entry, encoding="utf-8") as f:
                meta = json.load(f)
            found.append({"name": str(meta["name"]), "version": str(meta["version"])})
        except (OSError, ValueError, KeyError, TypeError):
            continue
    return found


def install_kit(folder, recipe):
    """Installs a kit in its folder of the kits' volume, as the controller asked: for everyone.

    Everything is written under the folder, and the record `kit.json` last: a folder without it is
    an installation that did not end, which the controller deletes.
    """
    if not KIT_DIR.fullmatch(folder):
        raise Refused("The folder of a kit is its name, a dash and its version.")
    channels = recipe.get("channels")
    names = recipe.get("packages")
    if not isinstance(channels, list) or not all(c in ("conda-forge", "bioconda") for c in channels) or not channels:
        raise Refused("A kit comes from conda-forge, and bioconda.")
    if not isinstance(names, list) or not 1 <= len(names) <= 60:
        raise Refused("A kit has 1 to 60 packages.")
    for name in names:
        if not isinstance(name, str) or len(name) > 120 or not NAMES["system"].fullmatch(name):
            raise Refused(f"{str(name)[:80]!r} is not the name of a package.")
    root = f"{KITS}/{folder}"
    shutil.rmtree(root, ignore_errors=True)
    os.makedirs(root)
    env = {
        "HOME": "/tmp",
        "LANG": "C.UTF-8",
        "PATH": "/usr/local/bin:/usr/bin:/bin",
        "MAMBA_ROOT_PREFIX": f"{KITS}/.mamba",
        "TMPDIR": f"{KITS}/.tmp",
    }
    env.update({k: v for k, v in os.environ.items() if "proxy" in k.lower()})
    command = ["micromamba", "create", "--yes", "--prefix", f"{root}/env", "--override-channels"]
    for channel in channels:
        command += ["--channel", channel]
    try:
        done = execute([*command, *names], KITS, KIT_SECONDS, env, f"{KITS}/.tmp", aloud=True)
        if done["exit_code"] != 0:
            shutil.rmtree(root, ignore_errors=True)
            return {"installed": False, **done}
        installed = packages_of(f"{root}/env")
        paths, variables = activated(f"{root}/env", env)
        record = {
            "id": recipe.get("id"),
            "version": recipe.get("version"),
            "packages": installed,
            "paths": paths,
            "activated": variables,
        }
        with open(f"{root}/.kit.json", "w", encoding="utf-8") as f:
            json.dump(record, f)
        os.rename(f"{root}/.kit.json", f"{root}/kit.json")
        return {"installed": True, **done, "packages": len(installed)}
    finally:
        # Downloads are not kept: the next kit downloads what it needs.
        for path in (f"{KITS}/.mamba", f"{KITS}/.tmp"):
            shutil.rmtree(path, ignore_errors=True)


METHODS = {
    "run": run,
    "batch": batch,
    "start": start,
    "state": state,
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
    # `kit-install FOLDER RECIPE`: the container the controller starts to install a kit, which
    # prints one line, the result, and says on its other output what the installation writes.
    if len(sys.argv) == 4 and sys.argv[1] == "kit-install":
        try:
            result = install_kit(sys.argv[2], json.loads(sys.argv[3]))
        except Refused as e:
            result = {"installed": False, "error": str(e)}
        except (OSError, ValueError) as e:
            result = {"installed": False, "error": f"The kit could not be installed: {e}."}
        print(json.dumps(result), flush=True)
        return 0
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
