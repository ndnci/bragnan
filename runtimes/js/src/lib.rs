//! Runs Bragnan apps written in JavaScript (ADR-0046).
//!
//! This module is an ordinary app module for the host (host API 1): it imports `bragnan.host` and
//! exports `memory`, `bragnan_alloc` and `bragnan_call`. The host adds the app's script to each
//! call's input (`{"tool", "args", "source"}`); every call starts a new engine, loads the app API
//! (`prelude.js`), runs the script, then the tool. The engine is Boa, written in Rust, with no
//! file, network or environment access of its own: everything goes through the host broker,
//! which only allows what the manifest declares.

mod abi;

use boa_engine::{
    Context, JsResult, JsString, JsValue, NativeFunction, Source, js_string, property::Attribute,
};

const PRELUDE: &str = include_str!("prelude.js");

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
    let mut ctx = Context::default();
    let host = NativeFunction::from_fn_ptr(host);
    ctx.register_global_builtin_callable(js_string!("__bragnan_host"), 1, host)
        .map_err(|e| e.to_string())?;
    ctx.register_global_property(
        js_string!("__bragnan_input"),
        JsString::from(input),
        Attribute::all(),
    )
    .map_err(|e| e.to_string())?;
    eval(&mut ctx, PRELUDE).map_err(|e| format!("the JavaScript runtime did not start: {e}"))?;
    let source = eval(&mut ctx, "__bragnan_begin(__bragnan_input)")
        .map_err(|e| format!("the request is not valid: {e}"))?;
    let source = text(&mut ctx, &source)?;
    eval(&mut ctx, &source).map_err(|e| format!("the app's script failed: {e}"))?;
    eval(&mut ctx, "__bragnan_dispatch()").map_err(|e| e.to_string())?;
    // Settles the promises of async tools (there is no event loop: the host calls are synchronous).
    let _ = ctx.run_jobs();
    let out = eval(&mut ctx, "__bragnan_result()").map_err(|e| e.to_string())?;
    text(&mut ctx, &out)
}

fn eval(ctx: &mut Context, code: &str) -> Result<JsValue, String> {
    ctx.eval(Source::from_bytes(code)).map_err(|e| e.to_string())
}

fn text(ctx: &mut Context, v: &JsValue) -> Result<String, String> {
    v.to_string(ctx)
        .map(|s| s.to_std_string_escaped())
        .map_err(|e| e.to_string())
}

/// `__bragnan_host(request)`: the request and the reply are JSON text.
fn host(_this: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let request = match args.first() {
        Some(v) => v.to_string(ctx)?.to_std_string_escaped(),
        None => String::new(),
    };
    let reply = abi::host_call(request.as_bytes());
    Ok(JsValue::from(JsString::from(
        String::from_utf8_lossy(&reply).as_ref(),
    )))
}

/// `{"error": msg}`, escaped by hand: this runs when the engine itself could not answer.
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
