//! Bragnan without containers (ADR-0262): the services of `compose.yml` as units of systemd.
//!
//! A version is one folder with everything it needs, taken from the published images: programs, libraries,
//! PostgreSQL. Each service sees that folder as its whole machine (`RootDirectory=`), with its data and its
//! secrets bound at the places `compose.yml` gives them. `compose.yml` stays the only list of what a service is
//! given: Compose renders it, which needs no container engine, and this module writes what comes out as units.
//!
//! The names of `compose.yml` (`postgres`, `api`…) are kept: a hosts file of its own gives each an address of the
//! loopback, where nothing but this machine reaches it. What stays a container (the sandbox, the voice…) runs on
//! Podman and is reached the same way.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// A word given to `systemd-run`, so that it arrives as it is: systemd puts variables of its own in place of `$NAME` and
/// `${...}`, and nothing where it has none, before the program sees them.
#[must_use]
pub fn as_it_is(word: &str) -> String {
    word.replace('$', "$$")
}

/// What runs without a container, in the order it starts.
pub const CORE: [&str; 5] = ["postgres", "api", "worker", "web", "manager"];

/// Every other service, with the port it answers on. What asks nothing of the others is only published on the
/// loopback; the rest is in [`ON_THE_MACHINE`].
const PUBLISHED: [(&str, u16); 7] = [
    ("sandbox", 8095),
    ("voice", 8096),
    ("tunnels", 8098),
    ("models", 8080),
    ("antivirus", 3310),
    ("signal", 8080),
    ("relaynest-api", 3333),
];

/// Services that call the web app: a container cannot reach the machine's loopback, so they have its network.
const ON_THE_MACHINE: [&str; 3] = ["caddy", "way-in-tailscale", "way-in-cloudflare"];
/// The same for the search engine, which goes out through the worker for a person who has a way out (ADR-0137). It
/// answers at its own address alone.
const SEARCH: &str = "search";

/// The accounts of the machine the services run as, and what they are called inside.
pub const DATABASE_USER: &str = "bragnan-db";
pub const SERVER_USER: &str = "bragnan";
pub const WEB_USER: &str = "bragnan-web";

/// Where the install is, and which one it is.
#[derive(Debug, Clone)]
pub struct Place {
    /// The install's folder.
    pub dir: PathBuf,
    /// `COMPOSE_PROJECT_NAME`: the first word of the units' names.
    pub project: String,
    /// The version that runs: the name of its folder.
    pub version: String,
}

impl Place {
    /// The folder of the version, which a service sees as its whole machine.
    pub fn root(&self) -> PathBuf {
        self.dir.join("versions").join(&self.version)
    }

    pub fn data(&self, volume: &str) -> PathBuf {
        self.dir.join("data").join(volume)
    }

    /// Where the environment of the units and the files they see as their own `/etc` are.
    pub fn units_dir(&self) -> PathBuf {
        self.dir.join("native")
    }

    pub fn unit(&self, service: &str) -> String {
        format!("{}-{service}.service", self.project)
    }

    /// The address of a service: the same for an install each time, another for each install of the machine.
    pub fn address(&self, service: &str) -> String {
        let net = self
            .project
            .bytes()
            .fold(7u32, |n, b| n.wrapping_mul(31).wrapping_add(u32::from(b)))
            % 250;
        let host = CORE
            .iter()
            .copied()
            .chain(PUBLISHED.iter().map(|(n, _)| *n))
            .chain([SEARCH])
            .position(|n| n == service)
            .map_or(1, |i| i + 2);
        format!("127.83.{net}.{host}")
    }

    /// The hosts file every service sees.
    pub fn hosts(&self) -> String {
        let mut out = String::from("127.0.0.1 localhost\n::1 localhost\n");
        for name in CORE
            .iter()
            .chain(PUBLISHED.iter().map(|(n, _)| n))
            .chain([&SEARCH])
        {
            let _ = writeln!(out, "{} {name}", self.address(name));
        }
        out
    }
}

/// One service, ready to be written down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    pub service: String,
    /// The text of its unit.
    pub text: String,
    /// Its environment, for `EnvironmentFile=`: it holds passwords, only root reads it.
    pub environment: String,
}

/// The units of the services that run without a container, from what `docker compose config --format json` says.
pub fn units(place: &Place, config: &Value) -> Result<Vec<Unit>, String> {
    CORE.into_iter()
        .filter(|s| !config["services"][*s].is_null())
        .map(|s| unit(place, s, &config["services"][s]))
        .collect()
}

fn unit(place: &Place, service: &str, said: &Value) -> Result<Unit, String> {
    let mut env = environment(said)?;
    let address = place.address(service);
    for value in env.values_mut() {
        // Everything of the machine is open to its neighbours: only the service's own address.
        if let Some(port) = value.strip_prefix("0.0.0.0:") {
            *value = format!("{address}:{port}");
        }
    }
    let mut lines = vec![
        "# Written by Bragnan's installer from compose.yml: it is written again at each start.".to_owned(),
        "[Unit]".into(),
        format!("Description=Bragnan: {service} ({})", place.project),
        "Wants=network-online.target".into(),
        format!("PartOf={}.target", place.project),
        // Started again after a failure, but not for ever: after that, it waits for somebody.
        "StartLimitIntervalSec=900".into(),
        "StartLimitBurst=20".into(),
    ];
    let after = match service {
        "api" => "postgres",
        "worker" | "web" => "api",
        _ => "",
    };
    lines.push(if after.is_empty() {
        "After=network-online.target".into()
    } else {
        format!("After=network-online.target {}", place.unit(after))
    });
    lines.extend(["".into(), "[Service]".into()]);
    let environment_file = place.units_dir().join(format!("{service}.env"));
    lines.push(format!("EnvironmentFile={}", path(&environment_file)?));
    lines.extend(["Restart=always".into(), "RestartSec=5".into()]);
    if let Some(bytes) = number(&said["mem_limit"]) {
        lines.push(format!("MemoryMax={bytes}"));
    }
    if let Some(n) = number(&said["pids_limit"]) {
        lines.push(format!("TasksMax={n}"));
    }
    if service == "manager" {
        // It runs the installer, which is the machine's business: no folder of its own around it.
        let program = path(&place.root().join("usr/local/bin/bragnan-native"))?;
        env.insert("BRAGNAN_MANAGER_NATIVE".into(), "1".into());
        env.insert("BRAGNAN_MANAGER_LAUNCHER".into(), program);
        // `docker` there is Podman, when it is here.
        env.insert(
            "PATH".into(),
            format!(
                "{}:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
                path(&place.units_dir().join("bin"))?
            ),
        );
        lines.push(format!(
            "ExecStart={}",
            path(&place.root().join("usr/local/bin/bragnan-native"))?
        ));
        // What it starts by itself (a job) is a unit of its own.
        lines.push("KillMode=mixed".into());
    } else {
        lines.extend(inside(place, service, said, &mut env)?);
    }
    lines.extend([
        "".into(),
        "[Install]".into(),
        format!("WantedBy={}.target", place.project),
        "".into(),
    ]);
    Ok(Unit {
        service: service.into(),
        text: lines.join("\n"),
        environment: env_file(&env)?,
    })
}

/// What a service of the version's folder is allowed, and what it sees.
fn inside(
    place: &Place,
    service: &str,
    said: &Value,
    env: &mut BTreeMap<String, String>,
) -> Result<Vec<String>, String> {
    let own = place.units_dir();
    let mut lines = vec![
        format!("RootDirectory={}", path(&place.root())?),
        "MountAPIVFS=yes".into(),
        "BindReadOnlyPaths=-/etc/resolv.conf:/etc/resolv.conf".into(),
    ];
    for file in ["hosts", "passwd", "group"] {
        lines.push(format!(
            "BindReadOnlyPaths={}:/etc/{file}",
            path(&own.join(file))?
        ));
    }
    for v in said["volumes"].as_array().into_iter().flatten() {
        let (Some(source), Some(target)) = (v["source"].as_str(), v["target"].as_str()) else {
            continue;
        };
        if target == "/docker-entrypoint-initdb.d" {
            continue; // The database image's own way; its script is in the version's folder.
        }
        let from = if v["type"] == "volume" {
            place.data(source)
        } else {
            PathBuf::from(source)
        };
        let how = if v["read_only"] == true {
            "BindReadOnlyPaths"
        } else {
            "BindPaths"
        };
        lines.push(format!("{how}={}:{}", path(&from)?, path(Path::new(target))?));
    }
    // What `read_only`, `cap_drop` and `no-new-privileges` are in compose.yml, and a little more.
    lines.extend(
        [
            "ProtectSystem=strict",
            "ProtectHome=yes",
            "PrivateTmp=yes",
            "PrivateDevices=yes",
            "NoNewPrivileges=yes",
            "CapabilityBoundingSet=",
            "AmbientCapabilities=",
            "ProtectKernelTunables=yes",
            "ProtectKernelModules=yes",
            "ProtectKernelLogs=yes",
            "ProtectControlGroups=yes",
            "ProtectClock=yes",
            "ProtectHostname=yes",
            "ProtectProc=invisible",
            "RestrictNamespaces=yes",
            "RestrictSUIDSGID=yes",
            "RestrictRealtime=yes",
            "LockPersonality=yes",
            "RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6 AF_NETLINK",
            "SystemCallArchitectures=native",
            "SystemCallFilter=@system-service",
            "SystemCallErrorNumber=EPERM",
            "UMask=0077",
        ]
        .map(str::to_owned),
    );
    let (user, start) = match service {
        "postgres" => {
            let run = format!("{}-db", place.project);
            lines.push(format!("RuntimeDirectory={run}"));
            lines.push(format!("BindPaths=/run/{run}:/run/postgresql"));
            lines.push("KillSignal=SIGINT".into()); // Its quick and clean stop.
            lines.push("TimeoutStartSec=300".into());
            lines.push("TimeoutStopSec=120".into());
            env.insert("BRAGNAN_ADDRESS".into(), place.address(service));
            (DATABASE_USER, "/usr/local/share/bragnan/native-database.sh")
        }
        "web" => {
            // One port is for people; the way in and the certificate reach it at its own address as well.
            let port = &said["ports"][0];
            env.insert(
                "PORT".into(),
                text(&port["published"]).unwrap_or_else(|| "3000".into()),
            );
            env.insert(
                "HOSTNAME".into(),
                text(&port["host_ip"]).unwrap_or_else(|| "0.0.0.0".into()),
            );
            env.insert("NODE_ENV".into(), "production".into());
            env.insert("NEXT_TELEMETRY_DISABLED".into(), "1".into());
            lines.push("WorkingDirectory=/app".into());
            lines.push("TemporaryFileSystem=/app/apps/web/.next/cache:mode=1777".into());
            (WEB_USER, "/usr/local/bin/node apps/web/server.js")
        }
        _ => {
            env.insert("BRAGNAN_SEARCH_RELAY_ADDR".into(), place.address("worker"));
            env.insert(
                "ORT_DYLIB_PATH".into(),
                "/usr/local/lib/onnxruntime/libonnxruntime.so".into(),
            );
            if service == "worker" {
                // It lets what is under way finish for half a minute.
                lines.push("TimeoutStopSec=45".into());
                (SERVER_USER, "/usr/local/lib/bragnan/bragnan-worker")
            } else {
                (SERVER_USER, "/usr/local/lib/bragnan/bragnan-api")
            }
        }
    };
    lines.push(format!("User={user}"));
    lines.push(format!("Group={user}"));
    lines.push(format!("ExecStart={start}"));
    Ok(lines)
}

/// The variables of a service, without those that are empty: an unset one means the same to every program of
/// Bragnan, and a line less to read. Compose writes a dollar twice.
fn environment(said: &Value) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for (k, v) in said["environment"].as_object().into_iter().flatten() {
        if let Some(v) = text(v).filter(|v| !v.is_empty()) {
            out.insert(k.clone(), v.replace("$$", "$"));
        }
    }
    Ok(out)
}

/// An `EnvironmentFile=`: each value between quotes, with what systemd reads in them escaped.
fn env_file(env: &BTreeMap<String, String>) -> Result<String, String> {
    let mut out = String::new();
    for (k, v) in env {
        if v.contains(['\n', '\r', '\0']) {
            return Err(format!("{k} is on several lines"));
        }
        let mut quoted = String::with_capacity(v.len());
        for c in v.chars() {
            if matches!(c, '"' | '\\' | '$' | '`') {
                quoted.push('\\');
            }
            quoted.push(c);
        }
        let _ = writeln!(out, "{k}=\"{quoted}\"");
    }
    Ok(out)
}

/// A path as a unit reads it. What would mean something else to systemd is refused, not escaped.
fn path(p: &Path) -> Result<String, String> {
    let s = p.to_str().ok_or("a path is not text")?;
    if s.starts_with('/')
        && !s.contains(|c: char| c.is_whitespace() || matches!(c, ':' | '%' | '"' | '\'' | '\\'))
    {
        Ok(s.to_owned())
    } else {
        Err(format!(
            "{s}: without containers, the folder's name has no space and none of : % \" ' \\"
        ))
    }
}

fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn number(v: &Value) -> Option<u64> {
    text(v)?.parse().ok().filter(|n| *n > 0)
}

/// What Compose is told on top of `compose.yml`, for what stays in containers: the services that run without one
/// never start there, the others are reached on the machine alone.
pub fn override_file(place: &Place) -> String {
    let mut out = String::from("# Written by Bragnan's installer (ADR-0262).\nservices:\n");
    for name in CORE {
        let _ = writeln!(out, "  {name}:\n    profiles: !override [without-containers]");
    }
    for (name, port) in PUBLISHED {
        let _ = writeln!(
            out,
            "  {name}:\n    ports: [\"{}:{port}:{port}\"]",
            place.address(name)
        );
    }
    for name in ON_THE_MACHINE {
        let _ = writeln!(
            out,
            "  {name}:\n    network_mode: host\n    networks: !reset null\n    ports: !reset []\n    depends_on: !reset {{}}\n    extra_hosts: [\"web:{}\"]",
            place.address("web")
        );
    }
    let _ = writeln!(
        out,
        "  {SEARCH}:\n    network_mode: host\n    networks: !reset null\n    extra_hosts: [\"worker:{}\"]\n    environment:\n      GRANIAN_HOST: {at}\n    healthcheck:\n      test: [\"CMD\", \"wget\", \"-q\", \"-O\", \"/dev/null\", \"http://{at}:8080/healthz\"]",
        place.address("worker"),
        at = place.address(SEARCH),
    );
    out
}

/// The target that starts all of it with the machine.
pub fn target(place: &Place) -> String {
    format!(
        "# Written by Bragnan's installer.\n[Unit]\nDescription=Bragnan ({})\n\n[Install]\nWantedBy=multi-user.target\n",
        place.project
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;

    fn place() -> Place {
        Place {
            dir: "/opt/bragnan".into(),
            project: "bragnan".into(),
            version: "1.2.3".into(),
        }
    }

    fn config() -> Value {
        json!({ "services": {
            "postgres": {
                "environment": { "BRAGNAN_DB_OWNER_PASSWORD": "a$$b\"c" },
                "volumes": [
                    { "type": "volume", "source": "pgdata", "target": "/var/lib/postgresql/data" },
                    { "type": "bind", "source": "/opt/bragnan/initdb", "target": "/docker-entrypoint-initdb.d", "read_only": true },
                ],
            },
            "api": {
                "environment": { "BRAGNAN_BIND_ADDR": "0.0.0.0:8080", "BRAGNAN_METRICS_ENABLED": "false", "EMPTY": "", "NONE": null },
                "mem_limit": "1073741824", "pids_limit": 512,
                "volumes": [
                    { "type": "volume", "source": "objects", "target": "/var/lib/bragnan" },
                    { "type": "bind", "source": "/opt/bragnan/secrets", "target": "/run/secrets/bragnan", "read_only": true },
                ],
            },
            "web": { "ports": [{ "host_ip": "127.0.0.1", "target": 3000, "published": "4000" }] },
            "sandbox": {},
        }})
    }

    fn of(service: &str) -> Unit {
        units(&place(), &config())
            .unwrap()
            .into_iter()
            .find(|u| u.service == service)
            .unwrap()
    }

    #[test]
    fn only_what_compose_names_and_runs_without_a_container_has_a_unit() {
        let names: Vec<_> = units(&place(), &config())
            .unwrap()
            .into_iter()
            .map(|u| u.service)
            .collect();
        assert_eq!(names, ["postgres", "api", "web"]);
    }

    #[test]
    fn a_service_sees_its_version_its_data_and_its_secrets_and_nothing_else() {
        let api = of("api").text;
        for line in [
            "RootDirectory=/opt/bragnan/versions/1.2.3",
            "BindPaths=/opt/bragnan/data/objects:/var/lib/bragnan",
            "BindReadOnlyPaths=/opt/bragnan/secrets:/run/secrets/bragnan",
            "MemoryMax=1073741824",
            "TasksMax=512",
            "User=bragnan",
            "CapabilityBoundingSet=",
            "NoNewPrivileges=yes",
            "After=network-online.target bragnan-postgres.service",
        ] {
            assert!(api.lines().any(|l| l == line), "{line}\n{api}");
        }
        assert!(!of("postgres").text.contains("initdb"));
    }

    #[test]
    fn nothing_listens_for_the_network_but_what_was_asked() {
        let place = place();
        let api = of("api").environment;
        assert!(api.contains(&format!("BRAGNAN_BIND_ADDR=\"{}:8080\"", place.address("api"))));
        assert!(!api.contains("EMPTY") && !api.contains("NONE"));
        let web = of("web").environment;
        assert!(web.contains("PORT=\"4000\"") && web.contains("HOSTNAME=\"127.0.0.1\""));
    }

    #[test]
    fn a_password_comes_out_as_it_was() {
        assert!(
            of("postgres")
                .environment
                .contains(r#"BRAGNAN_DB_OWNER_PASSWORD="a\$b\"c""#)
        );
        let lines = BTreeMap::from([("A".to_owned(), "one\ntwo".to_owned())]);
        assert!(env_file(&lines).is_err());
    }

    #[test]
    fn a_folder_systemd_would_read_otherwise_is_refused() {
        for bad in ["/opt/my bragnan", "/opt/a%b", "/opt/a:b", "relative"] {
            let place = Place {
                dir: bad.into(),
                ..place()
            };
            assert!(units(&place, &config()).is_err(), "{bad}");
        }
    }

    #[test]
    fn every_service_has_an_address_of_its_own() {
        let place = place();
        let mut all: Vec<_> = CORE
            .iter()
            .chain(PUBLISHED.iter().map(|(n, _)| n))
            .map(|n| place.address(n))
            .collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), CORE.len() + PUBLISHED.len());
        let other = Place {
            project: "bragnan-b".into(),
            ..place.clone()
        };
        assert_ne!(other.address("api"), place.address("api"));
    }

    /// A service added to compose.yml is sorted here: without a container, published, or on the machine.
    #[test]
    fn every_service_of_compose_is_known() {
        let compose = include_str!("../../../deploy/compose/compose.yml");
        let services = compose.split_once("\nservices:\n").unwrap().1;
        let services = services.split("\nnetworks:\n").next().unwrap();
        let services = services.split("\nvolumes:\n").next().unwrap();
        // They are on a network of their own, and only RelayNest calls them.
        let among_themselves = ["relaynest-postgres", "relaynest-redis", "relaynest-worker"];
        for line in services.lines() {
            let Some(name) = line.strip_prefix("  ").and_then(|l| l.strip_suffix(':')) else {
                continue;
            };
            if name.starts_with([' ', '#']) {
                continue;
            }
            assert!(
                CORE.contains(&name)
                    || PUBLISHED.iter().any(|(n, _)| *n == name)
                    || ON_THE_MACHINE.contains(&name)
                    || name == SEARCH
                    || among_themselves.contains(&name),
                "{name} is in compose.yml: say in native.rs how it runs without Docker"
            );
        }
    }
}
