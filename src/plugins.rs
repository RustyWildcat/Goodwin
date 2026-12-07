pub(crate) mod catalog;
pub(crate) mod connections;
#[cfg(not(target_os = "espidf"))]
mod manager;
pub(crate) mod package;
#[cfg(not(target_os = "espidf"))]
mod process;
pub(crate) mod registration;
#[cfg(not(target_os = "espidf"))]
mod registry;
pub(crate) mod settings;
#[cfg(all(target_os = "linux", feature = "wasm-plugins"))]
mod smart_dns;
pub(crate) mod store;
pub(crate) mod timer;
#[cfg(not(target_os = "espidf"))]
mod tools;
#[cfg(target_os = "linux")]
mod vpn;

#[cfg(all(
    feature = "wasm-plugins",
    any(target_os = "linux", target_os = "espidf")
))]
#[derive(Clone)]
pub(crate) enum ProviderConfig {
    Connection(std::sync::Arc<connections::Connection>),
    Settings(std::sync::Arc<goodwin_plugin::settings::SettingsData>),
}

#[cfg(all(
    feature = "wasm-plugins",
    any(target_os = "linux", target_os = "espidf")
))]
impl ProviderConfig {
    pub(crate) fn read(
        data: &std::path::Path,
        connection: Option<&str>,
    ) -> goodwin_error::Result<Self> {
        use goodwin_error::Context;
        if let Some(id) = connection {
            let connection = connections::Store::read(data)?
                .connection(id)
                .context("Provider connection is unavailable")?
                .clone();
            Ok(Self::Connection(connection.into()))
        } else {
            Ok(Self::Settings(
                goodwin_plugin::settings::SettingsData::read(data)?.into(),
            ))
        }
    }
}

#[cfg(not(target_os = "espidf"))]
pub(crate) use connections::Update as ConnectionUpdate;
pub(crate) use connections::valid_provider_id;
#[cfg(not(target_os = "espidf"))]
pub use manager::Plugins;
#[cfg(not(target_os = "espidf"))]
pub use package::ARCHIVE_LIMIT;
#[cfg(not(target_os = "espidf"))]
pub(crate) use process::Process;
#[cfg(not(target_os = "espidf"))]
pub(crate) use process::SpeechReplies;
#[cfg(target_os = "linux")]
pub(crate) use registry::NetworkRoute;
#[cfg(not(target_os = "espidf"))]
pub use registry::View;
#[cfg(not(target_os = "espidf"))]
pub(crate) use settings::BODY_LIMIT as SETTINGS_BODY_LIMIT;
#[cfg(not(target_os = "espidf"))]
pub use tools::VoiceTools;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    InvalidRepository,
    ReleaseUnavailable,
    InvalidRelease,
    SourceConflict,
    InvalidPackage,
    InvalidSettings,
    NotFound,
    StartFailed,
    RolledBack,
    Busy,
    Storage,
    Unavailable,
}

impl Failure {
    pub(crate) fn status(self) -> u16 {
        match self {
            Self::InvalidRepository | Self::InvalidRelease => 400,
            Self::ReleaseUnavailable => 502,
            Self::SourceConflict => 409,
            Self::InvalidPackage | Self::InvalidSettings => 400,
            Self::NotFound => 404,
            Self::StartFailed | Self::RolledBack => 409,
            Self::Busy => 409,
            Self::Storage => 500,
            Self::Unavailable => 503,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidRepository => "invalid_plugin_repository",
            Self::ReleaseUnavailable => "plugin_release_unavailable",
            Self::InvalidRelease => "invalid_plugin_release",
            Self::SourceConflict => "plugin_source_conflict",
            Self::InvalidPackage => "invalid_plugin_package",
            Self::InvalidSettings => "invalid_plugin_settings",
            Self::NotFound => "plugin_not_found",
            Self::StartFailed => "plugin_start_failed",
            Self::RolledBack => "plugin_update_rolled_back",
            Self::Busy => "plugin_busy",
            Self::Storage => "plugin_storage_failed",
            Self::Unavailable => "plugin_unavailable",
        }
    }
}
