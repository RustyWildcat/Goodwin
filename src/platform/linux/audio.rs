use std::{env, ffi::OsString, process::Stdio};

use tokio::process::Command;

use crate::model;

pub(crate) mod yio;

#[derive(Clone)]
pub(crate) struct Aplay {
    program: OsString,
    device: OsString,
}

impl Aplay {
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn fixture(program: &std::path::Path, output: &std::path::Path) -> Self {
        Self {
            program: program.into(),
            device: output.into(),
        }
    }

    pub(crate) fn from_env() -> Self {
        #[cfg(goodwin_model = "mini1")]
        let default_program = if std::path::Path::new(model::APLAY).is_file() {
            model::APLAY
        } else {
            "aplay"
        };
        #[cfg(not(goodwin_model = "mini1"))]
        let default_program = "aplay";
        Self {
            program: env::var_os("GOODWIN_APLAY").unwrap_or_else(|| default_program.into()),
            device: env::var_os("GOODWIN_PLAYBACK_DEVICE")
                .unwrap_or_else(|| model::PLAYBACK_DEVICE.into()),
        }
    }

    pub(crate) fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        #[cfg(goodwin_model = "mini1")]
        if self.program == model::APLAY {
            let mut paths = OsString::from(model::APLAY_LIBRARIES);
            if let Some(inherited) = env::var_os("LD_LIBRARY_PATH").filter(|p| !p.is_empty()) {
                paths.push(":");
                paths.push(inherited);
            }
            command.env("LD_LIBRARY_PATH", paths);
        }
        command
            .arg("-q")
            .arg("-D")
            .arg(&self.device)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        command
    }
}
