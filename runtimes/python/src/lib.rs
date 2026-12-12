//! Runs Bragnan apps written in Python (ADR-0049).
//!
//! This module is an ordinary app module for the host (host API 1): it imports `bragnan.host` and
//! exports `memory`, `bragnan_alloc` and `bragnan_call`. The host sends each call's input with
//! the app's script and the app API (`{"tool", "args", "source", "prelude"}`): every call starts
//! a new interpreter, runs the API, the script, then the tool. The interpreter is RustPython,
//! written in Rust, built without files, sockets, processes or threads: everything goes through
//! the host broker, which only allows what the manifest declares.
//!
//! The app API lives in the server (`crates/apps/src/python/prelude.py`), so this module only
//! changes with the interpreter: servers download it, checked against a pinned SHA-256.

mod abi;

use std::cell::RefCell;

use rustpython::InterpreterBuilderExt;
use rustpython_vm::{PyRef, VirtualMachine, builtins::PyBaseException, pymodule};

thread_local! {
    /// The call's input, as the host sent it, for `_bragnan.input()`.
    static INPUT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Reads the request, runs the app API it carries, then the call (`__bragnan_main`).
const BOOT: &str = r#"
import _bragnan, json
__bragnan_request = json.loads(_bragnan.input())
exec(compile(__bragnan_request.pop("prelude", ""), "<bragnan>", "exec"), globals())
__bragnan_out = __bragnan_main(__bragnan_request)
"#;

#[pymodule]
mod _bragnan {
    use rustpython_vm::builtins::PyStrRef;

    /// The call's input (JSON text).
    #[pyfunction]
    fn input() -> String {
        super::INPUT.with(|i| i.borrow().clone())
    }

    /// Sends one JSON request to the broker and returns its JSON reply.
    #[pyfunction]
    fn host(request: PyStrRef) -> String {
        let reply = super::abi::host_call(request.to_string_lossy().as_bytes());
        String::from_utf8_lossy(&reply).into_owned()
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn bragnan_alloc(len: i32) -> i32 {
    abi::alloc(len)
}

#[unsafe(no_mangle)]
pub extern "C" fn bragnan_call(ptr: i32, len: i32) -> i64 {
    let input = abi::take(ptr, len);
    let out = run(&input).unwrap_or_else(|e| failure(&e));
    abi::give(out.into_bytes())
}

fn run(input: &[u8]) -> Result<String, String> {
    let input = std::str::from_utf8(input).map_err(|_| "the request is not UTF-8".to_string())?;
    INPUT.with(|i| *i.borrow_mut() = input.to_owned());
    let builder = rustpython::InterpreterBuilder::new().init_stdlib();
    let module = _bragnan::module_def(&builder.ctx);
    let interpreter = builder.add_native_module(module).interpreter();
    interpreter.enter(|vm| {
        let scope = vm.new_scope_with_builtins();
        vm.run_string(scope.clone(), BOOT, "<bragnan>")
            .map_err(|e| format!("the Python runtime did not start: {}", describe(vm, &e)))?;
        let out = scope
            .globals
            .get_item("__bragnan_out", vm)
            .map_err(|e| describe(vm, &e))?;
        let text = out.str(vm).map_err(|e| describe(vm, &e))?;
        Ok(text.to_string_lossy().into_owned())
    })
}

/// The exception's last line (`TypeError: ...`).
fn describe(vm: &VirtualMachine, e: &PyRef<PyBaseException>) -> String {
    let mut s = String::new();
    if vm.write_exception(&mut s, e).is_err() {
        return "the Python runtime failed".into();
    }
    s.lines()
        .last()
        .unwrap_or("the Python runtime failed")
        .trim()
        .to_string()
}

/// `{"error": msg}`, escaped by hand: this runs when the interpreter itself could not answer.
fn failure(msg: &str) -> String {
    let mut out = String::from(r#"{"error":""#);
    for c in msg.chars().take(1000) {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push_str("\"}");
    out
}
