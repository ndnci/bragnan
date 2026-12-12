//! Builds the JavaScript app runtime (`runtimes/js`) for WebAssembly, so the server carries it
//! (ADR-0046). The target `wasm32-wasip1` comes with the toolchain (`rust-toolchain.toml`).

use std::env;
use std::path::PathBuf;
use std::process::Command;

const TARGET: &str = "wasm32-wasip1";
const WASM: &str = "bragnan_js_runtime.wasm";

/// Variables of the outer build that must not leak into the inner one (flags for another target,
/// the clippy wrapper, build script settings). Cargo's network and registry settings stay.
fn leaks(name: &str) -> bool {
    let kept = [
        "CARGO_HOME",
        "CARGO_MAKEFLAGS",
        "CARGO_NET_",
        "CARGO_HTTP_",
        "CARGO_REGISTRIES_",
        "CARGO_REGISTRY_",
        "CARGO_TERM_",
    ];
    (name.starts_with("CARGO_") && !kept.iter().any(|k| name.starts_with(k)))
        || matches!(
            name,
            "RUSTFLAGS"
                | "RUSTDOCFLAGS"
                | "RUSTC"
                | "RUSTC_WRAPPER"
                | "RUSTC_WORKSPACE_WRAPPER"
                | "RUSTC_LINKER"
                | "CLIPPY_ARGS"
                | "TARGET"
                | "HOST"
                | "OUT_DIR"
                | "OPT_LEVEL"
                | "PROFILE"
                | "DEBUG"
                | "NUM_JOBS"
        )
}

fn main() {
    let here = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let source = here.join("../../runtimes/js");
    for p in ["Cargo.toml", "Cargo.lock", "src"] {
        println!("cargo:rerun-if-changed={}", source.join(p).display());
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    // target/<profile>/build/<crate>/out: one runtime build per profile, kept between builds.
    let target_dir = out
        .ancestors()
        .nth(3)
        .map_or_else(|| out.join("js-runtime"), |p| p.join("js-runtime"));

    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut cmd = Command::new(cargo);
    cmd.args(["build", "--release", "--locked", "--target", TARGET])
        .arg("--manifest-path")
        .arg(source.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(&target_dir)
        .current_dir(&source);
    for (name, _) in env::vars_os() {
        if leaks(&name.to_string_lossy()) {
            cmd.env_remove(name);
        }
    }
    let ok = cmd.status().map(|s| s.success()).unwrap_or(false);
    assert!(
        ok,
        "building the JavaScript app runtime (runtimes/js) for {TARGET} failed; \
         if the target is missing: rustup target add {TARGET}"
    );
    let built = target_dir.join(TARGET).join("release").join(WASM);
    std::fs::copy(&built, out.join("js-runtime.wasm")).unwrap_or_else(|e| panic!("{}: {e}", built.display()));
}
