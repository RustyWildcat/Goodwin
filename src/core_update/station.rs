use std::{
    env,
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Read, Seek},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use flate2::read::GzDecoder;
use goodwin_error::{Context, Result, bail, ensure};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};

use super::{VERSION, newer, version_parts};
use crate::checksum::Sha256Writer;
#[path = "../../shared/station_profile.rs"]
mod station_profile;
use station_profile::{RELEASE_REPO, StationProfile};

const BIN: &str = "/data/opt/bin/goodwin";
const DATA: &str = "/data/opt/etc/goodwin";
const INIT: &str = "/data/init.d/S96goodwin";
const PID_FILE: &str = "/tmp/goodwin.pid";
const OPT: &str = "/data/opt";
const LOCK: &str = "/data/opt/.goodwin-core-update.lock";
const JOB: &str = "/data/opt/.goodwin-core-update.json";
const PACKAGE_LIMIT: u64 = 128 * 1024 * 1024;
const METADATA_LIMIT: u64 = 64 * 1024;

#[derive(Deserialize, Serialize)]
pub(super) struct Job {
    version: String,
    phase: Phase,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Downloading,
    Installing,
    Completed,
    DownloadFailed,
    InstallFailed,
    RolledBack,
    Interrupted,
}

fn installed_executable(path: &str) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn installed_profile() -> Result<&'static StationProfile> {
    let mut config = Vec::new();
    File::open("/system/vendor/quasar/quasar.cfg")?
        .take(262145)
        .read_to_end(&mut config)?;
    let profile = StationProfile::detect(&config, env::consts::ARCH, || {
        let mut names = Vec::new();
        for entry in fs::read_dir("/sys/class/leds")? {
            names.push(entry?.file_name().to_string_lossy().into_owned());
        }
        Ok(names)
    })?;
    ensure!(
        profile.id == env!("GOODWIN_MODEL") && profile.target == env!("GOODWIN_BUILD_TARGET"),
        "The installed Goodwin build does not match the Station board"
    );
    Ok(profile)
}

pub(super) fn supported(dir: &Path) -> bool {
    installed_executable(BIN)
        && installed_executable(INIT)
        && fs::canonicalize(dir)
            .ok()
            .zip(fs::canonicalize(DATA).ok())
            .is_some_and(|(a, b)| a == b)
        && env::current_exe()
            .ok()
            .zip(fs::canonicalize(BIN).ok())
            .is_some_and(|(a, b)| a == b)
        && fs::read_to_string(PID_FILE)
            .is_ok_and(|pid| pid.trim().parse() == Ok(std::process::id()))
        && installed_profile().is_ok()
}

fn lock_file() -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(LOCK)
}

pub(super) fn read_job() -> Result<Option<Job>> {
    let lock = lock_file()?;
    let running = match lock.try_lock_shared() {
        Ok(()) => false,
        Err(TryLockError::WouldBlock) => true,
        Err(error) => return Err(error.into()),
    };
    let mut job: Job = match File::open(JOB) {
        Ok(file) => goodwin_json::from_reader(file)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !running && matches!(job.phase, Phase::Downloading | Phase::Installing) {
        job.phase = Phase::Interrupted;
    }
    Ok(Some(job))
}

impl Job {
    fn save(&mut self, phase: Phase) -> Result<()> {
        self.phase = phase;
        let mut file = tempfile::NamedTempFile::new_in(OPT)?;
        goodwin_json::to_writer(&mut file, self)?;
        file.persist(JOB)?;
        Ok(())
    }
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .tls_backend_preconfigured(crate::http_tls::client_config())
        .https_only(true)
        .user_agent(concat!("Goodwin/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(180))
        .build()?)
}

pub(super) fn latest() -> Result<String> {
    latest_version(&client()?)
}

fn latest_version(client: &Client) -> Result<String> {
    let url = client
        .head(format!("https://github.com/{RELEASE_REPO}/releases/latest"))
        .timeout(Duration::from_secs(15))
        .send()?
        .error_for_status()?
        .url()
        .clone();
    let version = url
        .path()
        .strip_prefix(&format!("/{RELEASE_REPO}/releases/tag/v"))
        .filter(|version| url.host_str() == Some("github.com") && version_parts(version).is_some())
        .context("Could not determine the latest stable Goodwin release")?;
    Ok(version.to_owned())
}

pub(super) async fn start(version: String) -> Result<bool> {
    let mut child = tokio::process::Command::new(BIN)
        .args(["core-update-worker", &version])
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().context("Missing updater output")?;
    let mut lines = BufReader::new(stdout).lines();
    let result = tokio::time::timeout(Duration::from_secs(5), lines.next_line()).await;
    tokio::spawn(async move {
        let _ = child.wait().await;
    });
    match result??.as_deref() {
        Some("started") => Ok(true),
        Some("busy") => Ok(false),
        _ => bail!("Goodwin updater exited before starting"),
    }
}

pub(crate) fn run_worker(version: &str) -> Result<()> {
    ensure!(newer(version, VERSION), "Invalid update version");
    let profile = installed_profile()?;
    let lock = lock_file()?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            println!("busy");
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    }
    let mut job = Job {
        version: version.into(),
        phase: Phase::Downloading,
    };
    job.save(Phase::Downloading)?;
    println!("started");

    let result = (|| -> Result<Phase> {
        let upload = tempfile::Builder::new()
            .prefix(".goodwin-upload.")
            .tempdir_in(OPT)?;
        let client = client()?;
        ensure!(
            latest_version(&client)? == version,
            "The latest release changed"
        );
        prepare(&client, version, upload.path(), profile)?;
        let script = upload.path().join("install-station.sh");
        fs::write(
            &script,
            include_str!("../../installer/install-station.sh").replace("\r\n", "\n"),
        )?;
        job.save(Phase::Installing)?;
        let output = Command::new("sh")
            .arg(script)
            .arg(upload.path())
            .args(["core", VERSION])
            .output()?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        eprint!("{stdout}");
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
        if stdout
            .lines()
            .any(|line| line == "GOODWIN_CORE_ROLLED_BACK")
        {
            return Ok(Phase::RolledBack);
        }
        ensure!(output.status.success(), "Station installation failed");
        Ok(Phase::Completed)
    })();
    let phase = match &result {
        Ok(phase) => *phase,
        Err(_) if matches!(job.phase, Phase::Installing) => Phase::InstallFailed,
        Err(_) => Phase::DownloadFailed,
    };
    job.save(phase)?;
    result.map(|_| ())
}

fn prepare(client: &Client, version: &str, dir: &Path, profile: &StationProfile) -> Result<()> {
    let asset = profile.archive();
    let base = format!("https://github.com/{RELEASE_REPO}/releases/download/v{version}");
    let mut manifest = String::new();
    client
        .get(format!("{base}/SHA256SUMS"))
        .send()?
        .error_for_status()?
        .take(METADATA_LIMIT + 1)
        .read_to_string(&mut manifest)?;
    ensure!(
        manifest.len() as u64 <= METADATA_LIMIT,
        "Release checksum list is too large"
    );
    let mut hashes = manifest.lines().filter_map(|line| {
        let (hash, name) = line.split_once(' ')?;
        (name.strip_prefix([' ', '*'])? == asset).then_some(hash)
    });
    let hash = hashes
        .next()
        .context("Missing checksum for the Goodwin package")?;
    ensure!(
        hashes.next().is_none()
            && hash.len() == 64
            && hash.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "Invalid checksum for the Goodwin package"
    );

    let mut archive = tempfile::tempfile_in(dir)?;
    let response = client
        .get(format!("{base}/{asset}"))
        .send()?
        .error_for_status()?;
    let size = io::copy(&mut response.take(PACKAGE_LIMIT + 1), &mut archive)?;
    ensure!(size <= PACKAGE_LIMIT, "Goodwin package is too large");
    archive.rewind()?;
    let mut digest = Sha256Writer::default();
    io::copy(&mut archive, &mut digest)?;
    ensure!(
        hash.eq_ignore_ascii_case(&digest.finish()),
        "Goodwin package checksum mismatch"
    );
    archive.rewind()?;

    let binary = dir.join("goodwin");
    let entry_name = format!("{}/goodwin", profile.prefix());
    let mut tar = tar::Archive::new(GzDecoder::new(archive).take(PACKAGE_LIMIT + 1));
    let mut found = false;
    for entry in tar.entries()?.raw(true) {
        let mut entry = entry?;
        if entry.path_bytes() == entry_name.as_bytes() {
            ensure!(
                !found && entry.header().entry_type().is_file(),
                "Invalid executable entry"
            );
            let mut file = File::create(&binary)?;
            let size = io::copy(&mut entry, &mut file)?;
            ensure!(size == entry.size(), "Truncated Goodwin executable");
            file.set_permissions(fs::Permissions::from_mode(0o755))?;
            file.sync_all()?;
            found = true;
        }
    }
    ensure!(found, "Goodwin executable is missing");
    profile.verify_binary(File::open(&binary)?)?;
    let output = Command::new(binary).arg("--version").output()?;
    ensure!(
        output.status.success() && std::str::from_utf8(&output.stdout)?.trim() == version,
        "Goodwin executable does not match the release"
    );
    Ok(())
}
