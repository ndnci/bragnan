"""Runs one program in a plain sandbox and lets Bragnan answer it meanwhile (ADR-0290).

The same requests as the driver of a workshop, one JSON-RPC message a line, and only those a program needs. It protects nothing by
itself: the container does.
"""

import base64
import json
import os
import signal
import subprocess
import sys
import tempfile
import threading
import time

WORK = os.path.realpath(sys.argv[1])
KEPT = 64 * 1024
LARGEST = 2 * 1024 * 1024


class Refused(Exception):
    pass


def inside(path):
    full = os.path.realpath(os.path.join(WORK, str(path)))
    if not full.startswith(WORK + "/"):
        raise Refused("The path is outside the folder of the program.")
    return full


def write(params):
    path = inside(params.get("path"))
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(base64.b64decode(params.get("content_base64") or ""))
    return {}


def read(params):
    path = inside(params.get("path"))
    if not os.path.isfile(path):
        raise Refused("This file does not exist.")
    with open(path, "rb") as f:
        data = f.read(LARGEST)
        return {"size": os.fstat(f.fileno()).st_size, "content_base64": base64.b64encode(data).decode()}


def end_of(f):
    size = f.seek(0, os.SEEK_END)
    f.seek(max(0, size - KEPT))
    return f.read().decode("utf-8", "replace"), size > KEPT


running = None
result = {}


def work(command, seconds):
    began = time.monotonic()
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        p = subprocess.Popen(
            command, cwd=WORK, stdin=subprocess.DEVNULL, stdout=out, stderr=err, start_new_session=True
        )
        late = False
        try:
            p.wait(seconds)
        except subprocess.TimeoutExpired:
            late = True
        try:
            os.killpg(p.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        code = p.wait()
        (said, cut), (wrong, cut_too) = end_of(out), end_of(err)
    result.update(
        exit_code=None if late else code,
        timed_out=late,
        stdout=said,
        stderr=wrong,
        truncated=cut or cut_too,
        duration_ms=int((time.monotonic() - began) * 1000),
    )


def start(params):
    global running
    if running is not None:
        raise Refused("A program already runs.")
    os.makedirs(f"{WORK}/in", exist_ok=True)
    os.makedirs(f"{WORK}/out", exist_ok=True)
    running = threading.Thread(target=work, args=(params["command"], int(params["timeout_secs"])), daemon=True)
    running.start()
    return {"running": True}


def state(params):
    if running is None:
        raise Refused("No program was started.")
    running.join(max(0, min(float(params.get("wait_secs") or 0), 60)))
    return {"running": True} if running.is_alive() else {"running": False, **result}


DOES = {"write": write, "read": read, "start": start, "state": state}

for line in sys.stdin:
    asked = json.loads(line)
    answer = {"jsonrpc": "2.0", "id": asked.get("id")}
    try:
        answer["result"] = DOES[asked["method"]](asked.get("params") or {})
    except Exception as e:  # noqa: BLE001
        answer["error"] = {"code": -32000, "message": str(e) or type(e).__name__}
    print(json.dumps(answer), flush=True)
