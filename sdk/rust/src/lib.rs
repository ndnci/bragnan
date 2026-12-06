//! Write Bragnan apps in Rust.
//!
//! An app is a WebAssembly module whose tools the assistant can call. Declare each tool in
//! `manifest.json`, write it as a function taking its arguments, and export them all:
//!
//! ```no_run
//! use bragnan_app::{Error, Output, export, http};
//! use serde::Deserialize;
//!
//! #[derive(Deserialize)]
//! struct Args {
//!     place: String,
//! }
//!
//! fn forecast(args: Args) -> Result<Output, Error> {
//!     let url = format!("https://api.example.org/forecast?q={}", http::encode(&args.place));
//!     let weather: serde_json::Value = http::get(&url).send()?.json()?;
//!     Ok(Output::json(weather, format!("Forecast for {}", args.place)))
//! }
//!
//! export! {
//!     "forecast" => forecast,
//! }
//! ```
//!
//! Build with `cargo build --release --target wasm32-unknown-unknown` and put the `.wasm` file in
//! the app folder. Everything outside the module goes through the host, which only allows what the
//! manifest declares and the user accepted: [`http`] to listed hosts, [`db`] (the app's own SQLite
//! database), [`notify`], and [`log`].
//!
//! Outside WebAssembly (in `cargo test`), host calls go to [`testing::mock`], so tools can be unit
//! tested natively.

use serde::{Serialize, de::DeserializeOwned};
pub use serde_json::{Value, json};

#[doc(hidden)]
pub mod abi;
pub mod db;
pub mod http;
pub mod testing;

/// What a tool returns: `content` goes to the model (text, or JSON it reads as text) and
/// `summary` is the one line people see in Activity.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub content: Value,
    pub summary: String,
}

impl Output {
    pub fn text(content: impl Into<String>, summary: impl Into<String>) -> Self {
        Self {
            content: Value::String(content.into()),
            summary: summary.into(),
        }
    }

    pub fn json(content: impl Serialize, summary: impl Into<String>) -> Self {
        Self {
            content: serde_json::to_value(content).unwrap_or(Value::Null),
            summary: summary.into(),
        }
    }
}

/// Why a tool did not work.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The arguments are wrong; the model may try again with better ones.
    Invalid(String),
    /// Something failed; the message is shown to the model and the user.
    Failed(String),
}

impl Error {
    pub fn invalid(msg: impl Into<String>) -> Self {
        Self::Invalid(msg.into())
    }

    pub fn failed(msg: impl Into<String>) -> Self {
        Self::Failed(msg.into())
    }
}

/// The host refused or could not do something.
#[derive(Debug, Clone, PartialEq)]
pub struct HostError(pub String);

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for HostError {}

impl From<HostError> for Error {
    fn from(e: HostError) -> Self {
        Error::Failed(e.0)
    }
}

/// Sends one request to the host broker. The typed helpers ([`http`], [`db`], [`notify`],
/// [`log`]) are built on this.
pub fn host(request: &Value) -> Result<Value, HostError> {
    let raw = abi::host_call(&serde_json::to_vec(request).unwrap_or_default())?;
    let reply: Value = serde_json::from_slice(&raw)
        .map_err(|_| HostError("the host answered in an unexpected format".into()))?;
    if let Some(e) = reply.get("error").and_then(Value::as_str) {
        return Err(HostError(e.to_string()));
    }
    Ok(reply.get("ok").cloned().unwrap_or(Value::Null))
}

/// Adds a line to the call's log (visible to developers, never to the model).
pub fn log(message: impl AsRef<str>) {
    let _ = host(&json!({"op": "log", "message": message.as_ref()}));
}

/// Notifies the user who runs the app (needs `"notifications": true`; at most three per call).
pub fn notify(title: impl AsRef<str>, body: impl AsRef<str>) -> Result<(), HostError> {
    host(&json!({"op": "notify", "title": title.as_ref(), "body": body.as_ref()})).map(|_| ())
}

/// A tool: its arguments are decoded from JSON before it runs.
#[doc(hidden)]
pub fn handle<A: DeserializeOwned>(args: Value, f: fn(A) -> Result<Output, Error>) -> Result<Output, Error> {
    let args: A =
        serde_json::from_value(args).map_err(|e| Error::invalid(format!("invalid arguments: {e}")))?;
    f(args)
}

/// A tool after argument decoding, as [`export!`] registers it.
#[doc(hidden)]
pub type ToolFn = fn(Value) -> Result<Output, Error>;

/// Routes `{"tool", "args"}` to the matching tool and encodes the result.
#[doc(hidden)]
pub fn dispatch(input: &[u8], tools: &[(&str, ToolFn)]) -> Vec<u8> {
    let reply = match serde_json::from_slice::<Value>(input) {
        Ok(req) => {
            let name = req.get("tool").and_then(Value::as_str).unwrap_or_default();
            let args = req.get("args").cloned().unwrap_or(Value::Null);
            match tools.iter().find(|(n, _)| *n == name) {
                Some((_, f)) => match f(args) {
                    Ok(o) => json!({"content": o.content, "summary": o.summary}),
                    Err(Error::Invalid(m)) => json!({"error": m, "invalid": true}),
                    Err(Error::Failed(m)) => json!({"error": m}),
                },
                None => json!({"error": format!("unknown tool {name}"), "invalid": true}),
            }
        }
        Err(_) => json!({"error": "the request is not JSON"}),
    };
    serde_json::to_vec(&reply).unwrap_or_default()
}

/// Exports the app's tools: `"name" => function` for each tool in the manifest.
#[macro_export]
macro_rules! export {
    ($($name:literal => $f:path),* $(,)?) => {
        #[cfg(target_arch = "wasm32")]
        #[unsafe(no_mangle)]
        pub extern "C" fn bragnan_alloc(len: i32) -> i32 {
            $crate::abi::alloc(len)
        }

        #[cfg(target_arch = "wasm32")]
        #[unsafe(no_mangle)]
        pub extern "C" fn bragnan_call(ptr: i32, len: i32) -> i64 {
            let input = $crate::abi::take(ptr, len);
            $crate::abi::give($crate::dispatch(&input, &[$(($name, |v| $crate::handle(v, $f))),*]))
        }

        /// Calls a tool the way the host does (for native tests).
        #[cfg(not(target_arch = "wasm32"))]
        #[allow(dead_code)]
        pub fn call_tool(tool: &str, args: $crate::Value) -> $crate::Value {
            let input = $crate::json!({"tool": tool, "args": args}).to_string();
            let out = $crate::dispatch(input.as_bytes(), &[$(($name, |v| $crate::handle(v, $f))),*]);
            ::serde_json::from_slice(&out).unwrap_or($crate::Value::Null)
        }
    };
}
