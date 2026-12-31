//! What the installer asks of an install without containers (ADR-0262), in the words it uses with Compose:
//! `bragnan-manager native --dir DIR up -d`, `ps -q`, `exec -T postgres psql …`. The services that have a unit are
//! handled here; the others are handed to Compose, on Podman.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, chown};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::native::{
    CORE, DATABASE_USER, Place, SERVER_USER, Unit, WEB_USER, as_it_is, override_file, target, units,
};

const SYSTEMD: &str = "/etc/systemd/system";
/// Compose, in the folder of a version: it renders `compose.yml` without a container engine.
const COMPOSE: &str = "usr/local/libexec/docker/cli-plugins/docker-compose";
/// The name the manager knows the container engine by. Without Podman, there is nothing to ask.
const ENGINE: &str = "#!/bin/sh\n\
    # Written by Bragnan's installer: Podman, for the parts that stay in containers.\n\
    export PODMAN_COMPOSE_WARNING_LOGS=false\n\
    exec podman \"$@\"\n";
/// How long the service another one needs may take to answer. A database that puts itself back takes its time.
const READY: Duration = Duration::from_secs(300);
/// A service that does not answer this long after its start is not well.
const STARTING: Duration = Duration::from_secs(120);

type Done = Result<i32, String>;

/// Runs one command, and gives the status to end with.
pub fn run(args: &[String]) -> Done {
    const USAGE: &str = "usage: bragnan-manager native --dir DIR [--profile NAME]... COMMAND";
    let mut args = args.iter().map(String::as_str);
    let (Some("--dir"), Some(dir)) = (args.next(), args.next()) else {
        return Err(USAGE.into());
    };
    let mut profiles = Vec::new();
    let what = loop {
        match args.next() {
            Some("--profile") => profiles.push(args.next().ok_or(USAGE)?.to_owned()),
            Some(what) => break what,
            None => return Err(USAGE.into()),
        }
    };
    let rest: Vec<&str> = args.collect();
    let here = Here::open(Path::new(dir), profiles)?;
    match what {
        "prepare" => here.prepare().map(|()| 0),
        "up" => here.up(&rest),
        "ps" => here.ps(&rest),
        "health" => here.health(&rest),
        "exec" => here.exec(&rest),
        "logs" => here.logs(&rest),
        "restart" => here.restart(&rest),
        "stop" => here.stop(&rest),
        "rm" => here.rm(&rest),
        "down" => here.down(&rest),
        "run" => here.run(&rest),
        // Everything else is about images and containers: only the others have some.
        _ => here.compose_if_any(what, &rest),
    }
}

struct Here {
    place: Place,
    /// Asked for this command, on top of those of the settings.
    profiles: Vec<String>,
    config: Value,
}

/// The options a command was given, and the services it names.
struct Asked<'a> {
    options: Vec<&'a str>,
    services: Vec<&'a str>,
}

/// Options that are followed by a value.
const WITH_VALUE: [&str; 6] = ["--pull", "--policy", "--tail", "-n", "--timeout", "--except"];

fn asked<'a>(args: &[&'a str]) -> Asked<'a> {
    let (mut options, mut services) = (Vec::new(), Vec::new());
    let mut value = false;
    for a in args {
        if value || a.starts_with('-') {
            value = !value && WITH_VALUE.contains(a);
            options.push(*a);
        } else {
            services.push(*a);
        }
    }
    Asked { options, services }
}

impl Here {
    fn open(dir: &Path, profiles: Vec<String>) -> Result<Self, String> {
        let env = std::fs::read_to_string(dir.join(".env"))
            .map_err(|e| format!("{}: {e}", dir.join(".env").display()))?;
        let setting = |key| crate::install::setting_in(&env, key);
        let place = Place {
            dir: dir.to_owned(),
            project: setting("COMPOSE_PROJECT_NAME").unwrap_or_else(|| "bragnan".into()),
            version: setting("BRAGNAN_VERSION").ok_or("the settings name no version")?,
        };
        let out = Command::new(place.root().join(COMPOSE))
            .args(["-f", "compose.yml"])
            .args(profiles.iter().flat_map(|p| ["--profile", p]))
            .args(["config", "--format", "json"])
            .current_dir(dir)
            .output()
            .map_err(|e| format!("version {} is not complete: {e}", place.version))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
        }
        let config = serde_json::from_slice(&out.stdout).map_err(|e| format!("compose.yml: {e}"))?;
        Ok(Self {
            place,
            profiles,
            config,
        })
    }

    /// The services that have a unit, among those named, or all of them, in the order they start.
    fn core(&self, named: &[&str]) -> Vec<&'static str> {
        CORE.into_iter()
            .filter(|s| !self.config["services"][*s].is_null())
            .filter(|s| named.is_empty() || named.contains(s))
            .collect()
    }

    /// The services that stay containers, the same way.
    fn others(&self, named: &[&str]) -> Vec<String> {
        self.config["services"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, _)| name)
            .filter(|n| !CORE.contains(&n.as_str()))
            .filter(|n| named.is_empty() || named.contains(&n.as_str()))
            .cloned()
            .collect()
    }

    fn compose(&self, command: &str, options: &[&str], services: &[String]) -> Command {
        // Podman, by its own name here: a Docker of the machine is somebody else's.
        let mut c = Command::new(self.place.units_dir().join("bin/docker"));
        c.current_dir(&self.place.dir)
            .args(["compose", "-f", "compose.yml", "-f"])
            .arg(self.place.units_dir().join("compose.override.yml"))
            .args(self.profiles.iter().flat_map(|p| ["--profile", p]))
            .arg(command)
            .args(options)
            .args(services);
        c
    }

    fn compose_if_any(&self, command: &str, args: &[&str]) -> Done {
        let a = asked(args);
        let others = self.others(&a.services);
        if others.is_empty() {
            return Ok(0);
        }
        self.write_override()?;
        status(&mut self.compose(command, &a.options, &others))
    }

    fn write_override(&self) -> Result<(), String> {
        let own = self.place.units_dir();
        folder(&own, 0o755, None)?;
        folder(&own.join("bin"), 0o755, None)?;
        write(&own.join("bin/docker"), ENGINE, 0o755)?;
        let file = own.join("compose.override.yml");
        write(&file, &override_file(&self.place), 0o644).map(|_| ())
    }

    // ── Starting ──

    fn up(&self, args: &[&str]) -> Done {
        let a = asked(args);
        let (core, others) = (self.core(&a.services), self.others(&a.services));
        self.prepare()?;
        let all = units(&self.place, &self.config)?;
        let mut changed = false;
        for u in &all {
            changed |= write(
                &Path::new(SYSTEMD).join(self.place.unit(&u.service)),
                &u.text,
                0o644,
            )?;
            write(&self.environment_of(&u.service), &u.environment, 0o600)?;
        }
        let whole = format!("{}.target", self.place.project);
        changed |= write(&Path::new(SYSTEMD).join(&whole), &target(&self.place), 0o644)?;
        changed |= self.forget_units_of_others(&all)?;
        if changed {
            systemctl(&["daemon-reload"])?;
        }
        let names: Vec<String> = all.iter().map(|u| self.place.unit(&u.service)).collect();
        let mut enable = vec!["enable", "--quiet", whole.as_str()];
        enable.extend(names.iter().map(String::as_str));
        systemctl(&enable)?;
        for service in core {
            let Some(unit) = all.iter().find(|u| u.service == service) else {
                continue;
            };
            if service == "api" || service == "worker" || service == "web" {
                let needed = if service == "api" { "postgres" } else { "api" };
                self.wait_for(needed)?;
            }
            self.start(unit, a.options.contains(&"--force-recreate"))?;
        }
        if others.is_empty() {
            return Ok(0);
        }
        self.write_override()?;
        // Everything it depends on has a unit, or is named here.
        status(&mut self.compose("up", &a.options, &others))
    }

    /// Starts a service, again when what it is given changed since it was started.
    fn start(&self, unit: &Unit, again: bool) -> Result<(), String> {
        let name = self.place.unit(&unit.service);
        let mark = self.place.units_dir().join(format!("{}.started", unit.service));
        let now = Sha256::digest(format!("{}\n{}", unit.text, unit.environment))
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let same = std::fs::read_to_string(&mark).is_ok_and(|was| was == now);
        // One that gave up is tried again: somebody asks.
        let _ = systemctl(&["reset-failed", &name]);
        // The manager runs the job that updates it: it is put back at the end of that job, by itself.
        let how = if again || !same { "restart" } else { "start" };
        println!(
            " Service {name} {}",
            if how == "start" { "Running" } else { "Starting" }
        );
        systemctl(&[how, &name])?;
        write(&mark, &now, 0o600).map(|_| ())
    }

    fn wait_for(&self, service: &str) -> Result<(), String> {
        let until = Instant::now() + READY;
        loop {
            let (state, health) = self.state(service);
            if state == "running" && health == "healthy" {
                return Ok(());
            }
            if state == "exited" {
                return Err(format!("{service} does not start: {}", self.place.unit(service)));
            }
            if Instant::now() > until {
                return Err(format!("{service} does not answer"));
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// The folders, the accounts and the files the units name.
    fn prepare(&self) -> Result<(), String> {
        let database = account(DATABASE_USER, None)?;
        // The files of an install belong to 10001 in the containers: the same number when it is free.
        let server = account(SERVER_USER, Some(10001))?;
        let web = account(WEB_USER, None)?;
        let own = self.place.units_dir();
        folder(&own, 0o755, None)?;
        folder(&self.place.dir.join("data"), 0o711, None)?;
        folder(&self.place.data("pgdata"), 0o700, Some(database))?;
        folder(&self.place.data("objects"), 0o750, Some(server))?;
        write(&own.join("hosts"), &self.place.hosts(), 0o644)?;
        let people = [("postgres", database), ("bragnan", server), ("node", web)];
        let mut passwd = String::from("root:x:0:0:root:/:/bin/sh\n");
        let mut group = String::from("root:x:0:\n");
        for (name, (uid, gid)) in people {
            passwd.push_str(&format!("{name}:x:{uid}:{gid}::/:/bin/sh\n"));
            group.push_str(&format!("{name}:x:{gid}:\n"));
        }
        write(&own.join("passwd"), &passwd, 0o644)?;
        write(&own.join("group"), &group, 0o644)?;
        self.write_override()
    }

    /// Units of this install that compose.yml does not name any more, or not with these settings.
    fn forget_units_of_others(&self, all: &[Unit]) -> Result<bool, String> {
        let mut gone = false;
        for service in CORE {
            if !all.iter().any(|u| u.service == service) {
                gone |= self.forget(service)?;
            }
        }
        Ok(gone)
    }

    fn environment_of(&self, service: &str) -> PathBuf {
        self.place.units_dir().join(format!("{service}.env"))
    }

    // ── What runs ──

    /// `running`, `restarting` or `exited`, and `healthy`, `starting`, `unhealthy` or `none`.
    fn state(&self, service: &str) -> (&'static str, &'static str) {
        let said = properties(&self.place.unit(service));
        let is = |k: &str| said.get(k).map_or("", String::as_str);
        let state = match (is("ActiveState"), is("SubState")) {
            ("active" | "reloading", _) => "running",
            ("activating", "auto-restart" | "auto-restart-queued") => "restarting",
            ("activating" | "deactivating", _) => "running",
            _ => "exited",
        };
        if service == "worker" || state != "running" {
            return (state, "none");
        }
        if self.answers(service) {
            return (state, "healthy");
        }
        let since = is("ActiveEnterTimestampMonotonic").parse::<u64>().unwrap_or(0) / 1_000_000;
        let young = uptime().saturating_sub(since) < STARTING.as_secs();
        (state, if young { "starting" } else { "unhealthy" })
    }

    fn answers(&self, service: &str) -> bool {
        let at = |s: &str, port: u16| format!("{}:{port}", self.place.address(s));
        match service {
            "postgres" => self
                // At its address: while it makes its database, the first time, it answers at its socket only.
                .inside(
                    "postgres",
                    &["pg_isready", "-q", "-h", &self.place.address("postgres")],
                )
                .is_ok_and(|mut c| {
                    // Said again a moment later: right after its start, it is not in its folder yet.
                    c.stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()
                        .is_ok_and(|s| s.success())
                }),
            "api" => answers_200(&at("api", 8080), "/readyz"),
            "manager" => answers_200(&at("manager", 8097), "/healthz"),
            "web" => {
                let port = &self.config["services"]["web"]["ports"][0];
                let host = match port["host_ip"].as_str() {
                    None | Some("" | "0.0.0.0" | "::") => "127.0.0.1",
                    Some(h) => h,
                };
                answers_200(
                    &format!("{host}:{}", port["published"].as_str().unwrap_or("3000")),
                    "/login",
                )
            }
            _ => true,
        }
    }

    fn ps(&self, args: &[&str]) -> Done {
        let a = asked(args);
        let has = |c: char| {
            a.options
                .iter()
                .any(|o| o.starts_with('-') && !o.starts_with("--") && o.contains(c))
        };
        let (quiet, stopped) = (has('q'), has('a'));
        for service in self.core(&a.services) {
            let (state, health) = self.state(service);
            if state == "exited" && !stopped {
                continue;
            }
            if quiet {
                println!("{}", self.place.unit(service));
            } else {
                println!("{:<40} {state:<12} {health}", self.place.unit(service));
            }
        }
        let others = self.others(&a.services);
        if others.is_empty() {
            return Ok(0);
        }
        self.write_override()?;
        status(&mut self.compose("ps", &a.options, &others))
    }

    /// `NAME STATE HEALTH` of the units named, as the installer reads it of containers.
    fn health(&self, ids: &[&str]) -> Done {
        for service in CORE {
            let unit = self.place.unit(service);
            if ids.contains(&unit.as_str()) {
                let (state, health) = self.state(service);
                println!("/{unit} {state} {health}");
            }
        }
        Ok(0)
    }

    fn logs(&self, args: &[&str]) -> Done {
        let a = asked(args);
        let mut c = Command::new("journalctl");
        c.args(["--no-pager", "-o", "cat"]);
        if let Some(i) = a.options.iter().position(|o| *o == "--tail" || *o == "-n") {
            c.args(["-n", a.options.get(i + 1).copied().unwrap_or("200")]);
        }
        if a.options.iter().any(|o| *o == "-f" || *o == "--follow") {
            c.arg("-f");
        }
        let core = self.core(&a.services);
        for s in &core {
            c.args(["-u", &self.place.unit(s)]);
        }
        let done = if core.is_empty() { 0 } else { status(&mut c)? };
        let others = self.others(&a.services);
        if others.is_empty() {
            return Ok(done);
        }
        self.write_override()?;
        status(&mut self.compose("logs", &a.options, &others))
    }

    // ── Stopping ──

    fn restart(&self, args: &[&str]) -> Done {
        let core = self.core(&asked(args).services);
        if !core.is_empty() {
            let mut again = vec!["--force-recreate"];
            again.extend(core);
            self.up(&again)?;
        }
        self.compose_if_any("restart", args)
    }

    /// `stop [--except SERVICE] [SERVICE…]`
    fn stop(&self, args: &[&str]) -> Done {
        let mut args = args.to_vec();
        let mut kept = None;
        if let Some(i) = args.iter().position(|a| *a == "--except") {
            kept = args.get(i + 1).copied();
            args.drain(i..args.len().min(i + 2));
        }
        // The containers first: they use the services, never the other way round for long.
        let done = self.compose_if_any("stop", &args)?;
        let mut core = self.core(&asked(&args).services);
        core.reverse();
        for service in core.into_iter().filter(|s| Some(*s) != kept) {
            systemctl(&["stop", &self.place.unit(service)])?;
        }
        Ok(done)
    }

    /// Takes services away, never what they keep.
    fn rm(&self, args: &[&str]) -> Done {
        let named = asked(args).services;
        if named.is_empty() {
            return Err("rm: which service?".into());
        }
        let mut gone = false;
        for service in self.core(&named) {
            gone |= self.forget(service)?;
        }
        if gone {
            systemctl(&["daemon-reload"])?;
        }
        self.compose_if_any("rm", args)
    }

    /// Stops a service and removes its unit. No when it had none.
    fn forget(&self, service: &str) -> Result<bool, String> {
        let unit = self.place.unit(service);
        let file = Path::new(SYSTEMD).join(&unit);
        if !file.exists() {
            return Ok(false);
        }
        systemctl(&["disable", "--now", "--quiet", &unit])?;
        std::fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        for left in [
            self.environment_of(service),
            self.place.units_dir().join(format!("{service}.started")),
        ] {
            let _ = std::fs::remove_file(left);
        }
        Ok(true)
    }

    fn down(&self, args: &[&str]) -> Done {
        let mut done = Ok(0);
        if !self.others(&[]).is_empty() {
            self.write_override()?;
            // What has a unit is taken away all the same.
            done = status(&mut self.compose("down", args, &[]));
        }
        let mut core = CORE.to_vec();
        core.reverse();
        for service in core {
            self.forget(service)?;
        }
        let whole = format!("{}.target", self.place.project);
        if Path::new(SYSTEMD).join(&whole).exists() {
            systemctl(&["disable", "--quiet", &whole])?;
            let _ = std::fs::remove_file(Path::new(SYSTEMD).join(&whole));
            // Only when it is empty: somebody may have added something of theirs.
            let _ = std::fs::remove_dir(Path::new(SYSTEMD).join(format!("{whole}.wants")));
        }
        systemctl(&["daemon-reload"])?;
        done
    }

    // ── Running something ──

    /// A command in the folder, with the account and the environment of a service that runs.
    fn inside(&self, service: &str, command: &[&str]) -> Result<Command, String> {
        let said = properties(&self.place.unit(service));
        let pid = said
            .get("MainPID")
            .filter(|p| *p != "0")
            .ok_or_else(|| format!("{service} is not running"))?;
        let process = PathBuf::from("/proc").join(pid);
        let who = std::fs::metadata(&process).map_err(|e| format!("{service}: {e}"))?;
        let given = std::fs::read(process.join("environ")).map_err(|e| format!("{service}: {e}"))?;
        // The manager is not in a folder of its own.
        let mut c = if service == "manager" {
            let program = match *command.first().ok_or("no command")? {
                "bragnan-manager" => self.place.root().join("usr/local/bin/bragnan-native"),
                other => other.into(),
            };
            let mut c = Command::new(program);
            c.args(&command[1..]);
            c
        } else {
            let mut c = Command::new("nsenter");
            c.args(["--target", pid, "--mount", "--root", "--wd=/"])
                .args([
                    "--setuid",
                    &who.uid().to_string(),
                    "--setgid",
                    &who.gid().to_string(),
                ])
                .arg("--")
                .args(command);
            c.env_clear();
            c
        };
        for pair in given.split(|b| *b == 0) {
            if let Some((k, v)) = String::from_utf8_lossy(pair).split_once('=') {
                c.env(k, v);
            }
        }
        if service != "manager" {
            c.env(
                "PATH",
                "/usr/lib/postgresql/17/bin:/usr/local/lib/bragnan:/usr/local/bin:/usr/bin:/bin",
            );
        }
        Ok(c)
    }

    fn exec(&self, args: &[&str]) -> Done {
        let at = args
            .iter()
            .position(|a| !a.starts_with('-'))
            .ok_or("exec: which service?")?;
        let (service, command) = (args[at], &args[at + 1..]);
        if !CORE.contains(&service) {
            self.write_override()?;
            let mut c = self.compose("exec", &args[..at], &[]);
            return status(c.arg(service).args(command));
        }
        // This program becomes the command: its input, its output and its status are the command's.
        Err(self.inside(service, command)?.exec().to_string())
    }

    /// `run -v HERE:THERE[:ro] [-i] --entrypoint PROGRAM IMAGE ARGUMENTS…`, as the installer asks a container for:
    /// root in the version's folder, with these folders and no network, for the time of one command.
    fn run(&self, args: &[&str]) -> Done {
        let mut c = Command::new("systemd-run");
        c.args(["--quiet", "--pipe", "--wait", "--collect", "--service-type=exec"]);
        for (k, v) in [
            ("RootDirectory", self.place.root().display().to_string()),
            ("MountAPIVFS", "yes".into()),
            ("PrivateNetwork", "yes".into()),
            ("PrivateTmp", "yes".into()),
            ("ProtectSystem", "strict".into()),
        ] {
            c.arg("-p").arg(format!("{k}={v}"));
        }
        let mut args = args.iter().copied();
        let mut program = "sh";
        loop {
            match args.next() {
                Some("-i") => {}
                Some("-v") => {
                    let v = args.next().unwrap_or_default();
                    let mut parts = v.split(':');
                    let (Some(from), Some(to)) = (parts.next(), parts.next()) else {
                        return Err(format!("run: {v}"));
                    };
                    let how = if parts.next() == Some("ro") {
                        "BindReadOnlyPaths"
                    } else {
                        "BindPaths"
                    };
                    c.arg("-p").arg(format!("{how}={from}:{to}"));
                }
                Some("--entrypoint") => program = args.next().unwrap_or(program),
                Some(_image) => break,
                None => return Err("run: nothing to run".into()),
            }
        }
        c.arg("--")
            .arg(format!("/usr/bin/{program}"))
            .args(args.map(as_it_is));
        status(&mut c)
    }
}

fn status(c: &mut Command) -> Done {
    let name = c.get_program().to_string_lossy().into_owned();
    let done = c.status().map_err(|e| format!("{name}: {e}"))?;
    Ok(done.code().unwrap_or(1))
}

fn systemctl(args: &[&str]) -> Result<(), String> {
    let out = Command::new("systemctl")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("systemctl: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
}

fn properties(unit: &str) -> BTreeMap<String, String> {
    let out = Command::new("systemctl")
        .args([
            "show",
            unit,
            "-p",
            "ActiveState,SubState,MainPID,ActiveEnterTimestampMonotonic",
        ])
        .stdin(Stdio::null())
        .output();
    out.map(|o| {
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect()
    })
    .unwrap_or_default()
}

fn uptime() -> u64 {
    std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|t| t.split('.').next()?.parse().ok())
        .unwrap_or(0)
}

/// Whether a service of this machine answers 200: a request of one line, nothing to load for it.
fn answers_200(at: &str, page: &str) -> bool {
    let wait = Duration::from_secs(3);
    let ask = || -> std::io::Result<bool> {
        let address = at.parse().map_err(std::io::Error::other)?;
        let mut s = std::net::TcpStream::connect_timeout(&address, wait)?;
        s.set_read_timeout(Some(wait))?;
        s.set_write_timeout(Some(wait))?;
        // In one piece: what answers may close as soon as it has read enough.
        let request = format!("GET {page} HTTP/1.1\r\nHost: {at}\r\nConnection: close\r\n\r\n");
        s.write_all(request.as_bytes())?;
        let mut first = [0u8; 12];
        s.read_exact(&mut first)?;
        Ok(first.ends_with(b" 200"))
    };
    ask().unwrap_or(false)
}

/// The number of an account of the machine, made when it is not there. Nobody signs in with it.
fn account(name: &str, number: Option<u32>) -> Result<(u32, u32), String> {
    if let Some(found) = find_account(name) {
        return Ok(found);
    }
    let free = number.filter(|n| !taken("passwd", *n) && !taken("group", *n));
    let mut c = Command::new("useradd");
    c.args([
        "--system",
        "--user-group",
        "--no-create-home",
        "--home-dir",
        "/nonexistent",
    ])
    .args(["--shell", "/usr/sbin/nologin", "--comment", "Bragnan"]);
    if let Some(n) = free {
        c.args(["--uid", &n.to_string()]);
    }
    let out = c.arg(name).output().map_err(|e| format!("useradd: {e}"))?;
    find_account(name).ok_or_else(|| {
        format!(
            "the account {name} could not be made: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )
    })
}

fn getent(base: &str, key: &str) -> Option<String> {
    let out = Command::new("getent").args([base, key]).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn taken(base: &str, number: u32) -> bool {
    getent(base, &number.to_string()).is_some()
}

fn find_account(name: &str) -> Option<(u32, u32)> {
    let line = getent("passwd", name)?;
    let mut parts = line.split(':').skip(2);
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

fn folder(path: &Path, mode: u32, owner: Option<(u32, u32)>) -> Result<(), String> {
    let done = || -> std::io::Result<()> {
        std::fs::create_dir_all(path)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
        if let Some((uid, gid)) = owner {
            chown(path, Some(uid), Some(gid))?;
        }
        Ok(())
    };
    done().map_err(|e| format!("{}: {e}", path.display()))
}

/// Writes a file when it says something else than now, whole or not at all. Yes when it changed.
fn write(path: &Path, text: &str, mode: u32) -> Result<bool, String> {
    if std::fs::read_to_string(path).is_ok_and(|was| was == text) {
        return Ok(false);
    }
    let part = path.with_extension("partial");
    let done = || -> std::io::Result<()> {
        let _ = std::fs::remove_file(&part);
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&part)?;
        f.write_all(text.as_bytes())?;
        f.set_permissions(std::fs::Permissions::from_mode(mode))?;
        f.sync_all()?;
        std::fs::rename(&part, path)
    };
    done().map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn options_and_services_are_told_apart() {
        let a = asked(&[
            "-d",
            "--quiet-pull",
            "--pull",
            "missing",
            "--remove-orphans",
            "caddy",
        ]);
        assert_eq!(a.services, ["caddy"]);
        assert_eq!(a.options.len(), 5);
        let a = asked(&["--no-color", "--tail", "40", "api", "worker"]);
        assert_eq!(a.services, ["api", "worker"]);
        assert!(asked(&["-q"]).services.is_empty());
    }

    #[test]
    fn a_file_is_written_when_it_changes_and_only_its_owner_reads_a_secret() {
        let dir = std::env::temp_dir().join(format!("bragnan-native-{}", uuid::Uuid::now_v7()));
        folder(&dir, 0o700, None).unwrap();
        let file = dir.join("api.env");
        assert!(write(&file, "A=\"1\"\n", 0o600).unwrap());
        assert!(!write(&file, "A=\"1\"\n", 0o600).unwrap());
        assert!(write(&file, "A=\"2\"\n", 0o600).unwrap());
        assert_eq!(std::fs::metadata(&file).unwrap().mode() & 0o777, 0o600);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_service_is_well_when_it_answers_200() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = server.local_addr().unwrap().to_string();
        let answers = std::thread::spawn(move || {
            for said in ["200 OK", "503 Service Unavailable"] {
                let (mut s, _) = server.accept().unwrap();
                let mut asked = [0u8; 256];
                let _ = s.read(&mut asked).unwrap();
                // In one piece: who asks hangs up once it has read the status, and a second piece would be refused.
                s.write_all(format!("HTTP/1.1 {said}\r\n\r\n").as_bytes())
                    .unwrap();
            }
        });
        assert!(answers_200(&at, "/readyz"));
        assert!(!answers_200(&at, "/readyz"));
        answers.join().unwrap();
        assert!(!answers_200(&at, "/readyz"));
    }
}
