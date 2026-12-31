//! What the worker uses to ask the controller for a run. The controller's address is set by the
//! administrator (`BRAGNAN_SANDBOX_URL`), usually on the internal network, so it may be private;
//! the request still goes through the egress guard (no cloud metadata, no redirects).

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::blocks::{Blocked, Kind};
use bragnan_core::browser_engines;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::redact::Secret;
use bragnan_core::sandbox_machines::Machine;
use bragnan_net::way_out::Written;
use bragnan_net::{Policy, Url, reqwest};
use serde_json::Value;
use uuid::Uuid;

use crate::asking::{self, Answers};
use crate::server::WAIT_HEADER;
use crate::session::{CAMOUFLAGE, MAX_WAIT, MessageReply, MessageRequest, SessionRequest};
use crate::workshop::{OpenRequest, Reach, Usage};
use crate::{Language, MAX_TIMEOUT, NetworkUse, Outcome, OutputFile, RunRequest, RunResult, waiting};

/// Opening a workshop another way first waits for the command in progress there.
const WORKSHOP_WAIT: Duration = Duration::from_secs(420);
/// The same, then an archive of a whole home.
const KEEP_WAIT: Duration = Duration::from_secs(1000);

/// How long what a machine said of itself is believed when choosing where a program goes.
const FRESH: Duration = Duration::from_secs(10);
/// One that did not answer is not asked again for this long: a program does not wait for it each time.
const SILENT: Duration = Duration::from_secs(60);

/// What a machine last said of itself, shared by the clones of its client.
type Heard = Arc<Mutex<Option<(Instant, Option<Health>)>>>;

#[derive(Clone)]
pub struct SandboxClient {
    url: Url,
    token: Secret<String>,
    /// The machine it is on, when it is not this server (ADR-0209).
    machine: Option<Arc<Machine>>,
    /// Other machines, which take programs and browsers before this one does.
    others: Arc<Vec<SandboxClient>>,
    heard: Heard,
    internet: bool,
    browser: bool,
    engine: String,
    helpers: String,
    own: Option<Secret<String>>,
    camouflage: bool,
    builds: bool,
    workshop: bool,
    limits: crate::limits::Values,
}

impl std::fmt::Debug for SandboxClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SandboxClient")
            .field("url", &self.url.as_str())
            .finish_non_exhaustive()
    }
}

/// Health as reported by the controller.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Health {
    pub engine: bool,
    /// Whether this controller knows ways out: an older one would go directly, without a word.
    #[serde(default)]
    pub ways_out: bool,
    /// Whether the last container started; nothing before the first one.
    #[serde(default)]
    pub starts: Option<bool>,
    /// Why the sandbox turned itself off, when it did (ADR-0127).
    #[serde(default)]
    pub off: Option<crate::gate::Off>,
    pub isolation: String,
    pub free_slots: u64,
    /// Whether runs may ask for network.
    #[serde(default)]
    pub network: bool,
    /// The sites runs with network may reach, as the controller allows them.
    #[serde(default)]
    pub sites: Vec<String>,
    /// Whether browser sessions work now (ADR-0028): their image is on the host.
    #[serde(default)]
    pub browser: bool,
    /// The browser's image, when the controller has one: pulled on demand (ADR-0045).
    #[serde(default)]
    pub browser_image: Option<crate::images::ImageStatus>,
    /// Where each browser stands (ADR-0153); nothing when the controller has somebody's own image, or is of an
    /// earlier version: it has one browser then.
    #[serde(default)]
    pub browsers: std::collections::BTreeMap<String, crate::images::ImageStatus>,
    /// The browser recommended for this server.
    #[serde(default)]
    pub recommended_browser: Option<String>,
    /// Whether app builds work now (ADR-0032): the build image is on the host.
    #[serde(default)]
    pub builds: bool,
    /// The app build image, when the controller has one: pulled on demand (ADR-0045).
    #[serde(default)]
    pub build_image: Option<crate::images::ImageStatus>,
    /// Whether workshops can be opened now (ADR-0090): their image is on the host.
    #[serde(default)]
    pub workshop: bool,
    /// The workshop's image, when the controller has one: pulled on demand.
    #[serde(default)]
    pub workshop_image: Option<crate::images::ImageStatus>,
    /// The package registries installations reach.
    #[serde(default)]
    pub registries: Vec<String>,
    /// What the sandbox may take of the server.
    #[serde(default)]
    pub capacity: Option<crate::fit::Capacity>,
}

/// What a controller of an earlier version does not know is nothing, not a failure.
fn known<T>(answer: Result<T, Error>) -> Result<Option<T>, Error> {
    match answer {
        Err(e) if e.kind == ErrorKind::NotFound => Ok(None),
        other => other.map(Some),
    }
}

/// How trying the engine again went.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Rechecked {
    pub starts: bool,
    #[serde(default)]
    pub off: Option<crate::gate::Off>,
}

/// The browser that draws and costs the least.
const DRAWS: &str = "light";

/// An image pulled when its feature is turned on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Image {
    Browser,
    Build,
    Workshop,
}

impl Image {
    fn name(self) -> &'static str {
        match self {
            Self::Browser => "browser",
            Self::Build => "build",
            Self::Workshop => "workshop",
        }
    }
}

/// The length of the ID a controller gives a session, and of the mark of a machine before it.
const ID: usize = 32;
const MARK: usize = 8;

const NOT_FROM_THERE: &str = "This instance runs programs on another machine, which cannot use a tunnel of this server: \
     choose another way out, or none.";

/// The choice `own` without its address (ADR-0154).
const NO_ADDRESS: &str = "This instance uses a browser of its own, and its address is missing: an administrator gives it in \
     Administration, Instance, Code sandbox.";

impl Health {
    /// The browser a choice stands for here; `None`: this controller has one, and no choice.
    pub fn engine(&self, choice: &str) -> Option<&'static browser_engines::Engine> {
        if self.browsers.is_empty() {
            return None;
        }
        browser_engines::get(choice).or_else(|| browser_engines::get(self.recommended_browser.as_deref()?))
    }

    /// The browser that photographs apps: the one chosen, or the light one when that one draws nothing.
    pub fn engine_that_draws(&self, choice: &str) -> Option<&'static browser_engines::Engine> {
        self.engine(choice)
            // What people write is not sent to a browser that runs elsewhere.
            .filter(|e| e.draws && !e.remote)
            .or_else(|| self.engine(DRAWS))
    }

    /// Whether a browser that draws is there now.
    pub fn draws(&self, choice: &str) -> bool {
        self.engine_that_draws(choice).map_or(self.browser, |e| {
            self.browsers
                .get(&e.id)
                .is_some_and(|i| i.state == crate::images::ImageState::Ready)
        })
    }

    /// Where an image stands; `None`: the controller has none.
    pub fn image(&self, which: Image) -> Option<&crate::images::ImageStatus> {
        match which {
            Image::Browser => self.browser_image.as_ref(),
            Image::Build => self.build_image.as_ref(),
            Image::Workshop => self.workshop_image.as_ref(),
        }
    }
}

impl SandboxClient {
    /// The client of the configured controller, if any (an invalid address is logged).
    pub fn from_config(cfg: &bragnan_core::config::Config) -> Option<Self> {
        let sb = cfg.sandbox.as_ref()?;
        let as_set = |c: Self| {
            c.with_internet(sb.internet)
                .with_browser(sb.browser)
                .with_engine(&sb.browser_engine)
                .with_helpers(&sb.helpers_browser)
                .with_own_browser(sb.own_browser.clone())
                .with_camouflage(sb.browser_camouflage)
                .with_builds(sb.app_builds)
                .with_workshop(sb.workshop)
                .with_limits(sb.limits.clone())
        };
        let mut machines = sb.machines.iter();
        let first = if sb.elsewhere {
            Self::on(machines.next()?)
        } else {
            Self::new(&sb.url, sb.token.clone())
        };
        match first {
            Ok(c) => {
                let others = machines.filter_map(|m| Self::on(m).ok()).map(as_set).collect();
                Some(as_set(c).with_others(others))
            }
            Err(e) => {
                tracing::error!(error = %e.message, "code sandbox unavailable");
                None
            }
        }
    }

    pub fn new(url: &str, token: Secret<String>) -> Result<Self, Error> {
        let url = bragnan_net::validate_url(url)
            .map_err(|_| Error::new(ErrorKind::Internal, "BRAGNAN_SANDBOX_URL is not a valid URL"))?;
        Ok(SandboxClient {
            url,
            token,
            machine: None,
            others: Arc::default(),
            heard: Heard::default(),
            internet: false,
            browser: false,
            engine: browser_engines::AUTO.to_owned(),
            helpers: browser_engines::SAME.to_owned(),
            own: None,
            camouflage: false,
            builds: false,
            workshop: false,
            limits: crate::limits::Values::new(),
        })
    }

    /// The client of another machine (ADR-0209).
    pub fn on(machine: &Machine) -> Result<Self, Error> {
        let mut c = Self::new(&machine.url, machine.token.clone())?;
        c.machine = Some(Arc::new(machine.clone()));
        Ok(c)
    }

    #[must_use]
    pub fn with_others(mut self, others: Vec<SandboxClient>) -> Self {
        self.others = Arc::new(others);
        self
    }

    /// The machine it is on; `None`: this server.
    pub fn machine(&self) -> Option<&Machine> {
        self.machine.as_deref()
    }

    /// The machines that take programs and browsers before this one.
    pub fn others(&self) -> &[SandboxClient] {
        &self.others
    }

    /// Whether the app writing tools are offered (ADR-0032).
    pub fn with_builds(mut self, builds: bool) -> Self {
        self.builds = builds;
        self
    }

    pub fn builds(&self) -> bool {
        self.builds
    }

    /// Whether the workshop's tools are offered (ADR-0090).
    pub fn with_workshop(mut self, workshop: bool) -> Self {
        self.workshop = workshop;
        self
    }

    pub fn workshop(&self) -> bool {
        self.workshop
    }

    /// Whether browser sessions are offered (ADR-0028).
    pub fn with_browser(mut self, browser: bool) -> Self {
        self.browser = browser;
        self
    }

    pub fn browser(&self) -> bool {
        self.browser
    }

    /// Which browser sessions open (ADR-0153): one of [`browser_engines::CHOICES`].
    #[must_use]
    pub fn with_engine(mut self, choice: &str) -> Self {
        choice.clone_into(&mut self.engine);
        self
    }

    pub fn engine(&self) -> &str {
        &self.engine
    }

    /// Which browser the helpers of a request open (ADR-0161): one of [`browser_engines::FOR_HELPERS`].
    #[must_use]
    pub fn with_helpers(mut self, choice: &str) -> Self {
        choice.clone_into(&mut self.helpers);
        self
    }

    /// The browser helpers have of their own, there or not yet; `None`: that of their request. Somebody's own browser
    /// is everybody's: what leaves by its network does not leave by the server's for a helper.
    pub fn engine_of_helpers(&self, health: &Health) -> Option<&'static browser_engines::Engine> {
        if self.browses_elsewhere() || self.helpers == browser_engines::SAME || health.browsers.is_empty() {
            return None;
        }
        browser_engines::get(&self.helpers).filter(|e| {
            health
                .engine(&self.engine)
                .is_none_or(|of_request| of_request.id != e.id)
        })
    }

    /// The one a helper opens now. Until its image is on the server, that of its request: a helper is not left
    /// without a browser.
    pub async fn browser_of_helper(&self) -> Option<&'static browser_engines::Engine> {
        if self.browses_elsewhere() || self.helpers == browser_engines::SAME {
            return None;
        }
        let health = self.health().await.ok()?;
        self.engine_of_helpers(&health).filter(|e| {
            health
                .browsers
                .get(&e.id)
                .is_some_and(|i| i.state == crate::images::ImageState::Ready)
        })
    }

    /// Where somebody's own browser is, for the choice [`browser_engines::OWN`] (ADR-0154).
    #[must_use]
    pub fn with_own_browser(mut self, address: Option<Secret<String>>) -> Self {
        self.own = address;
        self
    }

    /// The address of that browser, set or not.
    pub fn own_browser(&self) -> Option<browser_engines::Address> {
        browser_engines::Address::parse(self.own.as_ref()?.expose())
    }

    /// Whether the browsers that can leave out the marks of a program do (ADR-0155).
    #[must_use]
    pub fn with_camouflage(mut self, camouflage: bool) -> Self {
        self.camouflage = camouflage;
        self
    }

    /// Whether sessions open a browser that runs elsewhere: its pages go out by its own network.
    pub fn browses_elsewhere(&self) -> bool {
        self.engine == browser_engines::OWN
    }

    /// Whether runs with internet access are offered (the controller decides where they go).
    pub fn with_internet(mut self, internet: bool) -> Self {
        self.internet = internet;
        self
    }

    pub fn internet(&self) -> bool {
        self.internet
    }

    fn endpoint(&self, path: &str) -> Result<Url, Error> {
        self.url
            .join(path)
            .map_err(|_| Error::new(ErrorKind::Internal, "invalid sandbox address"))
    }

    fn unavailable() -> Error {
        Error::new(ErrorKind::Unavailable, "The code sandbox is not reachable.")
            .blocked(Blocked::new(Kind::ServiceUnreachable))
    }

    /// Refuses a way out that the controller would not take: one of before ADR-0137 reads the request without
    /// it, and everything would go directly.
    async fn knows(&self, out: Option<&Written>) -> Result<(), Error> {
        if out.is_none() || self.health().await?.ways_out {
            return Ok(());
        }
        Err(Error::new(
            ErrorKind::Unavailable,
            "The code sandbox is older than Bragnan and does not know ways out: update it.",
        ))
    }

    /// What the machine said of itself a moment ago, or says now. `None`: it does not answer.
    async fn lately(&self) -> Option<Health> {
        let heard = self.heard.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some((when, health)) = heard {
            let believed = if health.is_some() { FRESH } else { SILENT };
            if when.elapsed() < believed {
                return health;
            }
        }
        self.health().await.ok()
    }

    fn note(&self, health: Option<Health>) {
        *self.heard.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), health));
    }

    /// Asks the other machines first, those that can do it, then this one: they are there to spare it. Only what
    /// did not start is asked elsewhere: a program never runs twice.
    async fn anywhere<T, F>(
        &self,
        by: Option<&Written>,
        can: impl Fn(&SandboxClient, &Health) -> bool,
        ask: impl Fn(SandboxClient) -> F,
    ) -> Result<T, Error>
    where
        F: Future<Output = Result<T, Failed>>,
    {
        let inside = by.is_some_and(Written::internal);
        // The tunnels of the instance are on its own network: no other machine reaches them.
        for m in self.others.iter().filter(|_| !inside) {
            let Some(health) = m.lately().await else {
                continue;
            };
            let works = health.engine && health.off.is_none() && health.starts != Some(false);
            if !works || !can(m, &health) {
                continue;
            }
            match ask(m.clone()).await {
                Err(f) if f.nothing_started => {
                    if f.error.kind != ErrorKind::RateLimited {
                        tracing::warn!(machine = %m.name(), error = %f.error.message, "a sandbox machine did not take it");
                        m.note(None);
                    }
                }
                answer => return answer.map_err(|f| f.error),
            }
        }
        if inside && self.machine.is_some() {
            return Err(Error::new(ErrorKind::Validation, NOT_FROM_THERE));
        }
        ask(self.clone()).await.map_err(|f| f.error)
    }

    fn name(&self) -> &str {
        self.machine.as_ref().map_or("this server", |m| &m.name)
    }

    /// Runs a program; the error message is safe to show.
    pub async fn run(&self, req: &RunRequest) -> Result<RunResult, Error> {
        self.knows(req.out.as_ref()).await?;
        let can = |_: &SandboxClient, h: &Health| {
            (h.builds || req.language != Language::App)
                && (h.network || !req.network)
                && (h.ways_out || req.out.is_none())
        };
        waiting::for_a_place(|| self.anywhere(req.out.as_ref(), can, |m| async move { m.run_now(req).await }))
            .await
    }

    async fn http(&self, url: &Url, timeout: Duration) -> Result<reqwest::Client, Error> {
        let certificate = self.machine.as_ref().map(|m| m.certificate.as_slice());
        bragnan_net::client_believing(url, Policy::AllowPrivate, timeout, certificate)
            .await
            .map_err(|_| Self::unavailable())
    }

    async fn run_now(&self, req: &RunRequest) -> Result<RunResult, Failed> {
        let url = self.endpoint("v1/runs")?;
        // The run's own limit, the queue and the container's start and stop.
        let limit = u64::from(
            req.timeout_secs
                .unwrap_or(crate::DEFAULT_TIMEOUT)
                .min(MAX_TIMEOUT),
        );
        let client = self.http(&url, Duration::from_secs(limit + 90)).await?;
        let sent = client
            .post(url)
            .bearer_auth(self.token.expose())
            .header(WAIT_HEADER, waiting::PATIENCE.as_secs())
            .json(req)
            .send()
            .await;
        answered(sent).await
    }

    /// Calls the controller with a JSON body (or none, for a removal).
    async fn send<T: serde::de::DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&impl serde::Serialize>,
        timeout: Duration,
    ) -> Result<T, Error> {
        self.try_to_send(method, path, body, timeout)
            .await
            .map_err(|f| f.error)
    }

    async fn try_to_send<T: serde::de::DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&impl serde::Serialize>,
        timeout: Duration,
    ) -> Result<T, Failed> {
        let url = self.endpoint(path)?;
        let client = self.http(&url, timeout).await?;
        let mut req = client
            .request(method, url)
            .bearer_auth(self.token.expose())
            .header(WAIT_HEADER, waiting::PATIENCE.as_secs());
        if let Some(b) = body {
            req = req.json(b);
        }
        answered(req.send().await).await
    }

    /// Asks the controller to pull an image (`on`, in the background) or to remove it. The workshops
    /// are closed before theirs is removed; the homes stay. `again`: somebody asks for it now, so a pull
    /// that failed before is tried at once.
    pub async fn want_image(
        &self,
        which: Image,
        on: bool,
        again: bool,
    ) -> Result<crate::images::ImageStatus, Error> {
        if which == Image::Browser {
            // The controller knows which one `auto` is, and has a single one beside somebody's own image.
            match self.want_browser(&self.engine, on, again).await {
                Err(e) if e.kind == ErrorKind::NotFound => {}
                answer => return answer,
            }
        }
        self.want(which.name(), on, again).await
    }

    /// The same for one browser (ADR-0153).
    pub async fn want_browser(
        &self,
        engine: &str,
        on: bool,
        again: bool,
    ) -> Result<crate::images::ImageStatus, Error> {
        self.want(&format!("browser-{engine}"), on, again).await
    }

    async fn want(&self, image: &str, on: bool, again: bool) -> Result<crate::images::ImageStatus, Error> {
        self.send(
            reqwest::Method::PUT,
            &format!("v1/images/{image}"),
            Some(&serde_json::json!({ "on": on, "again": again })),
            if image == Image::Workshop.name() {
                WORKSHOP_WAIT
            } else {
                Duration::from_secs(90)
            },
        )
        .await
    }

    /// Opens a workshop, creating its home the first time; returns its session.
    pub async fn open_workshop(&self, id: Uuid, req: &OpenRequest) -> Result<SandboxSession, Error> {
        self.knows(req.out.as_ref()).await?;
        let path = format!("v1/workshops/{id}/open");
        let v: Value =
            waiting::for_a_place(|| self.send(reqwest::Method::POST, &path, Some(req), WORKSHOP_WAIT))
                .await?;
        self.session(v["id"].as_str().unwrap_or_default())
            .ok_or_else(Self::unavailable)
    }

    /// One request to the driver of a workshop (`run`, `install`, `list`…): opens it as asked, sends
    /// the request and waits for its answer. What the driver refuses is a validation error, with its
    /// reason.
    pub async fn workshop_call(
        &self,
        id: Uuid,
        open: &OpenRequest,
        method: &str,
        params: &Value,
    ) -> Result<Value, Error> {
        // An answer that comes after its request was given up must not be taken for another's.
        let request = u64::from(Uuid::new_v4().as_fields().0);
        let message = serde_json::json!({
            "jsonrpc": "2.0", "id": request, "method": method, "params": params
        });
        let wait = Duration::from_secs(MAX_WAIT.into());
        let mut tries = 0;
        let reply = loop {
            tries += 1;
            let session = self.open_workshop(id, open).await?;
            match session.exchange(&message, Some(request), wait).await {
                Ok(r) => break r,
                // Another request opened the workshop another way in between.
                Err(e) if e.kind == ErrorKind::NotFound && tries < 4 => {}
                Err(e) => {
                    session.close().await;
                    return Err(e);
                }
            }
        };
        if reply.ended {
            let full = self
                .workshop_usage(id)
                .await
                .is_ok_and(|u| u.used_bytes >= u.limit_bytes);
            return Err(Error::new(
                ErrorKind::Validation,
                if full {
                    "The workshop was stopped: it holds more than its space allows. Delete files or uninstall \
                 software first."
                } else {
                    "The workshop was stopped: it ran out of memory, or the server's disk is nearly full. The \
                     largest files it was writing may have been removed."
                },
            ));
        }
        let mut answer = reply.reply.unwrap_or_default();
        if let Some(refused) = answer.get("error") {
            let why = refused["message"]
                .as_str()
                .unwrap_or("The workshop could not do it.");
            return Err(Error::new(ErrorKind::Validation, why));
        }
        Ok(answer["result"].take())
    }

    /// Runs the program of an automation beside its person's workshop (ADR-0234): in `home`, a home of its own
    /// that stays from one run to the next, with the software of the workshop `software`, read-only. The same
    /// contract as [`SandboxClient::run`], and as long as `req` says. Its container leaves with it.
    pub async fn run_beside_workshop(
        &self,
        home: Uuid,
        software: Uuid,
        kits: Vec<String>,
        req: &RunRequest,
        answers: Option<&dyn Answers>,
    ) -> Result<RunResult, Error> {
        let open = OpenRequest {
            reach: if req.network { Reach::Sites } else { Reach::Nothing },
            allow: req.allow.clone(),
            out: req.out.clone(),
            kits,
            software_of: Some(software),
        };
        let session = self.open_workshop(home, &open).await?;
        // What the last run left is not this one's.
        let ready = serde_json::json!({ "command": "rm -rf in out && mkdir -p in out" });
        let done = match session.driver("run", ready).await {
            Ok(_) => Self::beside(&session, req, true, answers).await,
            Err(e) => Err(e),
        };
        // Its place is somebody else's at once, and nothing of it stays in memory.
        session.close().await;
        done
    }

    /// Runs a program that uses Bragnan while it runs (ADR-0290): what [`SandboxClient::run`] does, with somebody to
    /// answer it.
    pub async fn run_asking(&self, req: &RunRequest, answers: &dyn Answers) -> Result<RunResult, Error> {
        let session = self
            .open_session(&SessionRequest {
                command: asking::driver(),
                env: BTreeMap::new(),
                network: req.network,
                allow: req.allow.clone(),
                out: req.out.clone(),
                browser: false,
                engine: None,
                own: None,
                call: false,
            })
            .await?;
        let done = Self::beside(&session, req, false, Some(answers)).await;
        session.close().await;
        done
    }

    /// Runs a program in a session whose driver knows how to. `modules`: Node.js takes it for a module.
    async fn beside(
        session: &SandboxSession,
        req: &RunRequest,
        modules: bool,
        answers: Option<&dyn Answers>,
    ) -> Result<RunResult, Error> {
        let (file, program) = match req.language {
            Language::Python => ("main.py", if modules { "python" } else { "python3" }),
            Language::Node => (if modules { "main.mjs" } else { "main.js" }, "node"),
            Language::Bash => ("main.sh", "bash"),
            Language::App => {
                return Err(Error::new(
                    ErrorKind::Validation,
                    "An app does not run beside a workshop.",
                ));
            }
        };
        let write = async |path: String, content: &str| {
            let params = serde_json::json!({ "path": path, "content_base64": content });
            session.driver("write", params).await
        };
        write(file.into(), &STANDARD.encode(&req.code)).await?;
        if answers.is_some() {
            for (name, content) in asking::MODULES {
                write(name.into(), &STANDARD.encode(content)).await?;
            }
        }
        for f in &req.files {
            write(format!("in/{}", f.name), &f.content_base64).await?;
        }
        let seconds = req.timeout_secs.unwrap_or(crate::DEFAULT_TIMEOUT);
        // Whatever the driver says, nobody waits longer than the program may last.
        let until = Instant::now() + Duration::from_secs(u64::from(seconds) + 60);
        let start = serde_json::json!({ "command": [program, file], "timeout_secs": seconds });
        session.driver("start", start).await?;
        let mut desk = answers.map(asking::Desk::new);
        let r = loop {
            // Somebody who answers looks often; otherwise only the end matters.
            let wait = match &mut desk {
                Some(desk) => {
                    desk.look(session).await?;
                    0
                }
                None => 30,
            };
            match session
                .driver("state", serde_json::json!({ "wait_secs": wait }))
                .await?
            {
                // Stopped from outside: too much memory, too many files, or no room left on the disk.
                None => break serde_json::json!({ "killed": true }),
                Some(r) if r["running"] != true => break r,
                Some(_) if Instant::now() > until => return Err(Self::unavailable()),
                Some(_) => {}
            }
        };
        let answer = match session
            .driver("read", serde_json::json!({ "path": "out/result.json" }))
            .await
        {
            Ok(r) => r,
            // It wrote none.
            Err(e) if e.kind == ErrorKind::Validation => None,
            Err(e) => return Err(e),
        };
        let text = |k: &str| r[k].as_str().unwrap_or_default().to_owned();
        let cut = r["truncated"] == true;
        Ok(RunResult {
            outcome: match () {
                () if r["killed"] == true => Outcome::Killed,
                () if r["timed_out"] == true => Outcome::TimedOut,
                () => Outcome::Exited,
            },
            exit_code: r["exit_code"].as_i64().and_then(|c| i32::try_from(c).ok()),
            stdout: text("stdout"),
            stderr: text("stderr"),
            stdout_truncated: cut,
            stderr_truncated: cut,
            files: answer
                .map(|a| OutputFile {
                    name: "result.json".into(),
                    size: a["size"].as_u64().unwrap_or_default(),
                    content_base64: a["content_base64"].as_str().map(str::to_owned),
                })
                .into_iter()
                .collect(),
            duration_ms: r["duration_ms"].as_u64().unwrap_or_default(),
            isolation: String::new(),
            // The proxy of a session does not say what went through: each site it could reach counts as reached.
            network: req
                .allow
                .iter()
                .flatten()
                .filter(|_| req.network)
                .map(|host| NetworkUse {
                    host: host.clone(),
                    port: 443,
                    refused: None,
                    sent: 0,
                    received: 0,
                })
                .collect(),
        })
    }

    /// What a workshop holds, and its snapshots.
    pub async fn workshop_usage(&self, id: Uuid) -> Result<Usage, Error> {
        self.send(
            reqwest::Method::GET,
            &format!("v1/workshops/{id}"),
            None::<&Value>,
            WORKSHOP_WAIT,
        )
        .await
    }

    /// Archives the home of a workshop under `name`.
    pub async fn snapshot_workshop(&self, id: Uuid, name: &str) -> Result<(), Error> {
        self.send(
            reqwest::Method::POST,
            &format!("v1/workshops/{id}/snapshots"),
            Some(&serde_json::json!({ "name": name })),
            KEEP_WAIT,
        )
        .await
    }

    /// Puts the home of a workshop back as it was.
    pub async fn restore_workshop(&self, id: Uuid, name: &str) -> Result<(), Error> {
        self.send(
            reqwest::Method::POST,
            &format!("v1/workshops/{id}/restore"),
            Some(&serde_json::json!({ "name": name })),
            KEEP_WAIT,
        )
        .await
    }

    /// Deletes a workshop, its home and its snapshots.
    pub async fn delete_workshop(&self, id: Uuid) -> Result<(), Error> {
        self.send(
            reqwest::Method::DELETE,
            &format!("v1/workshops/{id}"),
            None::<&Value>,
            WORKSHOP_WAIT,
        )
        .await
    }

    /// The limits set for this instance, brought by [`SandboxClient::bring_limits`].
    #[must_use]
    pub fn with_limits(mut self, limits: crate::limits::Values) -> Self {
        self.limits = limits;
        self
    }

    /// The limits of the controller, and what it recommends (ADR-0133). `None`: one of an earlier version,
    /// whose limits are in its environment only.
    pub async fn limits(&self) -> Result<Option<crate::limits::Report>, Error> {
        let sent = self.send(
            reqwest::Method::GET,
            "v1/limits",
            None::<&Value>,
            Duration::from_secs(5),
        );
        known(sent.await)
    }

    /// Brings the limits set for this instance; those left out follow the server. Doing it again changes
    /// nothing. `None`: as for [`SandboxClient::limits`].
    pub async fn bring_limits(&self) -> Result<Option<crate::limits::Report>, Error> {
        let sent = self.send(
            reqwest::Method::PUT,
            "v1/limits",
            Some(&self.limits),
            Duration::from_secs(5),
        );
        known(sent.await)
    }

    /// The kits on this server (ADR-0100), and the installation in progress.
    pub async fn kits(&self) -> Result<crate::kits::KitsState, Error> {
        self.send(reqwest::Method::GET, "v1/kits", None::<&Value>, KEEP_WAIT)
            .await
    }

    /// The free space on the disk that holds the kits, without measuring them.
    pub async fn kits_space(&self) -> Result<crate::kits::Space, Error> {
        self.send(reqwest::Method::GET, "v1/kits/space", None::<&Value>, KEEP_WAIT)
            .await
    }

    /// What the installation in progress has written so far, or the last one.
    pub async fn kits_said(&self) -> Result<crate::kits::Said, Error> {
        self.send(reqwest::Method::GET, "v1/kits/said", None::<&Value>, KEEP_WAIT)
            .await
    }

    /// Starts installing a kit; [`SandboxClient::kits`] says when it ends. Refused (rate limited)
    /// while another one is being installed.
    pub async fn install_kit(&self, recipe: &crate::kits::Recipe) -> Result<(), Error> {
        self.send(reqwest::Method::POST, "v1/kits", Some(recipe), WORKSHOP_WAIT)
            .await
    }

    /// Deletes the folder of a kit.
    pub async fn remove_kit(&self, folder: &str) -> Result<(), Error> {
        self.send(
            reqwest::Method::DELETE,
            &format!("v1/kits/{folder}"),
            None::<&Value>,
            KEEP_WAIT,
        )
        .await
    }

    /// What the machine says of itself now. `Unauthenticated`: it answers, and does not take the token.
    pub async fn health(&self) -> Result<Health, Error> {
        let health = self.ask_health().await;
        self.note(health.as_ref().ok().cloned());
        health
    }

    async fn ask_health(&self) -> Result<Health, Error> {
        let url = self.endpoint("healthz")?;
        let client = self.http(&url, Duration::from_secs(5)).await?;
        let res = client
            .get(url)
            // Another machine says nothing to strangers.
            .bearer_auth(self.token.expose())
            .send()
            .await
            .map_err(|_| Self::unavailable())?;
        if res.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(Error::new(
                ErrorKind::Unauthenticated,
                "The sandbox does not take this token.",
            ));
        }
        let mut health: Health = res.json().await.map_err(|_| Self::unavailable())?;
        // The browser is the one chosen, wherever its state is read.
        let chosen = health
            .engine(&self.engine)
            .and_then(|e| health.browsers.get(&e.id));
        if let Some(image) = chosen.cloned() {
            health.browser = image.state == crate::images::ImageState::Ready;
            health.browser_image = Some(image);
        }
        Ok(health)
    }

    /// Tries again an engine that started nothing, and images that could not be downloaded; whether
    /// containers start now, else why not.
    pub async fn recheck(&self) -> Result<Rechecked, Error> {
        self.send(
            reqwest::Method::POST,
            "v1/recheck",
            None::<&()>,
            Duration::from_secs(120),
        )
        .await
    }

    /// Starts a program that answers JSON-RPC on its standard streams (an MCP server over stdio).
    pub async fn open_session(&self, req: &SessionRequest) -> Result<SandboxSession, Error> {
        self.knows(req.out.as_ref()).await?;
        let chosen;
        let req = if req.browser && req.engine.is_none() {
            let own = self.browses_elsewhere().then(|| self.own_browser()).flatten();
            if self.browses_elsewhere() && own.is_none() {
                return Err(Error::new(ErrorKind::Validation, NO_ADDRESS));
            }
            let mut env = req.env.clone();
            if self.camouflage {
                env.insert(CAMOUFLAGE.into(), "1".into());
            }
            chosen = SessionRequest {
                engine: Some(self.engine.clone()),
                own: own.map(|a| a.written),
                env,
                ..req.clone()
            };
            &chosen
        } else {
            req
        };
        // The queue, the network and the container's start.
        let longest = Duration::from_secs(90);
        let can = |m: &SandboxClient, h: &Health| {
            (h.network || !req.network)
                && (h.ways_out || req.out.is_none())
                && (!req.browser || m.has_the_browser(h, req.engine.as_deref()))
        };
        waiting::for_a_place(|| {
            self.anywhere(req.out.as_ref(), can, |m| async move {
                let v: Value = m
                    .try_to_send(reqwest::Method::POST, "v1/sessions", Some(req), longest)
                    .await?;
                let id = v["id"].as_str().unwrap_or_default().to_owned();
                m.session(&m.marked(id))
                    .ok_or_else(|| Failed::from(Self::unavailable()))
            })
        })
        .await
    }

    /// Whether a browser is on that machine now. One that has another version's browsers is not chosen.
    fn has_the_browser(&self, health: &Health, engine: Option<&str>) -> bool {
        health
            .engine(engine.unwrap_or(&self.engine))
            .and_then(|e| health.browsers.get(&e.id))
            .is_some_and(|i| i.state == crate::images::ImageState::Ready)
    }

    /// The ID of a session, with the machine it is on when that is one of [`SandboxClient::others`]: what is kept
    /// of a session is this ID alone.
    fn marked(&self, id: String) -> String {
        match &self.machine {
            Some(m) if id.len() == ID => format!("{}{id}", m.mark()),
            _ => id,
        }
    }

    /// A session started earlier (by this process or another), by its controller ID; `None` when
    /// the ID is not one the controller gives. Whether it still runs shows on the first exchange.
    pub fn session(&self, id: &str) -> Option<SandboxSession> {
        if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        let (client, there) = match id.split_at_checked(MARK) {
            Some((mark, there)) if there.len() == ID => {
                let known = |m: &&SandboxClient| m.machine.as_ref().is_some_and(|m| m.mark() == mark);
                // A machine that is not there any more took its sessions with it.
                (
                    std::iter::once(self).chain(self.others.iter()).find(known)?,
                    there,
                )
            }
            _ => (self, id),
        };
        Some(SandboxSession {
            client: client.clone(),
            there: there.to_owned(),
            id: id.to_owned(),
        })
    }
}

/// Why something was not done, and whether it is sure that nothing started there.
struct Failed {
    error: Error,
    nothing_started: bool,
}

impl From<Error> for Failed {
    /// Before anything was sent.
    fn from(error: Error) -> Self {
        Self {
            error,
            nothing_started: true,
        }
    }
}

/// What came back of a request. One cut in the middle may have started what it asked for.
async fn answered<T: serde::de::DeserializeOwned>(
    sent: Result<reqwest::Response, reqwest::Error>,
) -> Result<T, Failed> {
    let res = sent.map_err(|e| Failed {
        nothing_started: e.is_connect(),
        error: SandboxClient::unavailable(),
    })?;
    // No place, no engine, or not ours.
    let nothing_started = matches!(res.status().as_u16(), 401 | 429 | 503);
    answer(res).await.map_err(|error| Failed {
        error,
        nothing_started,
    })
}

/// The controller's answer: the value on success, an error that is safe to show otherwise.
async fn answer<T: serde::de::DeserializeOwned>(res: reqwest::Response) -> Result<T, Error> {
    let status = res.status().as_u16();
    if status == 204 {
        return serde_json::from_value(Value::Null).map_err(|_| SandboxClient::unavailable());
    }
    let body: Value = match res.json().await {
        Ok(body) => body,
        // A path this controller does not have answers nothing.
        Err(_) if status == 404 => Value::Null,
        Err(_) => return Err(SandboxClient::unavailable()),
    };
    let message = || {
        body["error"]
            .as_str()
            .unwrap_or("The sandbox could not run the program.")
            .chars()
            .take(300)
            .collect::<String>()
    };
    match status {
        200 => serde_json::from_value(body.clone()).map_err(|_| SandboxClient::unavailable()),
        422 => Err(Error::new(ErrorKind::Validation, message())),
        429 => {
            let e = Error::new(ErrorKind::RateLimited, message());
            Err(match serde_json::from_value(body["blocked"].clone()) {
                Ok(b) => e.blocked(b),
                Err(_) => e,
            })
        }
        404 => Err(Error::new(ErrorKind::NotFound, message())),
        401 => {
            tracing::error!("the sandbox refused the token (BRAGNAN_SANDBOX_TOKEN differs)");
            Err(SandboxClient::unavailable())
        }
        _ => Err(Error::new(ErrorKind::Unavailable, message())),
    }
}

/// A program running in the sandbox for as long as it is used (see [`crate::session`]).
pub struct SandboxSession {
    client: SandboxClient,
    /// Its ID on its machine.
    there: String,
    /// The one it is found again with, which also says the machine.
    id: String,
}

impl SandboxSession {
    /// The controller's ID of the session, to find it again with [`SandboxClient::session`].
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Sends a message; with `expect`, waits up to `wait` for the answer to that request ID.
    pub async fn exchange(
        &self,
        message: &Value,
        expect: Option<u64>,
        wait: Duration,
    ) -> Result<MessageReply, Error> {
        let secs = u32::try_from(wait.as_secs())
            .unwrap_or(MAX_WAIT)
            .clamp(1, MAX_WAIT);
        let req = MessageRequest {
            message: message.clone(),
            expect,
            timeout_secs: Some(secs),
        };
        self.client
            .send(
                reqwest::Method::POST,
                &format!("v1/sessions/{}/messages", self.there),
                Some(&req),
                Duration::from_secs(u64::from(secs) + 15),
            )
            .await
    }

    /// One request to the driver of an open workshop, and its answer; `None` when the workshop was stopped. What
    /// the driver refuses is a validation error, with its reason.
    pub(crate) async fn driver(&self, method: &str, params: Value) -> Result<Option<Value>, Error> {
        let request = u64::from(Uuid::new_v4().as_fields().0);
        let message = serde_json::json!({
            "jsonrpc": "2.0", "id": request, "method": method, "params": params
        });
        let wait = Duration::from_secs(MAX_WAIT.into());
        let reply = match self.exchange(&message, Some(request), wait).await {
            Ok(r) if r.ended => return Ok(None),
            Ok(r) => r,
            // Stopped between two requests.
            Err(e) if e.kind == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut answer = reply.reply.unwrap_or_default();
        match answer.get("error") {
            Some(refused) => Err(Error::new(
                ErrorKind::Validation,
                refused["message"]
                    .as_str()
                    .unwrap_or("The workshop could not do it."),
            )),
            None => Ok(Some(answer["result"].take())),
        }
    }

    /// Stops the program (errors are ignored: the controller closes idle sessions anyway).
    pub async fn close(self) {
        let _: Result<Value, Error> = self
            .client
            .send(
                reqwest::Method::DELETE,
                &format!("v1/sessions/{}", self.there),
                None::<&Value>,
                Duration::from_secs(30),
            )
            .await;
    }
}
