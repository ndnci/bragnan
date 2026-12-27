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
        "uninstall",
        "work",
        "work_on",
        "work_off",
        "work_folder",
        "work_program",
        "work_sure",
        "work_change",
        "work_remove",
        "work_pause",
        "work_screen",
        "work_hands",
        "work_agent",
        "question",
        "answer",
        "hands",
        "hands_off",
        "hands_shown",
        "dictation",
        "dictation_began",
        "dictation_failed",
        "dictation_done",
        "dictation_cancel",
        "dictation_settings",
        "dictated",
    ]);
    if let Err(e) = tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands)) {
        panic!("{e:#}");
    }
}
