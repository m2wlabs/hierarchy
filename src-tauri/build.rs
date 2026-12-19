fn main() {
    println!("cargo:rerun-if-changed=capabilities");
    tauri_build::try_build(tauri_build::Attributes::new().plugin(
        "ai-browser",
        tauri_build::InlinedPlugin::new().commands(&["browser_ai_report"]),
    ))
    .expect("failed to run tauri-build");
}
