use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    Failure,
    package::{Label, Manifest},
    store::storage,
};

mod github;
#[cfg(all(test, not(target_os = "espidf")))]
mod tests;

#[cfg(target_os = "espidf")]
use crate::platform::espidf::release_download::get;
#[cfg(not(target_os = "espidf"))]
use github::get;

#[cfg(target_os = "espidf")]
const ARCHIVE_LIMIT: usize = crate::platform::espidf::plugins::ARCHIVE_LIMIT;
#[cfg(not(target_os = "espidf"))]
use super::package::ARCHIVE_LIMIT;

const OFFICIAL_REPO: &str = "RustyWildcat/Goodwin";
const METADATA_LIMIT: usize = 128 * 1024;
const MAX_SOURCES: usize = 32;

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Entry {
    id: String,
    title: Label,
    version: String,
    target: String,
    #[serde(default)]
    repository: String,
    #[serde(default)]
    tag: String,
    sha256: Option<String>,
    #[serde(default)]
    linux_only: bool,
    #[serde(skip)]
    expected_from: Option<String>,
}

static OFFICIAL: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    let mut entries: Vec<Entry> = serde_json::from_slice(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/plugin-catalog.json"
    )))
    .expect("generated plugin catalog");
    for entry in &mut entries {
        entry.repository = OFFICIAL_REPO.into();
        entry.tag = format!("v{}", env!("CARGO_PKG_VERSION"));
    }
    entries
});

#[derive(Serialize)]
pub(crate) struct Listing {
    #[serde(flatten)]
    entry: Entry,
    official: bool,
    compatible: bool,
    installed_version: Option<String>,
    update_status: Option<UpdateStatus>,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum UpdateStatus {
    Available,
    Current,
    Unordered,
}

fn version(value: &str) -> Option<semver::Version> {
    // Older Goodwin manifests also use one- and two-component numeric versions.
    semver::Version::parse(value).ok().or_else(|| {
        if !value.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
            return None;
        }
        let suffix = match value.bytes().filter(|&c| c == b'.').count() {
            0 => ".0.0",
            1 => ".0",
            _ => return None,
        };
        semver::Version::parse(&format!("{value}{suffix}")).ok()
    })
}

fn compare(candidate: &str, installed: &str) -> UpdateStatus {
    if candidate == installed {
        return UpdateStatus::Current;
    }
    match (version(candidate), version(installed)) {
        (Some(a), Some(b)) if a.cmp_precedence(&b).is_gt() => UpdateStatus::Available,
        (Some(_), Some(_)) => UpdateStatus::Current,
        _ => UpdateStatus::Unordered,
    }
}

pub(super) fn is_supported_target(target: &str) -> bool {
    if target == "wasm32" {
        cfg!(all(
            feature = "wasm-plugins",
            any(target_os = "linux", target_os = "espidf")
        ))
    } else {
        !cfg!(target_os = "espidf")
            && target == format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
    }
}

impl Entry {
    fn compatible(&self) -> bool {
        is_supported_target(&self.target)
            && (!self.linux_only || cfg!(target_os = "linux"))
            && !(cfg!(all(target_os = "espidf", not(feature = "wake-tflite")))
                && self.id == "wake-dataset")
    }

    fn official(&self) -> bool {
        self.repository == OFFICIAL_REPO
    }

    pub(crate) fn stage(
        &self,
        manifest: &Manifest,
        slot: &Path,
        staged: &Path,
    ) -> Result<(), Failure> {
        if self.id != manifest.id
            || self.version != manifest.version
            || self.target != manifest.target
        {
            return Err(Failure::InvalidRelease);
        }
        if slot.try_exists().map_err(storage)? {
            let source = installed_repository(slot)?;
            if source.as_ref().is_some_and(|repo| repo != &self.repository)
                || (source.is_none() && self.expected_from.is_none())
            {
                return Err(Failure::SourceConflict);
            }
            let previous = Manifest::read(&slot.join("package")).map_err(storage)?;
            if self.expected_from.as_ref() != Some(&previous.version)
                || compare(&self.version, &previous.version) != UpdateStatus::Available
            {
                return Err(Failure::InvalidRelease);
            }
        } else if self.expected_from.is_some() {
            return Err(Failure::NotFound);
        }
        let mut file = fs::File::create(staged.join("source")).map_err(storage)?;
        file.write_all(self.repository.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(storage)
    }
}

pub(crate) fn installed_repository(slot: &Path) -> Result<Option<String>, Failure> {
    match fs::read_to_string(slot.join("source")) {
        Ok(source) => Ok(Some(source)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(storage(error)),
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum Action {
    Add {
        url: String,
    },
    Forget {
        id: String,
        repository: String,
    },
    Check {
        repository: String,
    },
    Install {
        id: String,
        repository: String,
        version: String,
        from: Option<String>,
    },
}

pub(crate) struct Catalog {
    path: PathBuf,
    official: Mutex<Vec<Entry>>,
    operation: Mutex<()>,
}

impl Catalog {
    pub(crate) fn new(dir: &Path) -> Self {
        Self {
            path: dir.join("plugin-sources.json"),
            official: Mutex::new(OFFICIAL.clone()),
            operation: Mutex::default(),
        }
    }

    fn sources(&self) -> Result<Vec<Entry>, Failure> {
        #[cfg(not(target_os = "espidf"))]
        match fs::File::open(&self.path) {
            Ok(file) => goodwin_json::from_reader(file).map_err(storage),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(storage(error)),
        }
        #[cfg(target_os = "espidf")]
        crate::platform::espidf::plugins::services::read_json(&self.path).map_err(storage)
    }

    fn save(&self, sources: &[Entry]) -> Result<(), Failure> {
        #[cfg(not(target_os = "espidf"))]
        {
            let dir = self.path.parent().expect("catalog directory");
            let mut file = tempfile::NamedTempFile::new_in(dir).map_err(storage)?;
            serde_json::to_writer(&mut file, sources).map_err(storage)?;
            file.as_file().sync_all().map_err(storage)?;
            file.persist(&self.path).map_err(storage)?;
            crate::persistence::sync_after_commit(dir);
            Ok(())
        }
        #[cfg(target_os = "espidf")]
        crate::platform::espidf::plugins::services::save_json(&self.path, &sources, METADATA_LIMIT)
            .map_err(storage)
    }

    pub(crate) fn list(
        &self,
        installed: impl Fn(&str) -> Option<String>,
    ) -> Result<Vec<Listing>, Failure> {
        Ok(self
            .official
            .lock()
            .expect("plugin catalog")
            .iter()
            .cloned()
            .chain(self.sources()?)
            .map(|entry| {
                let installed_version = installed(&entry.id);
                Listing {
                    update_status: installed_version
                        .as_deref()
                        .map(|old| compare(&entry.version, old)),
                    installed_version,
                    compatible: entry.compatible(),
                    official: entry.official(),
                    entry,
                }
            })
            .collect())
    }

    fn refresh_source(
        &self,
        repo: String,
        fetch: impl Fn(&str, usize) -> Result<Vec<u8>, Failure>,
    ) -> Result<(), Failure> {
        let bytes = fetch(
            &format!("https://api.github.com/repos/{repo}/releases/latest"),
            METADATA_LIMIT,
        )?;
        let entry = github::community(repo, &bytes)?;
        let _write = self.official.lock().expect("plugin catalog");
        let mut sources = self.sources()?;
        if entry.id == "builtin" || OFFICIAL.iter().any(|e| e.id == entry.id) {
            return Err(Failure::SourceConflict);
        }
        if let Some(old) = sources
            .iter_mut()
            .find(|e| e.id == entry.id || e.repository == entry.repository)
        {
            if old.repository != entry.repository
                || old.id != entry.id
                || (old.version == entry.version && old.sha256 != entry.sha256)
            {
                return Err(Failure::SourceConflict);
            }
            *old = entry;
        } else {
            if sources.len() >= MAX_SOURCES {
                return Err(Failure::InvalidRelease);
            }
            sources.push(entry);
        }
        self.save(&sources)
    }

    pub(crate) fn run(&self, action: Action) -> Result<Option<(Entry, Vec<u8>)>, Failure> {
        self.run_with(action, |url, limit| {
            get(url, limit).map_err(|error| {
                log::warn!("Fetch plugin release: {error}");
                Failure::ReleaseUnavailable
            })
        })
    }

    pub(super) fn run_with(
        &self,
        action: Action,
        fetch: impl Fn(&str, usize) -> Result<Vec<u8>, Failure>,
    ) -> Result<Option<(Entry, Vec<u8>)>, Failure> {
        let _operation = self.operation.try_lock().map_err(|_| Failure::Busy)?;
        match action {
            Action::Check { repository } if repository == OFFICIAL_REPO => {
                let data = fetch(
                    &format!("https://api.github.com/repos/{OFFICIAL_REPO}/releases/latest"),
                    METADATA_LIMIT,
                )?;
                let entries = github::official(&data, fetch)?;
                *self.official.lock().expect("plugin catalog") = entries;
            }
            Action::Add { url } => self.refresh_source(github::repository(&url)?, fetch)?,
            Action::Check { repository } => {
                if !self.sources()?.iter().any(|e| e.repository == repository) {
                    return Err(Failure::NotFound);
                }
                self.refresh_source(repository, fetch)?;
            }
            Action::Forget { id, repository } => {
                let _write = self.official.lock().expect("plugin catalog");
                let mut sources = self.sources()?;
                let index = sources
                    .iter()
                    .position(|e| e.id == id && e.repository == repository)
                    .ok_or(Failure::NotFound)?;
                sources.remove(index);
                self.save(&sources)?;
            }
            Action::Install {
                id,
                repository,
                version,
                from,
            } => {
                let mut entry = {
                    self.official
                        .lock()
                        .expect("plugin catalog")
                        .iter()
                        .cloned()
                        .chain(self.sources()?)
                        .find(|e| {
                            e.id == id
                                && e.repository == repository
                                && e.version == version
                                && e.compatible()
                        })
                        .ok_or(Failure::InvalidRelease)?
                };
                if from
                    .as_deref()
                    .is_some_and(|old| compare(&entry.version, old) != UpdateStatus::Available)
                {
                    return Err(Failure::InvalidRelease);
                }
                entry.expected_from = from;
                let base = format!(
                    "https://github.com/{}/releases/download/{}",
                    entry.repository, entry.tag
                );
                let name = format!("{}-{}.tar.gz", entry.id, entry.target);
                let digest = if let Some(hash) = &entry.sha256 {
                    hash.clone()
                } else if entry.official() {
                    let sums = fetch(&format!("{base}/SHA256SUMS"), METADATA_LIMIT)?;
                    let sums = std::str::from_utf8(&sums).map_err(|_| Failure::InvalidRelease)?;
                    let mut matches = sums
                        .lines()
                        .filter_map(|line| line.split_once("  "))
                        .filter(|(hash, file)| *file == name && github::valid_digest(hash));
                    let hash = matches.next().ok_or(Failure::InvalidRelease)?.0;
                    if matches.next().is_some() {
                        return Err(Failure::InvalidRelease);
                    }
                    hash.to_owned()
                } else {
                    return Err(Failure::InvalidRelease);
                };
                let bytes = fetch(&format!("{base}/{name}"), ARCHIVE_LIMIT)?;
                if !crate::checksum::hex(&Sha256::digest(&bytes)).eq_ignore_ascii_case(&digest) {
                    return Err(Failure::InvalidRelease);
                }
                return Ok(Some((entry, bytes)));
            }
        }
        Ok(None)
    }
}
