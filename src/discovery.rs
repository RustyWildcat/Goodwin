include!("../shared/speaker_discovery.rs");

pub(crate) fn new_id() -> goodwin_error::Result<String> {
    Ok(crate::panel_core::random_bytes::<16>()?
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

pub(crate) fn instance(id: &str) -> String {
    format!("Goodwin {}", &id[..8])
}
