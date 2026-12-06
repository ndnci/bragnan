//! Native tests: answer the app's host requests yourself.
//!
//! ```
//! use bragnan_app::{json, testing};
//!
//! testing::mock(|req| match req["op"].as_str() {
//!     Some("http") => Ok(json!({"status": 200, "headers": [], "body": "{\"t\": 21}"})),
//!     _ => Err("not in this test".into()),
//! });
//! ```

use std::cell::RefCell;

use serde_json::{Value, json};

use crate::HostError;

type Handler = Box<dyn Fn(&Value) -> Result<Value, String>>;

thread_local! {
    static HOST: RefCell<Option<Handler>> = const { RefCell::new(None) };
}

/// Answers every host request on this thread with `handler` (an `Err` is a refusal).
pub fn mock(handler: impl Fn(&Value) -> Result<Value, String> + 'static) {
    HOST.with(|h| *h.borrow_mut() = Some(Box::new(handler)));
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn answer(request: &[u8]) -> Result<Vec<u8>, HostError> {
    let req: Value = serde_json::from_slice(request).map_err(|e| HostError(e.to_string()))?;
    let reply = HOST.with(|h| match h.borrow().as_ref() {
        Some(f) => match f(&req) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e}),
        },
        None => json!({"error": "no host in native tests: call bragnan_app::testing::mock first"}),
    });
    Ok(serde_json::to_vec(&reply).unwrap_or_default())
}
