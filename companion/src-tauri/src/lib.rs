use std::sync::OnceLock;
use tauri::webview::PageLoadEvent;
use tauri::Manager;
use tauri_plugin_opener::OpenerExt;

mod panel_host;

#[tauri::command]
async fn open_external(app: tauri::AppHandle, url: tauri::Url) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Invalid panel address".into());
    }
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn open_panel(
    host: tauri::State<'_, panel_host::PanelHost>,
    url: tauri::Url,
    certificate: Option<String>,
    profiles: Vec<panel_host::Profile>,
) -> Result<String, String> {
    host.open(url, certificate.as_deref(), profiles)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // The first document is the bundled launcher. Android and iOS give it different URLs.
    let launcher = OnceLock::new();
    tauri::Builder::default()
        .setup(|app| {
            app.manage(panel_host::PanelHost::start(app.handle().clone())?);
            Ok(())
        })
        .on_page_load(move |view, load| {
            if view.label() != "main" || !matches!(load.event(), PageLoadEvent::Finished) {
                return;
            }
            let url = load.url();
            if url.scheme() == "about" {
                return;
            }
            let home = launcher.get_or_init(|| url.clone());
            if !view.state::<panel_host::PanelHost>().serves(url) {
                return;
            }
            let script = include_str!("return-to-profiles.js");
            let home = serde_json::Value::String(home.to_string());
            let _ = view.eval(format!("({script})({home})"));
        })
        .plugin(tauri_plugin_device::init())
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .invoke_handler(tauri::generate_handler![open_external, open_panel])
        .run(tauri::generate_context!())
        .expect("Goodwin Companion could not start");
}
