fn main() {
    // Each command has a permission of its own, which only the app's own page is given (ADR-0143).
    let commands = tauri_build::AppManifest::new().commands(&[
        "look",
        "connect",
        "use_code",
        "accept",
        "cancel",
        "open",
        "forget",
        "set_option",
        "update",
        "update_now",
    ]);
    if let Err(e) = tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands)) {
        panic!("{e:#}");
    }
}
