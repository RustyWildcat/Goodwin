fn main() {
    let app = tauri_build::AppManifest::new().commands(&["open_external", "open_panel"]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(app))
        .expect("Companion configuration must be valid");
}
