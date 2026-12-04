fn main() {
    tauri_plugin::Builder::new(&["discover", "legacy_profiles"])
        .android_path("android")
        .ios_path("ios")
        .build();
}
