#!/usr/bin/env python3
"""Deploys each platform template (deploy/platforms) on this machine's Docker and checks it works.

The platforms themselves are not available here, so this does what each one documents it does
with the template, then runs the result with Docker Compose:

  coolify   fills the magic variables (SERVICE_URL_*, SERVICE_PASSWORD_*, SERVICE_REALBASE64_32_*)
  dokploy   evaluates template.toml (${domain}, ${password:N}, ${base64:N}) into the environment,
            and checks meta.json the way the templates repository's validator does
  openship  turns the catalogue file into services (configFields, {{config:…}}, {{publicUrl:…}},
            entrypointArgv, commandArgv), after checking it against the published JSON schema
            when it can be downloaded (skipped offline)

First it checks that the templates are the ones scripts/platform-templates.py writes. For each it
starts the stack with local images (make docker-build), waits for the health checks and for `init`
to finish, creates the first administrator through the setup link, restarts the server to check
the vault key and the data persist, signs in, and removes everything it created.

For Coolify and Dokploy it also checks what the update and the optional services rely on: every
Bragnan image follows BRAGNAN_VERSION, COMPOSE_PROFILES starts the antivirus, the voice service, the
local models or the code sandbox, the voice service takes the token the server has (started when
its image is here), and the sandbox gets the engine's socket and the token the server has.

For Coolify it also deploys the template of the latest release first, then this one over it, as an
update does, and checks the vault key and the account are still there.

  scripts/test-platform-templates.py [coolify] [dokploy] [openship] [upgrade]
  SERVER_IMAGE, WEB_IMAGE, VOICE_IMAGE, TAG: the images (default bragnan-server:dev,
  bragnan-web:dev, bragnan-voice:dev)
"""

import base64
import json
import os
import re
import secrets
import shutil
import socket
import string
import subprocess
import sys
import tempfile
import time
import tomllib
import urllib.request
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parent.parent
PLATFORMS = ROOT / "deploy" / "platforms"
TAG = os.environ.get("TAG", "dev")
NAMES = {
    "bragnan-server": os.environ.get("SERVER_IMAGE", "bragnan-server"),
    "bragnan-web": os.environ.get("WEB_IMAGE", "bragnan-web"),
    "bragnan-voice": os.environ.get("VOICE_IMAGE", "bragnan-voice"),
}
SERVER, WEB, VOICE = (f"{name}:{TAG}" for name in NAMES.values())
# The optional services of the Compose templates: the profile that starts each one.
OPTIONAL = {"antivirus": "clamav", "voice": "voice", "models": "models", "sandbox": "sandbox", "tunnels": "tunnels"}
# Services that run once and stop.
ONE_SHOT = {"init"}
OPENSHIP_SCHEMA = "https://openship.io/app.schema.json"


def ok(msg):
    print(f"  \033[32m✓\033[0m {msg}", flush=True)


def fail(msg):
    raise SystemExit(f"\033[31mFAILED:\033[0m {msg}")


def alnum(n):
    return "".join(secrets.choice(string.ascii_letters + string.digits) for _ in range(n))


def images(text):
    """The local images in place of the released ones; the version stays what the template says."""
    for released, local in NAMES.items():
        text = text.replace(f"@IMAGE_PREFIX@/{released}:", f"{local}:")
    return text.replace("@VERSION@", TAG)


def check_compose_template(name, doc):
    """What the update, the detection and the optional services need of a Compose template."""
    for svc_name, svc in doc["services"].items():
        if svc_name != "postgres" and ("entrypoint" in svc or "sh" in svc.get("command", [])):
            fail(f"{name}: service {svc_name} runs a script; that belongs in the image (bragnan init)")
        for forbidden in ("ports", "container_name", "networks"):
            if forbidden in svc:
                fail(f"{name}: service {svc_name} sets {forbidden}")
        if "@IMAGE_PREFIX@" in svc["image"] and not svc["image"].endswith(":${BRAGNAN_VERSION:-@VERSION@}"):
            fail(f"{name}: the image of {svc_name} does not follow BRAGNAN_VERSION")
    for svc_name in ("api", "worker"):
        env = dict(e.partition("=")[::2] for e in doc["services"][svc_name]["environment"])
        expected = {
            "BRAGNAN_PLATFORM": name,
            "BRAGNAN_VERSION": "${BRAGNAN_VERSION:-@VERSION@}",
            "BRAGNAN_PLATFORM_SERVICES": "${COMPOSE_PROFILES:-}",
        }
        for k, v in expected.items():
            if env.get(k) != v:
                fail(f"{name}: {svc_name} needs {k}={v}")
    optional = {p: n for n, svc in doc["services"].items() for p in svc.get("profiles", [])}
    if optional != OPTIONAL:
        fail(f"{name}: the optional services are {optional}, not {OPTIONAL}")


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def check_metadata(name, text):
    """Placeholders the release fills in, and nothing that names a real deployment."""
    for placeholder in re.findall(r"@[A-Z_]+@", text):
        if placeholder not in ("@IMAGE_PREFIX@", "@VERSION@", "@REPOSITORY_URL@", "@DOCS_URL@"):
            fail(f"{name}: unknown placeholder {placeholder}")
    if re.search(r"(?i)password\s*[:=]\s*['\"]?[A-Za-z0-9]{12,}", text):
        fail(f"{name}: a password is written in the template")


# --- Coolify -------------------------------------------------------------------------------


def render_coolify(url, work):
    src = PLATFORMS / "coolify" / "bragnan.yaml"
    text = src.read_text()
    check_metadata("coolify", text)
    header = dict(re.findall(r"^# (\w+): (.+)$", text, re.M))
    for field in ("documentation", "slogan", "category", "tags", "logo", "port"):
        if field not in header:
            fail(f"coolify: header field {field} is missing")
    if header["port"] != "3000":
        fail("coolify: the port header must be the web app's (3000)")
    if not (PLATFORMS / "coolify" / Path(header["logo"]).name).is_file():
        fail("coolify: the logo file is missing")
    doc = yaml.safe_load(text)
    check_compose_template("coolify", doc)
    # An optional service that is off must not count as a service that is down.
    for service in [*OPTIONAL.values(), *ONE_SHOT]:
        if doc["services"][service].get("exclude_from_hc") is not True:
            fail(f"coolify: {service} must be left out of the state with exclude_from_hc")
    key = base64.b64encode(secrets.token_bytes(32)).decode()
    env = {
        "SERVICE_URL_WEB": url,
        "SERVICE_FQDN_WEB": url.split("://", 1)[1],
        "SERVICE_PASSWORD_DBOWNER": alnum(32),
        "SERVICE_PASSWORD_POSTGRES": alnum(32),
        "SERVICE_REALBASE64_32_MASTERKEY": key,
        "SERVICE_PASSWORD_64_VOICE": alnum(64),
        "SERVICE_PASSWORD_64_MODELS": alnum(64),
        "SERVICE_PASSWORD_64_SANDBOX": alnum(64),
        "SERVICE_PASSWORD_64_TUNNELS": alnum(64),
        "BRAGNAN_VERSION": TAG,
        "COMPOSE_PROFILES": "",
    }
    used = set(re.findall(r"\$\{?(SERVICE_[A-Z0-9_]+)", text))
    missing = {u for u in used if u not in env and u != "SERVICE_URL_WEB_3000"}
    if missing:
        fail(f"coolify: magic variables this test does not fill: {sorted(missing)}")
    (work / "compose.yml").write_text(images(coolify_compose(text)))
    return env, key


def coolify_compose(text):
    """Coolify reads this key and takes it out before it runs Compose, which does not know it."""
    return re.sub(r"^    exclude_from_hc: true\n", "", text, flags=re.M)


# --- Dokploy -------------------------------------------------------------------------------


def dokploy_helper(expr, variables, domain):
    name, _, arg = expr.partition(":")
    if name == "domain":
        return domain
    if name == "password":
        return alnum(int(arg or 32))
    if name == "base64":
        return base64.b64encode(secrets.token_bytes(int(arg or 32))).decode()
    if name == "hash":
        return secrets.token_hex(int(arg or 8))[: int(arg or 8)]
    if name in variables:
        return variables[name]
    fail(f"dokploy: unknown helper ${{{expr}}}")


def dokploy_eval(value, variables, domain):
    return re.sub(r"\$\{([^}]+)\}", lambda m: dokploy_helper(m.group(1), variables, domain), value)


def render_dokploy(url, work):
    folder = PLATFORMS / "dokploy" / "bragnan"
    meta = json.loads((folder / "meta.json").read_text())
    for field in ("id", "name", "version", "description", "links", "logo", "tags"):
        if not meta.get(field):
            fail(f"dokploy: meta.json needs {field}")
    if meta["id"] != folder.name:
        fail("dokploy: meta.json id must be the folder name")
    if set(meta["links"]) < {"github", "website", "docs"}:
        fail("dokploy: links needs github, website and docs")
    if not (folder / meta["logo"]).is_file():
        fail("dokploy: the logo file is missing")
    compose_text = (folder / "docker-compose.yml").read_text()
    check_metadata("dokploy", compose_text + (folder / "template.toml").read_text())
    doc = yaml.safe_load(compose_text)
    check_compose_template("dokploy", doc)
    template = tomllib.loads((folder / "template.toml").read_text())
    domain = url.split("://", 1)[1]
    variables = {}
    for k, v in template.get("variables", {}).items():
        variables[k] = dokploy_eval(v, variables, domain)
    for d in template["config"]["domains"]:
        if d["serviceName"] not in doc["services"]:
            fail(f"dokploy: domain for unknown service {d['serviceName']}")
    env = {k: dokploy_eval(str(v), variables, domain) for k, v in template["config"]["env"].items()}
    # The template asks for https (the domain gets a certificate in Dokploy); here the web app is
    # reached on loopback over http, which production mode allows.
    if env["BRAGNAN_PUBLIC_URL"] != f"https://{domain}":
        fail("dokploy: BRAGNAN_PUBLIC_URL must be https on the domain")
    env["BRAGNAN_PUBLIC_URL"] = url
    if env["BRAGNAN_VERSION"] != "@VERSION@" or env["COMPOSE_PROFILES"] != "":
        fail("dokploy: template.toml gives the release's version, and no optional service")
    env["BRAGNAN_VERSION"] = TAG
    # Dokploy adds the name of the deployment to the environment itself.
    env["APP_NAME"] = "bragnan-test"
    used = set(re.findall(r"\$\{([A-Z0-9_]+)\}", compose_text))  # without a :- default
    missing = used - set(env)
    if missing:
        fail(f"dokploy: the compose file uses variables template.toml does not set: {sorted(missing)}")
    (work / "compose.yml").write_text(images(compose_text))
    return env, env["BRAGNAN_MASTER_KEY"]


# --- OpenShip ------------------------------------------------------------------------------


def render_openship(url, work):
    app = json.loads((PLATFORMS / "openship" / "bragnan.json").read_text())
    check_metadata("openship", json.dumps(app))
    try:
        import jsonschema  # noqa: PLC0415

        req = urllib.request.Request(OPENSHIP_SCHEMA, headers={"User-Agent": "template-check/1"})
        with urllib.request.urlopen(req, timeout=20) as r:  # noqa: S310
            schema = json.load(r)
        errors = list(jsonschema.Draft7Validator(schema).iter_errors(app))
        if errors:
            fail("openship: " + "; ".join(f"{list(e.path)}: {e.message[:120]}" for e in errors))
        ok("openship: valid against the published schema")
    except (ImportError, OSError) as e:
        print(f"  ! openship: schema check skipped ({e.__class__.__name__})")
    config = {f["key"]: alnum(32) for f in app.get("configFields", [])}

    def fill(value):
        value = re.sub(r"\{\{config:([A-Z0-9_]+)\}\}", lambda m: config[m.group(1)], value)
        return re.sub(r"\{\{publicUrl:[a-z0-9-]+(:\d+)?\}\}", url, value)

    services, volumes = {}, {}
    for svc in app["services"]:
        # init only prepares the key and the database: it reads no setting of the server.
        server = "bragnan-server" in svc["image"] and svc["name"] not in ONE_SHOT
        if server and svc["environment"].get("BRAGNAN_PLATFORM") != "openship":
            fail(f"openship: {svc['name']} needs BRAGNAN_PLATFORM=openship")
        env = {k: fill(v) for k, v in svc.get("environment", {}).items()}
        for f in app.get("configFields", []):
            if f["service"] == svc["name"]:
                env[f["key"]] = config[f["key"]]
        for key in svc.get("secretEnv", []):
            if key not in env:
                fail(f"openship: {svc['name']} declares secret {key} that nothing sets")
        out = {"image": images(svc["image"]), "environment": env}
        if "entrypointArgv" in svc or "command" in svc:
            fail(f"openship: {svc['name']} runs a script; that belongs in the image (bragnan init)")
        if "commandArgv" in svc:
            out["command"] = svc["commandArgv"]
        if svc.get("volumes"):
            out["volumes"] = svc["volumes"]
            for v in svc["volumes"]:
                source = v.split(":", 1)[0]
                if not source.startswith(("/", ".")):
                    volumes[source] = None
        if svc.get("dependsOn"):
            out["depends_on"] = svc["dependsOn"]
        if "restart" in svc:
            out["restart"] = svc["restart"]
        hc = svc.get("healthcheck")
        if hc:
            if hc.get("disable"):
                out["healthcheck"] = {"disable": True}
            else:
                test = hc["test"] if isinstance(hc["test"], list) else ["CMD-SHELL", hc["test"]]
                out["healthcheck"] = {"test": test}
                for a, b in (("interval", "interval"), ("timeout", "timeout"), ("retries", "retries"), ("startPeriod", "start_period")):
                    if a in hc:
                        out["healthcheck"][b] = hc[a]
        services[svc["name"]] = out
    exposed = [s["name"] for s in app["services"] if s.get("exposed")]
    if exposed != ["web"]:
        fail(f"openship: only the web app is exposed, not {exposed}")
    doc = {"services": services, "volumes": volumes}
    # $ is literal in the catalogue file; Compose would read it as a variable.
    (work / "compose.yml").write_text(yaml.safe_dump(doc, sort_keys=False).replace("$", "$$"))
    return {}, None


# --- Running -------------------------------------------------------------------------------


def run(project, work, *args, check=True, capture=False, stdin=None):
    cmd = ["docker", "compose", "-p", project, "--project-directory", str(work), "-f", "compose.yml", "-f", "local.yml", *args]
    return subprocess.run(cmd, check=check, text=True, capture_output=capture, input=stdin, cwd=work)


def wait_healthy(project, work, timeout=300):
    deadline = time.time() + timeout
    while time.time() < deadline:
        ids = run(project, work, "ps", "-aq", capture=True).stdout.split()
        if ids:
            out = subprocess.run(
                ["docker", "inspect", "--format",
                 '{{index .Config.Labels "com.docker.compose.service"}} {{.State.Status}} '
                 "{{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}} {{.State.ExitCode}}", *ids],
                text=True, capture_output=True, check=True,
            ).stdout.split("\n")
            states = [line.split() for line in out if line.strip()]
            for svc, status, _, code in states:
                if svc in ONE_SHOT and status == "exited" and code != "0":
                    run(project, work, "logs", svc, check=False)
                    fail(f"{svc} failed (exit code {code})")
            if all(
                (s[1] == "running" and s[2] in ("healthy", "none")) or (s[0] in ONE_SHOT and s[1] == "exited")
                for s in states
            ):
                return
        time.sleep(3)
    run(project, work, "ps", "-a", check=False)
    run(project, work, "logs", "--tail", "40", check=False)
    fail("the services did not become healthy")


def http(url, data=None, origin=None):
    req = urllib.request.Request(url, data=json.dumps(data).encode() if data is not None else None)
    if data is not None:
        req.add_header("Content-Type", "application/json")
    if origin:
        req.add_header("Origin", origin)
    try:
        with urllib.request.urlopen(req, timeout=30) as r:  # noqa: S310 (loopback test URL)
            return r.status
    except urllib.error.HTTPError as e:
        return e.code


def write_env(work, env):
    (work / ".env").write_text("".join(f"{k}={v}\n" for k, v in env.items()))
    os.chmod(work / ".env", 0o600)


def config(project, work, env):
    """The services Compose would run with these variables, as {name: image}."""
    write_env(work, env)
    doc = json.loads(run(project, work, "config", "--format", "json", capture=True).stdout)
    return {name: svc["image"] for name, svc in doc["services"].items()}


def check_variables(name, project, work, env):
    """The two variables Bragnan sets through the platform do what they say."""
    base = set(config(project, work, env))
    for profiles in ("antivirus", "voice", "models", "sandbox", "tunnels", "antivirus,voice,models,sandbox,tunnels"):
        services = config(project, work, {**env, "COMPOSE_PROFILES": profiles, "BRAGNAN_VERSION": "9.8.7"})
        if set(services) - base != {OPTIONAL[p] for p in profiles.split(",")}:
            fail(f"{name}: COMPOSE_PROFILES={profiles} starts {sorted(set(services) - base)}")
        ours = {n: i for n, i in services.items() if i.rsplit(":", 1)[0] in NAMES.values()}
        if len(ours) < 3 or any(not i.endswith(":9.8.7") for i in ours.values()):
            fail(f"{name}: BRAGNAN_VERSION=9.8.7 gives {ours}")
    write_env(work, {**env, "COMPOSE_PROFILES": "sandbox", "BRAGNAN_DOCKER_GID": "988"})
    doc = json.loads(run(project, work, "config", "--format", "json", capture=True).stdout)
    sandbox, api = doc["services"]["sandbox"], doc["services"]["api"]
    if not any(v.get("source") == "/var/run/docker.sock" for v in sandbox.get("volumes", [])):
        fail(f"{name}: the sandbox does not get the engine's socket")
    if any(v.get("source") == "/var/run/docker.sock" for svc in doc["services"].values() if svc is not sandbox for v in svc.get("volumes", [])):
        fail(f"{name}: a service other than the sandbox gets the engine's socket")
    if [str(g) for g in sandbox.get("group_add", [])] != ["988"]:
        fail(f"{name}: the sandbox is not in the group BRAGNAN_DOCKER_GID names")
    token = sandbox["environment"].get("BRAGNAN_SANDBOX_TOKEN")
    if not token or len(token) < 32 or token != api["environment"].get("BRAGNAN_SANDBOX_TOKEN"):
        fail(f"{name}: the sandbox and the server do not share a token of 32 characters or more")
    write_env(work, {**env, "COMPOSE_PROFILES": "tunnels"})
    doc = json.loads(run(project, work, "config", "--format", "json", capture=True).stdout)
    tunnels, api = doc["services"]["tunnels"], doc["services"]["api"]
    token = tunnels["environment"].get("BRAGNAN_TUNNELS_TOKEN")
    if not token or len(token) < 32 or token != api["environment"].get("BRAGNAN_TUNNELS_TOKEN"):
        fail(f"{name}: the tunnels and the server do not share a token of 32 characters or more")
    write_env(work, env)
    ok(f"{name}: every image follows BRAGNAN_VERSION, COMPOSE_PROFILES chooses the optional services")
    ok(f"{name}: the sandbox alone gets the engine's socket, in its group, with the server's token")


def check_voice(name, project, work, env):
    if subprocess.run(["docker", "image", "inspect", VOICE], capture_output=True).returncode != 0:
        print(f"  ! {name}: the voice service is not started (no image {VOICE})")
        return
    write_env(work, {**env, "COMPOSE_PROFILES": "voice"})
    run(project, work, "up", "-d", "--quiet-pull")
    wait_healthy(project, work)
    seen = run(project, work, "exec", "-T", "api", "printenv", "BRAGNAN_PLATFORM_SERVICES", capture=True).stdout.strip()
    if seen != "voice":
        fail(f"{name}: the server sees the services {seen!r}, not voice")
    token = run(project, work, "exec", "-T", "api", "printenv", "BRAGNAN_VOICE_TOKEN", capture=True).stdout.strip()
    if len(token) < 32:
        fail(f"{name}: the token of the voice service is too short")
    script = (
        "let t='';process.stdin.on('data',d=>t+=d).on('end',async()=>{const s=async a=>"
        "(await fetch('http://voice:8096/v1/status',{headers:{authorization:'Bearer '+a}})).status;"
        "console.log(await s(t.trim()),await s('x'.repeat(40)))})"
    )
    answers = run(project, work, "exec", "-T", "web", "node", "-e", script, capture=True, stdin=token).stdout.split()
    if answers != ["200", "401"]:
        fail(f"{name}: the voice service answers {answers} to the right and a wrong token")
    ok(f"{name}: COMPOSE_PROFILES=voice starts the voice service, with the token the server has")


PASSWORD = "correct horse battery staple 42"


def create_admin(name, project, work, url):
    link = run(project, work, "exec", "-T", "api", "bragnan", "admin", "bootstrap-token", capture=True).stdout
    token = re.search(r"/setup#token=([A-Za-z0-9_-]+)", link)
    if not token or f"{url}/setup#token=" not in link:
        fail(f"{name}: no setup link for {url}")
    status = http(
        f"{url}/api/v1/setup/bootstrap",
        {"token": token.group(1), "email": "admin@example.org", "password": PASSWORD, "display_name": "Ada",
         "locale": "en", "timezone": "UTC"},
        origin=url,
    )
    if status != 201:
        fail(f"{name}: creating the administrator answered {status}")
    ok(f"{name}: the first administrator is created through the setup link")


def signs_in(url):
    return http(f"{url}/api/v1/auth/login", {"email": "admin@example.org", "password": PASSWORD}, origin=url) == 200


def previous_release():
    """The latest release tag, fetched when this checkout has no tags (CI clones without them)."""
    def tags():
        out = subprocess.run(["git", "tag", "--list", "v*", "--sort=-v:refname"], cwd=ROOT, text=True,
                             capture_output=True, check=True).stdout.split()
        return [t for t in out if re.fullmatch(r"v\d+\.\d+\.\d+", t)]
    if not tags():
        remote = subprocess.run(["git", "ls-remote", "--tags", "--refs", "origin", "v*"], cwd=ROOT, text=True,
                                capture_output=True, check=True).stdout.split()
        names = sorted((r.rsplit("/", 1)[1] for r in remote if r.startswith("refs/tags/v")),
                       key=lambda t: [int(n) for n in re.findall(r"\d+", t)])
        if not names:
            fail("no release to update from")
        subprocess.run(["git", "fetch", "--quiet", "--depth", "1", "origin", "tag", names[-1]], cwd=ROOT, check=True)
    return tags()[0]


def upgrade():
    """The template of the latest release, then this one over it, as an update on Coolify does."""
    print("\n\033[1m" "coolify: update from the latest release's template\033[0m", flush=True)
    tag = previous_release()
    old = subprocess.run(["git", "show", f"{tag}:deploy/platforms/coolify/bragnan.yaml"], cwd=ROOT, text=True,
                         capture_output=True, check=True).stdout
    port = free_port()
    url = f"http://127.0.0.1:{port}"
    project = f"bragnan-tpl-upgrade-{os.getpid()}"
    work = Path(tempfile.mkdtemp(prefix="bragnan-upgrade-"))
    try:
        env, key = render_coolify(url, work)
        write_env(work, env)
        (work / "local.yml").write_text(f'services:\n  web:\n    ports: ["127.0.0.1:{port}:3000"]\n')
        new = (work / "compose.yml").read_text()
        (work / "compose.yml").write_text(images(coolify_compose(old)))
        run(project, work, "up", "-d", "--quiet-pull")
        wait_healthy(project, work)
        create_admin("coolify", project, work, url)
        ok(f"coolify: the template of {tag} runs, with an administrator")
        (work / "compose.yml").write_text(new)
        run(project, work, "up", "-d", "--quiet-pull", "--remove-orphans")
        wait_healthy(project, work)
        stored = run(project, work, "exec", "-T", "api", "cat", "/run/secrets/bragnan/master.key", capture=True).stdout.strip()
        if stored != key:
            fail("coolify: the vault key changed with the new template")
        if not signs_in(url):
            fail("coolify: signing in after the update failed")
        ok(f"coolify: after the update from {tag}, the vault key and the account are still there")
    finally:
        run(project, work, "down", "-v", "--remove-orphans", check=False, capture=True)
        # The volumes only the old template declares (the token volumes of v0.5.0).
        (work / "compose.yml").write_text(images(coolify_compose(old)))
        run(project, work, "down", "-v", "--remove-orphans", check=False, capture=True)
        shutil.rmtree(work, ignore_errors=True)


def deploy(name, render):
    print(f"\n\033[1m{name}\033[0m", flush=True)
    port = free_port()
    url = f"http://127.0.0.1:{port}"
    project = f"bragnan-tpl-{name}-{os.getpid()}"
    work = Path(tempfile.mkdtemp(prefix=f"bragnan-{name}-"))
    try:
        env, key = render(url, work)
        write_env(work, env)
        (work / "local.yml").write_text(f'services:\n  web:\n    ports: ["127.0.0.1:{port}:3000"]\n')
        run(project, work, "config", "--quiet")
        ok(f"{name}: docker compose accepts it")
        if name != "openship":
            check_variables(name, project, work, env)
        run(project, work, "up", "-d", "--quiet-pull")
        wait_healthy(project, work)
        ok(f"{name}: every service is running and healthy")
        if http(f"{url}/login") != 200:
            fail(f"{name}: the web app does not answer")
        create_admin(name, project, work, url)
        stored = run(project, work, "exec", "-T", "api", "cat", "/run/secrets/bragnan/master.key", capture=True).stdout.strip()
        if key is not None and stored != key:
            fail(f"{name}: the vault key is not the one the platform generated")
        mode = run(project, work, "exec", "-T", "api", "stat", "-c", "%u %a", "/run/secrets/bragnan/master.key", capture=True).stdout.strip()
        if mode != "10001 600":
            fail(f"{name}: the vault key is {mode}, not owned by the server with mode 600")
        ok(f"{name}: the vault key is in place ({'from the platform' if key else 'generated on first start'}), mode 600")
        run(project, work, "restart", "postgres", "api", "worker")
        wait_healthy(project, work)
        after = run(project, work, "exec", "-T", "api", "cat", "/run/secrets/bragnan/master.key", capture=True).stdout.strip()
        if after != stored:
            fail(f"{name}: the vault key changed after a restart")
        if not signs_in(url):
            fail(f"{name}: signing in after a restart failed")
        ok(f"{name}: after a restart the key and the account are still there")
        if name != "openship":
            check_voice(name, project, work, env)
    finally:
        run(project, work, "down", "-v", "--remove-orphans", check=False, capture=True)
        shutil.rmtree(work, ignore_errors=True)


def main():
    subprocess.run([sys.executable, str(ROOT / "scripts" / "platform-templates.py"), "--check"], check=True)
    ok("the templates are the ones scripts/platform-templates.py writes")
    for image in (SERVER, WEB):
        if subprocess.run(["docker", "image", "inspect", image], capture_output=True).returncode != 0:
            fail(f"image {image} is missing: run make docker-build first")
    chosen = sys.argv[1:] or ["coolify", "dokploy", "openship", "upgrade"]
    renders = {"coolify": render_coolify, "dokploy": render_dokploy, "openship": render_openship}
    for name in chosen:
        if name == "upgrade":
            upgrade()
            continue
        if name not in renders:
            fail(f"unknown platform {name}")
        deploy(name, renders[name])
    print()
    ok("platform templates passed")


if __name__ == "__main__":
    main()
