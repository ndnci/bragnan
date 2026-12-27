//! The WebAssembly sandbox (host API 1).
//!
//! An app is a core WebAssembly module. It may import only:
//! - `bragnan.host(ptr, len) -> i64`: the broker. The request is JSON (`{"op": ...}`), the reply is
//!   JSON (`{"ok": ...}` or `{"error": "..."}`) written into the app's memory.
//! - WASI preview 1, with nothing in it: no files, no environment, no arguments, no sockets. Clocks
//!   and randomness work; standard output and error go to a bounded log.
//!
//! It must export `memory`, `bragnan_alloc(len) -> ptr` and `bragnan_call(ptr, len) -> i64`, which
//! receives `{"tool": name, "args": {...}}` and returns `{"content", "summary"}` (content may be
//! any JSON; it reaches the model as text) or
//! `{"error", "invalid"}`. Results pack a pointer and a length: `(ptr << 32) | len`.
//!
//! An app may instead carry a JavaScript script (`"script"` in the manifest): the host runs it in
//! its own JavaScript runtime, itself such a module (`runtimes/js`, ADR-0046), which gets the
//! script with each call's input (`"source"`). Same sandbox, same limits, same broker. A Python
//! script (`.py`) runs the same way in the Python runtime (`runtimes/python`, ADR-0049), which
//! also gets the app API (`"prelude"`), when the instance has it (see [`crate::python`]).
//!
//! Every call gets a fresh instance (no state survives between calls but the app's storage), a
//! memory ceiling, a fuel budget and a wall-clock deadline. The broker only does what the manifest
//! declared: HTTPS to listed hosts through the egress guard, the app's own SQLite file, secrets
//! the user gave it (put in request headers by the host, never shown to the app), notifications.

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use wasmtime::{Caller, Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder, Trap};
use wasmtime_wasi::{WasiCtxBuilder, p1::WasiP1Ctx, p2::pipe::MemoryOutputPipe};
use zeroize::Zeroizing;

use crate::{
    AppError,
    manifest::{Manifest, host_allowed},
    package::Package,
    store::AppDb,
};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

const EPOCH_TICK: Duration = Duration::from_millis(10);
/// How often [`Runtime::keep_warm`] looks for the Python runtime's file.
const WARM_EVERY: Duration = Duration::from_secs(20);
const MAX_MESSAGE: usize = 1024 * 1024;
const MAX_OUTPUT: usize = 256 * 1024;
const MAX_LOG_LINES: usize = 100;
const MAX_LOG_LINE: usize = 500;
const MAX_HTTP_CALLS: u32 = 20;
const MAX_HTTP_BODY: usize = 2 * 1024 * 1024;
const MAX_NOTIFICATIONS: u32 = 3;
const STDIO_CAPACITY: usize = 16 * 1024;
/// Largest script a JavaScript app may carry.
pub const MAX_SCRIPT: usize = 1024 * 1024;
/// The JavaScript app runtime, built from `runtimes/js` by `build.rs`.
const JS_RUNTIME: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/js-runtime.wasm"));

/// An outbound request the app asked for, after the host checked it.
#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    pub url: url::Url,
    pub headers: Vec<(String, Zeroizing<String>)>,
    pub body: Vec<u8>,
    pub timeout: Duration,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// What the host provides to one call: wired to the egress guard, the vault and notifications by
/// the caller, replaced by fakes in tests.
pub trait Services: Send + Sync {
    fn fetch(&self, req: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, String>>;
    /// A secret the user gave this app, by its manifest name.
    fn secret(&self, name: &str) -> BoxFuture<'_, Option<Zeroizing<String>>>;
    fn notify(&self, title: String, body: String) -> BoxFuture<'_, Result<(), String>>;
}

/// Nothing: what a script's top-level code gets while it is checked, and a program that has no permission.
pub struct NoServices;

impl Services for NoServices {
    fn fetch(&self, _req: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, String>> {
        Box::pin(async { Err("no requests from here".to_string()) })
    }
    fn secret(&self, _name: &str) -> BoxFuture<'_, Option<Zeroizing<String>>> {
        Box::pin(async { None })
    }
    fn notify(&self, _title: String, _body: String) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Err("no notifications from here".to_string()) })
    }
}

/// Outbound HTTP through the egress guard: resolve, check every address, pin, no redirects.
pub async fn guarded_fetch(req: HttpRequest, policy: bragnan_net::Policy) -> Result<HttpResponse, String> {
    let client = bragnan_net::client_for(&req.url, policy, req.timeout)
        .await
        .map_err(|e| e.to_string())?;
    let method =
        reqwest::Method::from_bytes(req.method.as_bytes()).map_err(|_| "invalid method".to_string())?;
    let mut builder = client.request(method, req.url.clone());
    for (k, v) in &req.headers {
        builder = builder.header(k.as_str(), v.as_str());
    }
    if !req.body.is_empty() {
        builder = builder.body(req.body.clone());
    }
    let mut resp = builder
        .send()
        .await
        .map_err(|_| "the request failed".to_string())?;
    let status = resp.status().as_u16();
    let headers = resp
        .headers()
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.to_string(), v.to_string())))
        .collect();
    let mut body = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|_| "the response was cut".to_string())?
    {
        if body.len() + chunk.len() > MAX_HTTP_BODY {
            return Err("the response is larger than 2 MB".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

/// A compiled app, ready to call.
pub struct LoadedApp {
    pub manifest: Manifest,
    pub checksum: String,
    module: Module,
    /// The app's script, given to its runtime with each call.
    script: Option<Arc<str>>,
    /// The script is Python: it runs in the Python runtime, with the app API.
    python: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolResult {
    pub content: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CallOutcome {
    pub result: Result<ToolResult, CallError>,
    /// What the app logged (bounded), for the developer view and diagnostics.
    pub logs: Vec<String>,
    pub fuel_used: u64,
    pub http_calls: u32,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CallError {
    /// The app says the arguments are wrong: the model may correct itself.
    #[error("{0}")]
    Invalid(String),
    /// The app reported a failure.
    #[error("{0}")]
    Failed(String),
    #[error("the app used all of its compute budget")]
    OutOfFuel,
    #[error("the app took too long")]
    Timeout,
    #[error("the app needed more memory than it may use")]
    OutOfMemory,
    #[error("the app crashed")]
    Crashed,
    #[error("the app answered in an unexpected format: {0}")]
    Protocol(String),
}

/// Per-call state, owned by the store.
struct State {
    wasi: WasiP1Ctx,
    limits: StoreLimits,
    env: Arc<CallEnv>,
    logs: Vec<String>,
    http_calls: u32,
    notifications: u32,
}

struct CallEnv {
    manifest: Manifest,
    services: Arc<dyn Services>,
    data: Option<AppDb>,
}

pub struct Runtime {
    engine: Engine,
    linker: Linker<State>,
    cache: Mutex<HashMap<String, Arc<LoadedApp>>>,
    /// The JavaScript runtime, compiled on first use and shared by every JavaScript app.
    js: OnceLock<Module>,
    /// The apps folder, where the Python runtime is kept when Python apps are on.
    apps_dir: Option<PathBuf>,
    /// The Python runtime, compiled on first use while its file is there (ADR-0049).
    python: Mutex<Option<Module>>,
    /// Held while a script runtime compiles, so that it compiles once.
    compiling: Mutex<()>,
    _ticker: Arc<()>,
}

impl Runtime {
    pub fn new() -> Result<Self, AppError> {
        let mut config = Config::new();
        config.consume_fuel(true);
        config.epoch_interruption(true);
        config.max_wasm_stack(1024 * 1024);
        let engine = Engine::new(&config).map_err(|e| AppError::Runtime(e.to_string()))?;

        let mut linker: Linker<State> = Linker::new(&engine);
        wasmtime_wasi::p1::add_to_linker_async(&mut linker, |s: &mut State| &mut s.wasi)
            .map_err(|e| AppError::Runtime(e.to_string()))?;
        linker
            .func_wrap_async(
                "bragnan",
                "host",
                |caller: Caller<'_, State>, (ptr, len): (i32, i32)| Box::new(host_call(caller, ptr, len)),
            )
            .map_err(|e| AppError::Runtime(e.to_string()))?;

        // Wall-clock deadlines: a ticker advances the engine's epoch until the runtime is dropped.
        let alive = Arc::new(());
        let weak: Weak<()> = Arc::downgrade(&alive);
        let ticking = engine.clone();
        std::thread::Builder::new()
            .name("bragnan-apps-epoch".into())
            .spawn(move || {
                while weak.strong_count() > 0 {
                    std::thread::sleep(EPOCH_TICK);
                    ticking.increment_epoch();
                }
            })
            .map_err(|e| AppError::Runtime(e.to_string()))?;
        Ok(Self {
            engine,
            linker,
            cache: Mutex::new(HashMap::new()),
            js: OnceLock::new(),
            apps_dir: None,
            python: Mutex::new(None),
            compiling: Mutex::new(()),
            _ticker: alive,
        })
    }

    /// Runs Python apps with the runtime kept in this apps folder, while it is there.
    #[must_use]
    pub fn with_apps_dir(mut self, dir: PathBuf) -> Self {
        self.apps_dir = Some(dir);
        self
    }

    /// Uses these bytes as the Python runtime: only the pinned runtime is accepted.
    pub fn set_python(&self, wasm: &[u8]) -> Result<(), AppError> {
        crate::python::check(wasm).map_err(AppError::Runtime)?;
        let module = self.compile(wasm)?;
        if let Ok(mut p) = self.python.lock() {
            *p = Some(module);
        }
        Ok(())
    }

    /// Whether Python apps can run here: the runtime was given, or its file is in the apps
    /// folder. A runtime whose file was deleted (Python apps turned off) is dropped.
    pub fn python_available(&self) -> bool {
        let on_disk = self.apps_dir.as_ref().map(|d| crate::python::path(d).is_file());
        match on_disk {
            Some(true) => true,
            Some(false) => {
                if let Ok(mut p) = self.python.lock() {
                    *p = None;
                }
                false
            }
            None => self.python.lock().is_ok_and(|p| p.is_some()),
        }
    }

    /// The Python runtime module (compiled once while its file stays: several seconds).
    fn python_runtime(&self) -> Result<Module, AppError> {
        const OFF: &str = "Python apps are not turned on on this instance";
        if !self.python_available() {
            return Err(AppError::Runtime(OFF.into()));
        }
        if let Some(m) = self.python.lock().ok().and_then(|p| p.clone()) {
            return Ok(m);
        }
        let _compiling = self.compiling.lock();
        if let Some(m) = self.python.lock().ok().and_then(|p| p.clone()) {
            return Ok(m);
        }
        let dir = self
            .apps_dir
            .as_ref()
            .ok_or_else(|| AppError::Runtime(OFF.into()))?;
        let wasm = crate::python::read(dir)
            .map_err(AppError::Runtime)?
            .ok_or_else(|| AppError::Runtime(OFF.into()))?;
        self.set_python(&wasm)?;
        self.python
            .lock()
            .ok()
            .and_then(|p| p.clone())
            .ok_or_else(|| AppError::Runtime(OFF.into()))
    }

    /// Compiles (once per checksum) and checks the module's imports and exports; for a JavaScript
    /// app, checks the script is text and readies the JavaScript runtime.
    pub fn load(&self, package: &Package) -> Result<Arc<LoadedApp>, AppError> {
        if package.manifest.script.is_some() {
            let script = package
                .script()
                .ok_or_else(|| AppError::Runtime("the app has no script".into()))?;
            return self.prepare_script(&package.manifest, &package.checksum, script);
        }
        let wasm = package
            .module()
            .ok_or_else(|| AppError::Runtime("the app has no module".into()))?;
        self.prepare(&package.manifest, &package.checksum, wasm)
    }

    pub fn prepare(
        &self,
        manifest: &Manifest,
        checksum: &str,
        wasm: &[u8],
    ) -> Result<Arc<LoadedApp>, AppError> {
        if let Some(app) = self.cache.lock().ok().and_then(|c| c.get(checksum).cloned()) {
            return Ok(app);
        }
        let module = self.compile(wasm)?;
        Ok(self.keep(manifest, checksum, module, None))
    }

    /// Readies an app written as a script: it runs in the JavaScript or the Python runtime.
    pub fn prepare_script(
        &self,
        manifest: &Manifest,
        checksum: &str,
        script: &[u8],
    ) -> Result<Arc<LoadedApp>, AppError> {
        if let Some(app) = self.cached(checksum) {
            return Ok(app);
        }
        if script.len() > MAX_SCRIPT {
            return Err(AppError::Module("the script is larger than 1 MB".into()));
        }
        let source = std::str::from_utf8(script)
            .map_err(|_| AppError::Module("the script is not UTF-8 text".into()))?;
        let module = if manifest.is_python() {
            self.python_runtime()?
        } else {
            self.js_runtime()?
        };
        Ok(self.keep(manifest, checksum, module, Some(source.into())))
    }

    fn keep(
        &self,
        manifest: &Manifest,
        checksum: &str,
        module: Module,
        script: Option<Arc<str>>,
    ) -> Arc<LoadedApp> {
        let app = Arc::new(LoadedApp {
            manifest: manifest.clone(),
            checksum: checksum.to_string(),
            python: script.is_some() && manifest.is_python(),
            module,
            script,
        });
        if let Ok(mut c) = self.cache.lock() {
            c.insert(checksum.to_string(), app.clone());
        }
        app
    }

    /// The JavaScript runtime module (compiled once: under a second in a release build).
    fn js_runtime(&self) -> Result<Module, AppError> {
        if let Some(m) = self.js.get() {
            return Ok(m.clone());
        }
        let _compiling = self.compiling.lock();
        if let Some(m) = self.js.get() {
            return Ok(m.clone());
        }
        let module = self.compile(JS_RUNTIME)?;
        Ok(self.js.get_or_init(|| module).clone())
    }

    /// Compiles the script runtimes ahead of the first call, in a thread of its own: the
    /// JavaScript one now, the Python one now and whenever its file appears (Python apps turned
    /// on), so that no request waits for a compilation (about 2 s for Python). A Python runtime
    /// whose file went is dropped. The thread ends soon after the runtime is dropped.
    pub fn keep_warm(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let started = std::thread::Builder::new()
            .name("bragnan-apps-warm".into())
            .spawn(move || {
                loop {
                    let Some(rt) = weak.upgrade() else { return };
                    rt.warm_now();
                    drop(rt);
                    std::thread::sleep(WARM_EVERY);
                }
            });
        if let Err(e) = started {
            tracing::warn!(error = %e, "app runtimes are compiled on first use");
        }
    }

    /// One pass of [`Self::keep_warm`]: compiles the script runtimes not compiled yet.
    pub fn warm_now(&self) {
        if let Err(e) = self.js_runtime() {
            tracing::warn!(error = %e, "the JavaScript app runtime does not compile");
        }
        if self.python_available() && !self.python_ready() {
            let started = std::time::Instant::now();
            match self.python_runtime() {
                Ok(_) => tracing::info!(
                    elapsed_ms = started.elapsed().as_millis(),
                    "Python app runtime ready"
                ),
                Err(e) => tracing::warn!(error = %e, "the Python app runtime does not compile"),
            }
        }
    }

    /// Whether the Python runtime is compiled and ready for calls.
    pub fn python_ready(&self) -> bool {
        self.python.lock().is_ok_and(|p| p.is_some())
    }

    /// Checks a JavaScript app beyond loading: its script runs and registers exactly the tools
    /// its manifest declares. Its top-level code gets no host services. Other apps: [`Self::load`].
    pub async fn verify(&self, package: &Package) -> Result<Arc<LoadedApp>, AppError> {
        let app = self.load(package)?;
        if app.script.is_none() {
            return Ok(app);
        }
        let input = with_script(&app, json!({"check": true}));
        let outcome = self.run(&app, Arc::new(NoServices), None, input).await;
        let found = match outcome.result {
            Ok(r) => serde_json::from_str::<Vec<String>>(&r.content)
                .map_err(|_| AppError::Module("the script check answered in an unexpected format".into()))?,
            Err(e) => return Err(AppError::Module(format!("the script does not run: {e}"))),
        };
        let declared: Vec<&str> = package.manifest.tools.iter().map(|t| t.name.as_str()).collect();
        if let Some(missing) = declared.iter().find(|t| !found.iter().any(|f| f == *t)) {
            let how = if app.python {
                format!("@bragnan.tool above def {missing}(...)")
            } else {
                format!("bragnan.tools({{ {missing}(args) {{ ... }} }})")
            };
            return Err(AppError::Module(format!(
                "the script does not register the tool {missing} ({how})"
            )));
        }
        if let Some(extra) = found.iter().find(|f| !declared.contains(&f.as_str())) {
            return Err(AppError::Module(format!(
                "the script registers {extra}, which the manifest does not declare"
            )));
        }
        Ok(app)
    }

    /// A compiled app, if this checksum was loaded before.
    pub fn cached(&self, checksum: &str) -> Option<Arc<LoadedApp>> {
        self.cache.lock().ok().and_then(|c| c.get(checksum).cloned())
    }

    /// Forgets compiled modules (after an uninstall or a revocation).
    pub fn evict(&self, checksum: &str) {
        if let Ok(mut c) = self.cache.lock() {
            c.remove(checksum);
        }
    }

    pub fn compile(&self, wasm: &[u8]) -> Result<Module, AppError> {
        if !wasm.starts_with(b"\0asm") {
            return Err(AppError::Module("not a binary WebAssembly module".into()));
        }
        let module = Module::new(&self.engine, wasm)
            .map_err(|e| AppError::Module(format!("not a valid module: {e}")))?;
        for import in module.imports() {
            let ok = match import.module() {
                "bragnan" => import.name() == "host",
                "wasi_snapshot_preview1" => true,
                _ => false,
            };
            if !ok {
                return Err(AppError::Module(format!(
                    "the module imports {}.{}, which the host does not provide",
                    import.module(),
                    import.name()
                )));
            }
        }
        for export in ["memory", "bragnan_alloc", "bragnan_call"] {
            if module.get_export(export).is_none() {
                return Err(AppError::Module(format!("the module must export {export}")));
            }
        }
        Ok(module)
    }

    /// Runs one tool call in a fresh instance.
    pub async fn call(
        &self,
        app: &LoadedApp,
        services: Arc<dyn Services>,
        data: Option<AppDb>,
        tool: &str,
        args: Value,
    ) -> CallOutcome {
        if app.python && !self.python_available() {
            return CallOutcome {
                result: Err(CallError::Failed(
                    "Python apps are turned off on this instance".into(),
                )),
                logs: Vec::new(),
                fuel_used: 0,
                http_calls: 0,
            };
        }
        let input = with_script(app, json!({"tool": tool, "args": args}));
        self.run(app, services, data, input).await
    }

    async fn run(
        &self,
        app: &LoadedApp,
        services: Arc<dyn Services>,
        data: Option<AppDb>,
        input: Value,
    ) -> CallOutcome {
        let limits = app.manifest.limits;
        let stdout = MemoryOutputPipe::new(STDIO_CAPACITY);
        let stderr = MemoryOutputPipe::new(STDIO_CAPACITY);
        let wasi = WasiCtxBuilder::new()
            .stdout(stdout.clone())
            .stderr(stderr.clone())
            .allow_blocking_current_thread(false)
            .build_p1();
        let state = State {
            wasi,
            limits: StoreLimitsBuilder::new()
                .memory_size(limits.memory_mb as usize * 1024 * 1024)
                .instances(1)
                .memories(1)
                .tables(4)
                .table_elements(100_000)
                .trap_on_grow_failure(true)
                .build(),
            env: Arc::new(CallEnv {
                manifest: app.manifest.clone(),
                services,
                data: if app.manifest.permissions.storage.is_some() {
                    data
                } else {
                    None
                },
            }),
            logs: Vec::new(),
            http_calls: 0,
            notifications: 0,
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        let _ = store.set_fuel(limits.fuel);
        // Yield to the async runtime regularly so the deadline below can also cancel the call.
        let _ = store.fuel_async_yield_interval(Some(1_000_000));
        store.set_epoch_deadline(u64::from(limits.timeout_ms) / EPOCH_TICK.as_millis() as u64 + 1);
        store.epoch_deadline_trap();

        let input = input.to_string();
        let deadline = Duration::from_millis(u64::from(limits.timeout_ms) + 1000);
        let result = match tokio::time::timeout(deadline, self.invoke(&mut store, &app.module, input)).await {
            Ok(r) => r,
            Err(_) => Err(CallError::Timeout),
        };
        let fuel_used = limits.fuel.saturating_sub(store.get_fuel().unwrap_or(0));
        let state = store.into_data();
        let mut logs = state.logs;
        for (stream, pipe) in [("stdout", stdout), ("stderr", stderr)] {
            for line in String::from_utf8_lossy(&pipe.contents())
                .lines()
                .filter(|l| !l.trim().is_empty())
            {
                push_log(&mut logs, format!("{stream}: {line}"));
            }
        }
        CallOutcome {
            result,
            logs,
            fuel_used,
            http_calls: state.http_calls,
        }
    }

    async fn invoke(
        &self,
        store: &mut Store<State>,
        module: &Module,
        input: String,
    ) -> Result<ToolResult, CallError> {
        let instance = self
            .linker
            .instantiate_async(&mut *store, module)
            .await
            .map_err(classify)?;
        let alloc = instance
            .get_typed_func::<i32, i32>(&mut *store, "bragnan_alloc")
            .map_err(|_| CallError::Protocol("bragnan_alloc has the wrong signature".into()))?;
        let call = instance
            .get_typed_func::<(i32, i32), i64>(&mut *store, "bragnan_call")
            .map_err(|_| CallError::Protocol("bragnan_call has the wrong signature".into()))?;
        let memory = instance
            .get_memory(&mut *store, "memory")
            .ok_or_else(|| CallError::Protocol("no exported memory".into()))?;

        let len = i32::try_from(input.len()).map_err(|_| CallError::Protocol("input too large".into()))?;
        let ptr = alloc.call_async(&mut *store, len).await.map_err(classify)?;
        memory
            .write(
                &mut *store,
                usize::try_from(ptr).unwrap_or(usize::MAX),
                input.as_bytes(),
            )
            .map_err(|_| CallError::Protocol("bragnan_alloc returned an invalid pointer".into()))?;
        let packed = call.call_async(&mut *store, (ptr, len)).await.map_err(classify)?;
        let (out_ptr, out_len) = unpack(packed);
        if out_len > MAX_OUTPUT {
            return Err(CallError::Protocol("the result is larger than 256 KB".into()));
        }
        let mut buf = vec![0u8; out_len];
        memory
            .read(&*store, out_ptr, &mut buf)
            .map_err(|_| CallError::Protocol("the result points outside the app's memory".into()))?;
        let v: Value =
            serde_json::from_slice(&buf).map_err(|_| CallError::Protocol("the result is not JSON".into()))?;
        if let Some(err) = v.get("error").and_then(Value::as_str) {
            let msg: String = err.chars().take(1000).collect();
            return Err(if v.get("invalid").and_then(Value::as_bool).unwrap_or(false) {
                CallError::Invalid(msg)
            } else {
                CallError::Failed(msg)
            });
        }
        // Structured content is given to the model as JSON text.
        let content = match v.get("content") {
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
            None => return Err(CallError::Protocol("expected {\"content\", \"summary\"}".into())),
        };
        let summary = v
            .get("summary")
            .and_then(Value::as_str)
            .ok_or_else(|| CallError::Protocol("expected {\"content\", \"summary\"}".into()))?;
        Ok(ToolResult {
            content,
            summary: summary.chars().take(200).collect(),
        })
    }
}

fn unpack(packed: i64) -> (usize, usize) {
    let p = packed as u64;
    ((p >> 32) as usize, (p & 0xffff_ffff) as usize)
}

fn pack(ptr: i32, len: usize) -> i64 {
    ((u64::from(ptr as u32) << 32) | (len as u64 & 0xffff_ffff)) as i64
}

fn classify(e: wasmtime::Error) -> CallError {
    match e.downcast_ref::<Trap>() {
        Some(Trap::OutOfFuel) => CallError::OutOfFuel,
        Some(Trap::Interrupt) => CallError::Timeout,
        _ => {
            // The memory limiter's refusal is an error in the cause chain, not a trap code.
            let s = format!("{e:?}");
            if s.contains("growing memory") || s.contains("memory minimum size") {
                CallError::OutOfMemory
            } else if s.contains("Exited with i32 exit status 0") {
                CallError::Failed("the app exited without answering".into())
            } else {
                CallError::Crashed
            }
        }
    }
}

fn push_log(logs: &mut Vec<String>, line: String) {
    if logs.len() < MAX_LOG_LINES {
        logs.push(line.chars().take(MAX_LOG_LINE).collect());
    }
}

/// `bragnan.host`: reads the request, runs it, writes the reply into the app's memory.
async fn host_call(mut caller: Caller<'_, State>, ptr: i32, len: i32) -> wasmtime::Result<i64> {
    let memory = caller
        .get_export("memory")
        .and_then(|e| e.into_memory())
        .ok_or_else(|| wasmtime::Error::msg("no exported memory"))?;
    let len = usize::try_from(len).unwrap_or(usize::MAX);
    let reply = if len > MAX_MESSAGE {
        json!({"error": "the request is larger than 1 MB"})
    } else {
        let mut buf = vec![0u8; len];
        memory
            .read(&caller, usize::try_from(ptr).unwrap_or(usize::MAX), &mut buf)
            .map_err(|_| wasmtime::Error::msg("the request points outside the app's memory"))?;
        match serde_json::from_slice::<Value>(&buf) {
            Ok(req) => match broker(&mut caller, req).await {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            Err(_) => json!({"error": "the request is not JSON"}),
        }
    };
    let bytes = reply.to_string().into_bytes();
    let alloc = caller
        .get_export("bragnan_alloc")
        .and_then(|e| e.into_func())
        .ok_or_else(|| wasmtime::Error::msg("no bragnan_alloc"))?
        .typed::<i32, i32>(&caller)?;
    let out = alloc.call_async(&mut caller, i32::try_from(bytes.len())?).await?;
    memory.write(&mut caller, usize::try_from(out).unwrap_or(usize::MAX), &bytes)?;
    Ok(pack(out, bytes.len()))
}

#[derive(Deserialize)]
struct HttpOp {
    #[serde(default = "get")]
    method: String,
    url: String,
    #[serde(default)]
    headers: Vec<(String, String)>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    body_base64: Option<String>,
}

fn get() -> String {
    "GET".into()
}

#[derive(Deserialize)]
struct DbOp {
    sql: String,
    #[serde(default)]
    params: Vec<Value>,
}

async fn broker(caller: &mut Caller<'_, State>, req: Value) -> Result<Value, String> {
    let env = caller.data().env.clone();
    let op = req
        .get("op")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    match op.as_str() {
        "log" => {
            let msg = req.get("message").and_then(Value::as_str).unwrap_or_default();
            push_log(&mut caller.data_mut().logs, msg.to_string());
            Ok(Value::Null)
        }
        "http" => {
            let state = caller.data_mut();
            if state.http_calls >= MAX_HTTP_CALLS {
                return Err(format!("at most {MAX_HTTP_CALLS} requests per call"));
            }
            state.http_calls += 1;
            let op: HttpOp = serde_json::from_value(req).map_err(|e| format!("invalid http request: {e}"))?;
            http(&env, op).await
        }
        "db.query" | "db.execute" => {
            let db = env.data.as_ref().ok_or("the app has no storage permission")?;
            let q: DbOp = serde_json::from_value(req).map_err(|e| format!("invalid db request: {e}"))?;
            if q.sql.len() > 100_000 {
                return Err("the statement is too long".into());
            }
            if op == "db.query" {
                db.query(q.sql, q.params).await
            } else {
                db.execute(q.sql, q.params).await
            }
        }
        "notify" => {
            if !env.manifest.permissions.notifications {
                return Err("the app has no notifications permission".into());
            }
            let state = caller.data_mut();
            if state.notifications >= MAX_NOTIFICATIONS {
                return Err(format!("at most {MAX_NOTIFICATIONS} notifications per call"));
            }
            state.notifications += 1;
            let text = |k: &str, max: usize| -> String {
                req.get(k)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .chars()
                    .take(max)
                    .collect()
            };
            let title = text("title", 120);
            if title.trim().is_empty() {
                return Err("a notification needs a title".into());
            }
            env.services.notify(title, text("body", 1000)).await?;
            Ok(Value::Null)
        }
        "" => Err("the request needs an \"op\"".into()),
        other => Err(format!("unknown operation \"{other}\"")),
    }
}

/// Checks a request against the manifest, puts the secrets in, sends it, and takes the secrets out
/// of the reply before the app sees it.
async fn http(env: &CallEnv, op: HttpOp) -> Result<Value, String> {
    let url = bragnan_net::validate_url(&op.url).map_err(|e| e.to_string())?;
    if url.scheme() != "https" {
        return Err("apps may only use https:// URLs".into());
    }
    let host = url.host_str().unwrap_or_default().to_string();
    if !host_allowed(&env.manifest.permissions.network, &host) {
        return Err(format!("{host} is not in the app's network permissions"));
    }
    let method = op.method.to_ascii_uppercase();
    if !matches!(
        method.as_str(),
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD"
    ) {
        return Err(format!("method {method} is not allowed"));
    }
    if op.headers.len() > 32 {
        return Err("too many headers".into());
    }
    let mut secrets: Vec<Zeroizing<String>> = Vec::new();
    let mut headers = Vec::with_capacity(op.headers.len());
    for (name, value) in op.headers {
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "host" | "content-length" | "connection" | "transfer-encoding"
        ) || lower.starts_with("proxy-")
        {
            return Err(format!("header {name} is set by the host"));
        }
        headers.push((
            name,
            Zeroizing::new(fill_secrets(env, &value, &mut secrets).await?),
        ));
    }
    let body = match (op.body, op.body_base64) {
        (Some(_), Some(_)) => return Err("give body or body_base64, not both".into()),
        (Some(t), None) => t.into_bytes(),
        (None, Some(b)) => STANDARD
            .decode(b)
            .map_err(|_| "body_base64 is not base64".to_string())?,
        (None, None) => Vec::new(),
    };
    if body.len() > MAX_HTTP_BODY {
        return Err("the request body is larger than 2 MB".into());
    }
    let timeout = Duration::from_millis(u64::from(env.manifest.limits.timeout_ms));
    let resp = env
        .services
        .fetch(HttpRequest {
            method,
            url,
            headers,
            body,
            timeout,
        })
        .await?;
    let redact = |text: String| -> String {
        secrets
            .iter()
            .filter(|s| s.len() >= 4)
            .fold(text, |t, s| t.replace(s.as_str(), "[secret]"))
    };
    let headers: Vec<(String, String)> = resp.headers.into_iter().map(|(k, v)| (k, redact(v))).collect();
    let body = match String::from_utf8(resp.body) {
        Ok(text) => json!({"status": resp.status, "headers": headers, "body": redact(text)}),
        Err(e) => {
            let bytes = e.into_bytes();
            json!({"status": resp.status, "headers": headers, "body_base64": STANDARD.encode(bytes)})
        }
    };
    Ok(body)
}

/// Replaces `{{secret.NAME}}` with the secret the user gave the app. Only declared names work.
async fn fill_secrets(
    env: &CallEnv,
    value: &str,
    used: &mut Vec<Zeroizing<String>>,
) -> Result<String, String> {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find("{{secret.") {
        out.push_str(&rest[..start]);
        let after = &rest[start + "{{secret.".len()..];
        let end = after.find("}}").ok_or("unclosed {{secret.…}}")?;
        let name = &after[..end];
        if !env.manifest.permissions.secrets.iter().any(|s| s.name == name) {
            return Err(format!("secret {name} is not declared in the manifest"));
        }
        let secret = env
            .services
            .secret(name)
            .await
            .ok_or_else(|| format!("secret {name} has not been set up yet"))?;
        out.push_str(&secret);
        used.push(secret);
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

/// A call's input with the app's script, and the app API for Python.
fn with_script(app: &LoadedApp, mut input: Value) -> Value {
    if let Some(script) = &app.script {
        input["source"] = Value::String(script.to_string());
        if app.python {
            input["prelude"] = Value::String(crate::python::PRELUDE.into());
        }
    }
    input
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;
