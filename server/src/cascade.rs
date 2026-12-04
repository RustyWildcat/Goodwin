use std::{path::PathBuf, process::Stdio, sync::Arc, time::Duration};

use goodwin_error::{Context, Result, ensure};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

#[derive(Clone)]
pub(super) enum VoiceWorker {
    Custom(Arc<[String]>),
    Cascade(PathBuf),
}

impl VoiceWorker {
    pub(super) fn command(&self) -> Result<Command> {
        match self {
            Self::Custom(args) => {
                let mut command = Command::new(&args[0]);
                command.args(&args[1..]);
                Ok(command)
            }
            Self::Cascade(dir) => cascade_command(dir, "voice"),
        }
    }
}

fn cascade_command(dir: &std::path::Path, mode: &str) -> Result<Command> {
    let program =
        std::env::current_exe()?.with_file_name(format!("goodwin{}", std::env::consts::EXE_SUFFIX));
    let mut command = Command::new(program);
    command.arg("home-cascade").arg(mode).arg(dir);
    Ok(command)
}

pub(super) async fn chat(dir: PathBuf, text: String) -> Result<String> {
    let mut child = cascade_command(&dir, "text")?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    timeout(Duration::from_secs(180), async move {
        let mut input = child.stdin.take().context("Missing cascade input")?;
        input.write_all(text.as_bytes()).await?;
        drop(input);
        let answer = child.wait_with_output().await?;
        ensure!(answer.status.success(), "Cascade chat failed");
        Ok(String::from_utf8(answer.stdout)?)
    })
    .await?
}
