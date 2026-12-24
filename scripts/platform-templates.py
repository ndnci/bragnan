#!/usr/bin/env python3
"""Writes the platform templates of deploy/platforms from one description (ADR-0107).

  scripts/platform-templates.py          write them
  scripts/platform-templates.py --check  fail when a written file differs (CI)

Coolify, Dokploy and OpenShip run the same services. What differs is how each one gives a
deployment its address and its secrets, and a few keys of its own; the description below says
everything once, with these placeholders, and each platform turns them into its own:

  {public_url}         the https address of the web app
  {secret:NAME}        a password the platform generates (postgres, dbowner)
  {token:NAME}         a token shared by the server and an optional service (voice, models, sandbox, tunnels)
  {master_key}         the vault master key the platform generates (Coolify, Dokploy)

There is no shell, SQL or script in any of them: what a deployment needs before the server starts
is done by `bragnan init` (crates/cli/src/init.rs), in the server image.
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "deploy" / "platforms"

SERVER = "@IMAGE_PREFIX@/bragnan-server:${BRAGNAN_VERSION:-@VERSION@}"


def image(name):
    return f"@IMAGE_PREFIX@/{name}:${{BRAGNAN_VERSION:-@VERSION@}}"


# What every Bragnan container has: nothing writable but its volumes and a temporary folder, no
# capabilities, no way to gain privileges.
LOCKED = {
    "read_only": True,
    "cap_drop": ["ALL"],
    "security_opt": ["no-new-privileges:true"],
    "tmpfs": ["/tmp"],
}

# The server's variables, shared by the API and the worker. Everything else is set in the app,
# in Administration (docs/operations/settings.md).
SERVER_ENV = [
    "BRAGNAN_MODE=production",
    "BRAGNAN_PUBLIC_URL={public_url}",
    # Which platform this is, the version and the optional services that are on: Administration,
    # Updates reads them (docs/operations/platforms.md).
    "BRAGNAN_PLATFORM={platform}",
    "BRAGNAN_VERSION=${BRAGNAN_VERSION:-@VERSION@}",
    "BRAGNAN_PLATFORM_SERVICES=${COMPOSE_PROFILES:-}",
    "DATABASE_URL=postgres://bragnan_owner:{secret:dbowner}@postgres:5432/bragnan",
    "BRAGNAN_MASTER_KEY_FILE=/run/secrets/bragnan/master.key",
    "BRAGNAN_VOICE_TOKEN={token:voice}",
    "BRAGNAN_LOCAL_MODELS_TOKEN={token:models}",
    "BRAGNAN_LOCAL_MODELS_MEMORY=${BRAGNAN_LOCAL_MODELS_MEMORY:-}",
    "BRAGNAN_SANDBOX_TOKEN={token:sandbox}",
    "BRAGNAN_TUNNELS_TOKEN={token:tunnels}",
]

SERVER_VOLUMES = ["bragnan-objects:/var/lib/bragnan", "bragnan-secrets:/run/secrets/bragnan:ro"]

# The services, in order. `about` is written above the service; `optional` is the Compose profile
# that starts it (a service that is off is left out of the platform's state); `platforms` limits
# a service to some of them.
SERVICES = [
    {
        "name": "postgres",
        "about": "PostgreSQL with pgvector.",
        "spec": {
            "image": "pgvector/pgvector:0.8.1-pg17",
            # Docker's own init process: without one, PostgreSQL is process 1 and takes a health
            # probe that timed out for one of its own that crashed (seen under load).
            "init": True,
            "shm_size": "256m",
            "environment": ["POSTGRES_PASSWORD={secret:postgres}"],
            "volumes": ["bragnan-pgdata:/var/lib/postgresql/data"],
            "healthcheck": {
                "test": ["CMD", "pg_isready", "-h", "127.0.0.1", "-U", "postgres", "-d", "postgres"],
                "interval": "5s",
                "timeout": "3s",
                "retries": 30,
            },
        },
    },
    {
        "name": "init",
        "about": (
            "Runs once before the server, then stops: the vault master key (the platform's on the first "
            "start, kept afterwards) and the database's roles and extensions. Safe to run again."
        ),
        "spec": {
            "image": SERVER,
            "command": ["bragnan", "init"],
            "environment": [
                "POSTGRES_PASSWORD={secret:postgres}",
                "BRAGNAN_DB_OWNER_PASSWORD={secret:dbowner}",
                "BRAGNAN_MASTER_KEY={master_key}",
            ],
            "volumes": ["bragnan-secrets:/run/secrets/bragnan"],
            "depends_on": {"postgres": {"condition": "service_healthy"}},
            "restart": "no",
            **LOCKED,
            "healthcheck": {"disable": True},
        },
        "one_shot": True,
    },
    {
        "name": "api",
        "about": "The server. It applies the database migrations when it starts.",
        "spec": {
            "image": SERVER,
            "environment": [*SERVER_ENV, "BRAGNAN_TRUST_PROXY_HEADERS=true"],
            "volumes": SERVER_VOLUMES,
            "depends_on": {"init": {"condition": "service_completed_successfully"}},
            **LOCKED,
            "mem_limit": "1g",
            "pids_limit": 512,
        },
    },
    {
        "name": "worker",
        "about": "Background work: memory, tasks, automations, mail, indexing.",
        "spec": {
            "image": SERVER,
            "command": ["bragnan-worker"],
            # It lets what is under way finish for half a minute, then puts the rest back in its queue.
            "stop_grace_period": "45s",
            "environment": SERVER_ENV,
            "volumes": SERVER_VOLUMES,
            "depends_on": {"api": {"condition": "service_healthy"}},
            **LOCKED,
            "mem_limit": "2g",
            "pids_limit": 512,
            # It serves nothing: the image's check is the API's.
            "healthcheck": {"disable": True},
        },
    },
    {
        "name": "web",
        "about": "The web app: the platform's proxy sends your domain here.",
        "spec": {
            "image": image("bragnan-web"),
            "depends_on": {"api": {"condition": "service_healthy"}},
            **LOCKED,
            "tmpfs": ["/tmp", "/app/apps/web/.next/cache"],
            "mem_limit": "512m",
        },
        "exposed": 3000,
    },
    {
        "name": "clamav",
        "optional": "antivirus",
        "about": (
            "ClamAV checks every file added. It needs about 1.5 GB of memory, twice that while it reads "
            "new signatures, and downloads them on its first start."
        ),
        "spec": {
            "image": "clamav/clamav:1.5.5",
            "volumes": ["bragnan-clamav:/var/lib/clamav"],
            "security_opt": ["no-new-privileges:true"],
            "mem_limit": "4g",
            "pids_limit": 128,
        },
    },
    {
        "name": "voice",
        "optional": "voice",
        "about": "Speech to text and text to speech on this server (docs/operations/voice.md).",
        "spec": {
            "image": image("bragnan-voice"),
            "environment": ["VOICE_TOKEN={token:voice}"],
            "volumes": ["bragnan-voice-models:/var/lib/bragnan-voice"],
            **LOCKED,
            "mem_limit": "2g",
            "cpus": 2,
            "pids_limit": 128,
        },
    },
    {
        "name": "tunnels",
        "optional": "tunnels",
        "about": (
            "The WireGuard and Tailscale tunnels of the ways out (docs/operations/ways-out.md), in user "
            "space: no capability, no network device."
        ),
        "spec": {
            "image": image("bragnan-tunnels"),
            "environment": ["BRAGNAN_TUNNELS_TOKEN={token:tunnels}"],
            "volumes": ["bragnan-tunnels:/var/lib/bragnan-tunnels"],
            **LOCKED,
            "tmpfs": ["/tmp", "/run/bragnan-tunnels:uid=10001,gid=10001,mode=0700"],
            "mem_limit": "512m",
            "pids_limit": 512,
        },
    },
    {
        "name": "models",
        "optional": "models",
        "about": (
            "Models that run on this server, with LocalAI (docs/operations/local-models.md); an "
            "administrator chooses them in Bragnan. Give it a limit with BRAGNAN_LOCAL_MODELS_MEMORY "
            "(12g for example): without one it may use all the memory of the machine."
        ),
        "spec": {
            "image": "localai/localai:v5.3.0@sha256:251caca25f7544de6d276c6d0786aa5330a86cac471645899784218af3ffd862",
            # It starts as root to take its folders over, then runs as an unprivileged user.
            "cap_drop": ["ALL"],
            "cap_add": ["CHOWN", "DAC_OVERRIDE", "FOWNER", "SETGID", "SETUID"],
            "security_opt": ["no-new-privileges:true"],
            "environment": [
                "LOCALAI_API_KEY={token:models}",
                "LOCALAI_ADDRESS=:8080",
                'LOCALAI_GALLERIES=[{"name":"localai","url":"github:mudler/LocalAI/gallery/index.yaml@v5.3.0"}]',
                # Administration changes these five.
                "LOCALAI_MAX_ACTIVE_BACKENDS=1",
                "LOCALAI_WATCHDOG_IDLE=true",
                "LOCALAI_WATCHDOG_IDLE_TIMEOUT=15m",
                "LOCALAI_MEMORY_RECLAIMER=true",
                "LOCALAI_MEMORY_RECLAIMER_THRESHOLD=0.9",
                # What its models create is in the Files of whoever asked: its own copy goes after an hour.
                "LOCALAI_GENERATED_CONTENT_PATH=/tmp/generated",
                "LOCALAI_RECLAIM_OUTPUTS_ENABLED=true",
                "LOCALAI_RECLAIM_OUTPUTS_TTL=1h",
                "LOCALAI_ADDONS_ENABLED=false",
                "LOCALAI_CHATS_HOST_EXEC=off",
                "LOCALAI_DISABLE_CHATS=true",
                "LOCALAI_DISABLE_COLLECTIONS=true",
                "LOCALAI_DISABLE_MCP=true",
                "LOCALAI_DISABLE_METRICS_ENDPOINT=true",
                "LOCALAI_P2P_MODE=off",
            ],
            "volumes": [
                "bragnan-local-models:/models",
                "bragnan-local-models-engines:/backends",
                "bragnan-local-models-settings:/configuration",
                "bragnan-local-models-data:/data",
            ],
            "mem_limit": "${BRAGNAN_LOCAL_MODELS_MEMORY:-0}",
            "pids_limit": 4096,
        },
    },
    {
        "name": "sandbox",
        "optional": "sandbox",
        "about": (
            "The code sandbox (docs/operations/sandbox.md): each program runs in a container of its own, "
            "without network, under gVisor, which must be installed on the server first "
            "(install.sh host --sandbox). The only service that reaches the container engine; "
            "BRAGNAN_DOCKER_GID is the group of its socket, which that command prints."
        ),
        "spec": {
            "image": SERVER,
            "command": ["bragnan-sandbox"],
            "environment": [
                "BRAGNAN_SANDBOX_TOKEN={token:sandbox}",
                "BRAGNAN_SANDBOX_BIND=0.0.0.0:8095",
                # gVisor, unless runc is chosen explicitly (ADR-0044).
                "BRAGNAN_SANDBOX_RUNTIME=${BRAGNAN_SANDBOX_RUNTIME:-runsc}",
                "BRAGNAN_SANDBOX_IMAGE=" + image("bragnan-sandbox-runtime"),
                # Downloaded only when an administrator turns the feature on (ADR-0091).
                "BRAGNAN_SANDBOX_BROWSER_IMAGE=" + image("bragnan-sandbox-browser"),
                "BRAGNAN_SANDBOX_BUILD_IMAGE=" + image("bragnan-sandbox-build"),
                "BRAGNAN_SANDBOX_WORKSHOP_IMAGE=" + image("bragnan-sandbox-workshop"),
                # Internet access stays off until an administrator turns it on in the app, where they
                # also choose the sites.
                "BRAGNAN_SANDBOX_EGRESS_ALLOW=*",
            ],
            "group_add": ["${BRAGNAN_DOCKER_GID:-999}"],
            "volumes": ["/var/run/docker.sock:/var/run/docker.sock"],
            **LOCKED,
            "mem_limit": "256m",
            "pids_limit": 128,
            "healthcheck": {
                "test": ["CMD", "bragnan-sandbox", "check"],
                "interval": "15s",
                "timeout": "5s",
                "start_period": "120s",
                "retries": 5,
            },
        },
        # The OpenShip catalogue has no services that can be off.
        "platforms": ("coolify", "dokploy"),
    },
]

# --- The platforms ---------------------------------------------------------------------------

COOLIFY = {
    "public_url": "${SERVICE_URL_WEB}",
    "secret:postgres": "${SERVICE_PASSWORD_POSTGRES}",
    "secret:dbowner": "${SERVICE_PASSWORD_DBOWNER}",
    "master_key": "${SERVICE_REALBASE64_32_MASTERKEY}",
    "token:voice": "${SERVICE_PASSWORD_64_VOICE}",
    "token:models": "${SERVICE_PASSWORD_64_MODELS}",
    "token:sandbox": "${SERVICE_PASSWORD_64_SANDBOX}",
    "token:tunnels": "${SERVICE_PASSWORD_64_TUNNELS}",
}

# Dokploy: template.toml generates the values, Compose reads them.
DOKPLOY_ENV = {
    "public_url": ("BRAGNAN_PUBLIC_URL", "https://${main_domain}"),
    "secret:postgres": ("POSTGRES_SUPERUSER_PASSWORD", "${password:32}"),
    "secret:dbowner": ("BRAGNAN_DB_OWNER_PASSWORD", "${password:32}"),
    "master_key": ("BRAGNAN_MASTER_KEY", "${base64:32}"),
    "token:voice": ("BRAGNAN_VOICE_TOKEN", "${password:64}"),
    "token:models": ("BRAGNAN_LOCAL_MODELS_TOKEN", "${password:64}"),
    "token:sandbox": ("BRAGNAN_SANDBOX_TOKEN", "${password:64}"),
    "token:tunnels": ("BRAGNAN_TUNNELS_TOKEN", "${password:64}"),
}
DOKPLOY = {k: "${" + v[0] + "}" for k, v in DOKPLOY_ENV.items()}


def fill(text, values, platform):
    text = text.replace("{platform}", platform)
    for key, value in values.items():
        text = text.replace("{" + key + "}", value)
    if re.search(r"\{(secret|token):|\{(public_url|master_key|platform)\}", text):
        raise SystemExit(f"{platform}: a placeholder is left in {text!r}")
    return text


def filled(value, values, platform):
    if isinstance(value, str):
        return fill(value, values, platform)
    if isinstance(value, list):
        return [filled(v, values, platform) for v in value]
    if isinstance(value, dict):
        return {k: filled(v, values, platform) for k, v in value.items()}
    return value


def compose_services(platform, values):
    """The Compose services of Coolify or Dokploy, as (about, name, spec)."""
    out = []
    for svc in SERVICES:
        if platform not in svc.get("platforms", (platform,)):
            continue
        spec = filled(svc["spec"], values, platform)
        if svc.get("optional"):
            spec = {"profiles": [svc["optional"]], **spec}
        if platform == "coolify":
            if svc.get("exposed"):
                spec = {"image": spec["image"], "environment": [f"SERVICE_URL_WEB_{svc['exposed']}"], **spec}
            # Coolify adds the same restart policy, and counts a service that is off or done as down.
            if svc.get("optional") or svc.get("one_shot"):
                spec["exclude_from_hc"] = True
        elif "restart" not in spec:
            spec["restart"] = "unless-stopped"
        out.append((svc["about"], svc["name"], spec))
    return out


def volumes(services):
    names = []
    for _, _, spec in services:
        for v in spec.get("volumes", []):
            source = v.split(":", 1)[0]
            if not source.startswith(("/", ".")) and source not in names:
                names.append(source)
    return names


# --- YAML, written by hand so that it keeps its comments and needs no library -----------------

PLAIN = set("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_./-")


def scalar(v):
    if v is True:
        return "true"
    if v is False:
        return "false"
    if isinstance(v, int):
        return str(v)
    if v and set(v) <= PLAIN and v not in ("no", "yes", "on", "off", "true", "false", "null"):
        return v
    return json.dumps(v)


def flow(items):
    return "[" + ", ".join(scalar(i) for i in items) + "]"


def comment(text, indent):
    """Wraps a sentence into comment lines of at most 100 characters."""
    lines, line = [], ""
    for word in text.split():
        if line and len(indent) + 2 + len(line) + 1 + len(word) > 100:
            lines.append(line)
            line = word
        else:
            line = f"{line} {word}".strip()
    lines.append(line)
    return "".join(f"{indent}# {line}\n" for line in lines)


def yaml_value(key, value, indent):
    pad = "  " * indent
    if isinstance(value, dict):
        out = f"{pad}{key}:\n"
        for k, v in value.items():
            out += yaml_value(k, v, indent + 1)
        return out
    if isinstance(value, list):
        short = all(not isinstance(i, (dict, list)) for i in value) and len(flow(value)) + len(pad) + len(key) < 96
        if short and key not in ("environment", "volumes"):
            return f"{pad}{key}: {flow(value)}\n"
        return f"{pad}{key}:\n" + "".join(f"{pad}  - {scalar(i)}\n" for i in value)
    return f"{pad}{key}: {scalar(value)}\n"


def compose(services, header):
    out = header + "\nservices:\n"
    for i, (about, name, spec) in enumerate(services):
        if i:
            out += "\n"
        out += comment(about, "  ")
        out += yaml_value(name, spec, 1)
    out += "\nvolumes:\n" + "".join(f"  {v}:\n" for v in volumes(services))
    return out


GENERATED = "Written by scripts/platform-templates.py: change it there."

COOLIFY_HEADER = f"""# documentation: @DOCS_URL@/operations/platforms
# slogan: Your own intelligence: a private assistant with memory, files, tasks and apps, on your server.
# category: ai
# tags: ai,assistant,agent,llm,memory,self-hosted,privacy
# logo: svgs/bragnan.png
# port: 3000
#
# Bragnan for Coolify (docs/operations/platforms.md). Coolify generates the passwords, the tokens
# and the vault key (SERVICE_*). COMPOSE_PROFILES turns on the optional services: antivirus, voice,
# models, sandbox, tunnels, with commas between them. {GENERATED}
"""

DOKPLOY_HEADER = f"""# Bragnan for Dokploy (docs/operations/platforms.md). The values come from template.toml.
# COMPOSE_PROFILES turns on the optional services: antivirus, voice, models, sandbox,
# tunnels, with commas between them. {GENERATED}
"""


def coolify():
    services = compose_services("coolify", COOLIFY)
    return {"coolify/bragnan.yaml": compose(services, COOLIFY_HEADER)}


def dokploy():
    services = compose_services("dokploy", DOKPLOY)
    for _, name, spec in services:
        if name in ("api", "worker"):
            env = spec["environment"]
            at = env.index("BRAGNAN_PLATFORM=dokploy") + 1
            # Dokploy names the deployment; Bragnan finds its id with it.
            spec["environment"] = [*env[:at], "BRAGNAN_PLATFORM_APP=${APP_NAME:-}", *env[at:]]
    toml = (
        f"# {GENERATED}\n"
        '[variables]\nmain_domain = "${domain}"\n\n'
        "[config]\nmounts = []\n\n"
        '[[config.domains]]\nserviceName = "web"\nport = 3_000\nhost = "${main_domain}"\n\n'
        "[config.env]\n"
        'BRAGNAN_VERSION = "@VERSION@"\n'
        'COMPOSE_PROFILES = ""\n'
        + "".join(f'{name} = "{value}"\n' for name, value in DOKPLOY_ENV.values())
        + 'BRAGNAN_LOCAL_MODELS_MEMORY = ""\n'
        + 'BRAGNAN_DOCKER_GID = "999"\n'
        + 'BRAGNAN_SANDBOX_RUNTIME = "runsc"\n'
    )
    return {
        "dokploy/bragnan/docker-compose.yml": compose(services, DOKPLOY_HEADER),
        "dokploy/bragnan/template.toml": toml,
    }


# --- OpenShip ------------------------------------------------------------------------------

OPENSHIP_CONFIG = {
    "secret:postgres": ("POSTGRES_PASSWORD", "Database superuser password"),
    "secret:dbowner": ("BRAGNAN_DB_OWNER_PASSWORD", "Database password of Bragnan"),
}


def openship():
    """The catalogue format has no profiles, read-only file systems, capabilities or limits, and
    a dependency only orders the start: `init` stays up once done, and the API starts again until
    it is."""
    values = {"public_url": "{{publicUrl:web}}"}
    values.update({k: "{{config:" + v[0] + "}}" for k, v in OPENSHIP_CONFIG.items()})
    # It cannot generate a key in that format: `init` creates one in the volume. Without optional
    # services, nothing needs a token. An empty variable is left out.
    values.update({"master_key": "", "token:voice": "", "token:models": "", "token:sandbox": "", "token:tunnels": ""})
    services = []
    for svc in SERVICES:
        if svc.get("optional") or "openship" not in svc.get("platforms", ("openship",)):
            continue
        spec = filled(svc["spec"], values, "openship")
        env = {}
        for e in spec.get("environment", []):
            k, _, v = e.partition("=")
            if v == "" or k in ("BRAGNAN_VERSION", "BRAGNAN_PLATFORM_SERVICES", "BRAGNAN_LOCAL_MODELS_MEMORY"):
                continue
            env[k] = v
        out = {"name": svc["name"], "image": spec["image"].replace("${BRAGNAN_VERSION:-@VERSION@}", "@VERSION@")}
        if svc.get("exposed"):
            out.update({"exposed": True, "exposedPort": svc["exposed"]})
        if env:
            out["environment"] = env
        secret = [k for k, v in env.items() if "{{config:" in v]
        if secret:
            out["secretEnv"] = secret
        if spec.get("volumes"):
            out["volumes"] = [v.replace("bragnan-", "bragnan_", 1) for v in spec["volumes"]]
        if "command" in spec:
            command = spec["command"]
            if svc.get("one_shot"):
                command = [*command, "--stay"]
            out["commandArgv"] = command
        deps = list(spec.get("depends_on", {}))
        if deps:
            out["dependsOn"] = deps
        hc = spec.get("healthcheck")
        if hc and hc.get("disable"):
            out["healthcheck"] = {"disable": True}
        elif hc:
            out["healthcheck"] = {
                "test": hc["test"],
                **{k: hc[k] for k in ("interval", "timeout") if k in hc},
                **({"startPeriod": hc["start_period"]} if "start_period" in hc else {}),
                **({"retries": hc["retries"]} if "retries" in hc else {}),
            }
        if "shm_size" in spec:
            out["shmSize"] = 256 * 1024 * 1024
        out["restart"] = "unless-stopped"
        services.append(out)
    for s in services:
        # The variables the server gets from the secrets are declared secret too.
        if s["name"] in ("api", "worker"):
            s["secretEnv"] = ["DATABASE_URL"]
    app = {
        "$schema": "https://openship.io/app.schema.json",
        "available": False,
        "id": "bragnan",
        "name": "Bragnan",
        "description": (
            "Your own intelligence: a private assistant with memory, files, tasks, mail, voice and apps, "
            "on your server with the language models you choose."
        ),
        "kind": "template",
        "logo": "bragnan",
        "category": "ai",
        "tags": ["ai", "assistant", "agent", "self-hosted"],
        "framework": "docker-compose",
        "minEngine": "0.9.2",
        "minResources": {"memoryMb": 2048, "cpuCores": 2},
        "services": services,
        "configFields": [
            {"key": key, "service": "init", "label": label, "generate": "secret", "secret": True}
            for key, label in OPENSHIP_CONFIG.values()
        ],
        "endpoints": [
            {"service": "web", "port": 3000, "label": "Bragnan", "kind": "http", "required": True, "scope": "public"}
        ],
        "connection": {
            "title": "Create the first administrator",
            "guide": {
                "intro": (
                    "Open the one-time setup link printed in the logs of the api service (your address followed "
                    "by /setup#token=) to create the first administrator. For a new link, run `bragnan admin "
                    "bootstrap-token` in the api service."
                )
            },
            "outputs": [
                {"id": "app", "label": "Bragnan", "source": "publicUrl:web", "kind": "url", "recommended": True}
            ],
        },
    }
    return {"openship/bragnan.json": json.dumps(app, indent=2, ensure_ascii=False) + "\n"}


def main():
    check = sys.argv[1:] == ["--check"]
    if sys.argv[1:] not in ([], ["--check"]):
        raise SystemExit(__doc__)
    files = {**coolify(), **dokploy(), **openship()}
    stale = []
    for rel, text in files.items():
        path = OUT / rel
        if path.exists() and path.read_text() == text:
            continue
        if check:
            stale.append(rel)
        else:
            path.write_text(text)
            print(f"wrote deploy/platforms/{rel}")
    if stale:
        raise SystemExit(
            "These templates differ from scripts/platform-templates.py: run it and commit them:\n  "
            + "\n  ".join(stale)
        )


if __name__ == "__main__":
    main()
