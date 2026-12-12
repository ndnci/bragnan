# The app API for Python (host API 1), run before the app's script (ADR-0049).
# It mirrors the JavaScript one (runtimes/js/src/prelude.js): tools, HTTP, storage, notifications
# and logs, all through the host broker. Host calls are synchronous.
import builtins
import json
import sys
import time
import types

import _bragnan


def __bragnan_setup():
    host = _bragnan.host
    # Apps run in UTC; the interpreter has no time zone data under WASI, which strptime expects.
    for key, value in (("tzname", ("UTC", "UTC")), ("timezone", 0), ("altzone", 0), ("daylight", 0)):
        if not hasattr(time, key):
            setattr(time, key, value)
    tools = {}

    def call(request):
        reply = json.loads(host(json.dumps(request)))
        if isinstance(reply.get("error"), str):
            raise RuntimeError(reply["error"])
        return reply.get("ok")

    def text(v):
        if isinstance(v, str):
            return v
        if isinstance(v, BaseException):
            return str(v)
        try:
            return json.dumps(v)
        except (TypeError, ValueError):
            return str(v)

    def log(*parts):
        call({"op": "log", "message": " ".join(text(p) for p in parts)})

    class Output:
        """What a tool returns: `content` goes to the model, `summary` is the line in Activity."""

        __slots__ = ("content", "summary")

        def __init__(self, content, summary=""):
            self.content = content
            self.summary = "" if summary is None else str(summary)

    class Invalid(Exception):
        """`raise bragnan.Invalid("...")` when the arguments are wrong: the model may try again."""

    class Response:
        def __init__(self, r):
            self.status = r["status"]
            self.headers = [tuple(h) for h in r.get("headers") or []]
            self.body = r.get("body")
            self.body_base64 = r.get("body_base64")
            self.ok = 200 <= self.status < 300

        def header(self, name):
            n = str(name).lower()
            for k, v in self.headers:
                if k.lower() == n:
                    return v
            return None

        def text(self):
            if self.body is None:
                raise ValueError("the response is not text")
            return self.body

        def json(self):
            if not self.ok:
                raise RuntimeError("the service answered %d" % self.status)
            try:
                return json.loads(self.text())
            except ValueError:
                raise RuntimeError("the service did not answer JSON") from None

    def pairs(headers):
        if not headers:
            return []
        items = headers.items() if isinstance(headers, dict) else headers
        return [[str(k), str(v)] for k, v in items]

    def request(method, url, headers=None, json=None, body=None):
        op = {"op": "http", "method": str(method).upper(), "url": str(url), "headers": pairs(headers)}
        if json is not None:
            op["body"] = __bragnan_json.dumps(json)
            if not any(k.lower() == "content-type" for k, _ in op["headers"]):
                op["headers"].append(["content-type", "application/json"])
        elif body is not None:
            op["body"] = str(body)
        return Response(call(op))

    __bragnan_json = json

    http = types.SimpleNamespace(
        request=request,
        get=lambda url, **o: request("GET", url, **o),
        post=lambda url, **o: request("POST", url, **o),
        put=lambda url, **o: request("PUT", url, **o),
        patch=lambda url, **o: request("PATCH", url, **o),
        delete=lambda url, **o: request("DELETE", url, **o),
    )

    class Execution:
        __slots__ = ("changes", "last_insert_rowid")

        def __init__(self, r):
            self.changes = r.get("changes", 0)
            self.last_insert_rowid = r.get("last_insert_rowid", 0)

    db = types.SimpleNamespace(
        query=lambda sql, params=(): call({"op": "db.query", "sql": sql, "params": list(params)}),
        execute=lambda sql, params=(): Execution(
            call({"op": "db.execute", "sql": sql, "params": list(params)}) or {}
        ),
    )

    def tool(f=None, *, name=None):
        """Registers a tool: `@bragnan.tool` above `def forecast(place): ...`, one per manifest tool.
        The tool gets the call's arguments as keyword arguments."""

        def register(fn):
            tools[name or fn.__name__] = fn
            return fn

        return register(f) if f is not None else register

    module = types.ModuleType("bragnan")
    module.tool = tool
    module.Output = Output
    module.output = Output
    module.Invalid = Invalid
    module.http = http
    module.secret = lambda name: "{{secret.%s}}" % name
    module.db = db
    module.notify = lambda title, body="": call({"op": "notify", "title": str(title), "body": str(body)})
    module.log = log
    sys.modules["bragnan"] = module
    builtins.print = lambda *parts, **_: log(*parts)

    def where(e):
        tb = e.__traceback__
        line = None
        while tb is not None:
            if tb.tb_frame.f_code.co_filename == "app.py":
                line = tb.tb_lineno
            tb = tb.tb_next
        message = "%s: %s" % (type(e).__name__, e) if str(e) else type(e).__name__
        return message if line is None else "%s (app.py, line %d)" % (message, line)

    def main(request):
        source = request.get("source")
        if not isinstance(source, str):
            source = ""
        scope = {"__name__": "app", "__builtins__": builtins}
        try:
            exec(compile(source, "app.py", "exec"), scope)
        except BaseException as e:
            return json.dumps({"error": "the app's script failed: " + where(e)})
        # The host's check: which tools the script registers.
        if request.get("check") is True:
            return json.dumps({"content": list(tools), "summary": "check"})
        name = str(request.get("tool") or "")
        f = tools.get(name)
        if f is None:
            return json.dumps({"error": "unknown tool " + name, "invalid": True})
        args = request.get("args") or {}
        try:
            v = f(**args) if isinstance(args, dict) else f(args)
        except Invalid as e:
            return json.dumps({"error": str(e), "invalid": True})
        except TypeError as e:
            # Raised by the call itself (missing or unknown arguments): the model may try again.
            if e.__traceback__ is not None and e.__traceback__.tb_next is None:
                return json.dumps({"error": where(e), "invalid": True})
            return json.dumps({"error": where(e)})
        except BaseException as e:
            return json.dumps({"error": where(e) or "the tool failed"})
        if not isinstance(v, Output):
            return json.dumps({"error": "tool %s must return bragnan.output(content, summary)" % name})
        try:
            return json.dumps({"content": v.content, "summary": v.summary})
        except (TypeError, ValueError) as e:
            return json.dumps({"error": "the tool's output is not JSON: %s" % e})

    return main


__bragnan_main = __bragnan_setup()
del __bragnan_setup
