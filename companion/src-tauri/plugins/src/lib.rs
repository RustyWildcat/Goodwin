use serde_json::Value;
use tauri::{
    plugin::{Builder, TauriPlugin},
    Runtime,
};

#[cfg(mobile)]
use tauri::{plugin::PluginHandle, Manager};

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_device);

#[tauri::command]
async fn discover<R: Runtime>(
    _app: tauri::AppHandle<R>,
    speaker_id: Option<String>,
) -> Result<Value, String> {
    #[cfg(mobile)]
    return _app
        .state::<PluginHandle<R>>()
        .run_mobile_plugin_async("discover", serde_json::json!({"speakerId": speaker_id}))
        .await
        .map_err(|e| e.to_string());
    #[cfg(desktop)]
    {
        let _ = speaker_id;
        Err("Speaker discovery requires Android or iOS".into())
    }
}

#[tauri::command]
async fn legacy_profiles<R: Runtime>(_app: tauri::AppHandle<R>) -> Result<Value, String> {
    #[cfg(mobile)]
    return _app
        .state::<PluginHandle<R>>()
        .run_mobile_plugin_async("legacyProfiles", ())
        .await
        .map_err(|e| e.to_string());
    #[cfg(desktop)]
    Ok(serde_json::json!({}))
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("device")
        .invoke_handler(tauri::generate_handler![discover, legacy_profiles])
        .setup(|_app, _api| {
            #[cfg(target_os = "android")]
            _app.manage(_api.register_android_plugin("dev.goodwin.device", "DevicePlugin")?);
            #[cfg(target_os = "ios")]
            _app.manage(_api.register_ios_plugin(init_plugin_device)?);
            Ok(())
        })
        .build()
}
