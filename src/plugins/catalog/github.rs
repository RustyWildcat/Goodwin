use goodwin_error::Result;
#[cfg(not(target_os = "espidf"))]
use goodwin_error::{Context, ensure};
use serde::Deserialize;
use url::Url;

use super::{Entry, Failure, OFFICIAL_REPO, is_supported_target};
use crate::plugins::package::{Label, name};

pub(super) fn repository(link: &str) -> Result<String, Failure> {
    let url = Url::parse(link.trim()).map_err(|_| Failure::InvalidRepository)?;
    let path = url.path().trim_end_matches('/');
    let (owner, repo) = path
        .strip_prefix('/')
        .and_then(|p| p.split_once('/'))
        .ok_or(Failure::InvalidRepository)?;
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    if url.scheme() != "https"
        || url.host_str() != Some("github.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || owner.is_empty()
        || owner.len() > 39
        || !owner
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        || !identifier(repo, 100)
    {
        return Err(Failure::InvalidRepository);
    }
    let repo = format!("{owner}/{repo}").to_ascii_lowercase();
    if repo.eq_ignore_ascii_case(OFFICIAL_REPO) {
        return Err(Failure::InvalidRepository);
    }
    Ok(repo)
}

fn identifier(value: &str, max: usize) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && value.len() <= max
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._+".contains(&c))
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}

impl Asset {
    fn hash(&self) -> Result<&str, Failure> {
        self.digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|d| valid_digest(d))
            .ok_or(Failure::InvalidRelease)
    }
}

#[derive(Deserialize)]
struct OfficialPackage {
    id: String,
    target: String,
    version: String,
    api_version: u32,
    linux_only: bool,
}

pub(super) fn official(
    data: &[u8],
    fetch: impl Fn(&str, usize) -> Result<Vec<u8>, Failure>,
) -> Result<Vec<Entry>, Failure> {
    use super::{METADATA_LIMIT, OFFICIAL, UpdateStatus, compare};
    use sha2::{Digest, Sha256};

    let release: Release = serde_json::from_slice(data).map_err(|_| Failure::InvalidRelease)?;
    let tag = release.tag_name;
    let latest = tag
        .strip_prefix('v')
        .and_then(super::version)
        .ok_or(Failure::InvalidRelease)?;
    let mut entries = OFFICIAL.clone();
    if latest <= semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo version") {
        return Ok(entries);
    }
    let asset = |name: &str, limit: usize| {
        release
            .assets
            .iter()
            .find(|a| a.name == name && a.size > 0 && a.size <= limit as u64)
            .ok_or(Failure::InvalidRelease)
    };
    let index = asset("plugin-registry.json", METADATA_LIMIT)?;
    let hash = index.hash()?;
    let bytes = fetch(
        &format!("https://github.com/{OFFICIAL_REPO}/releases/download/{tag}/plugin-registry.json"),
        METADATA_LIMIT,
    )?;
    if !crate::checksum::hex(&Sha256::digest(&bytes)).eq_ignore_ascii_case(hash) {
        return Err(Failure::InvalidRelease);
    }
    let packages: Vec<OfficialPackage> =
        serde_json::from_slice(&bytes).map_err(|_| Failure::InvalidRelease)?;
    for entry in &mut entries {
        let Some(package) = packages
            .iter()
            .find(|p| p.id == entry.id && p.target == entry.target)
        else {
            continue;
        };
        if package.api_version != crate::plugins::package::API_VERSION
            || (package.linux_only && !cfg!(target_os = "linux"))
            || compare(&package.version, &entry.version) != UpdateStatus::Available
        {
            continue;
        }
        let name = format!("{}-{}.tar.gz", entry.id, entry.target);
        let package_asset = release
            .assets
            .iter()
            .find(|a| a.name == name)
            .ok_or(Failure::InvalidRelease)?;
        if package_asset.size > super::ARCHIVE_LIMIT as u64 {
            continue;
        }
        if package_asset.size == 0 {
            return Err(Failure::InvalidRelease);
        }
        entry.sha256 = Some(package_asset.hash()?.to_owned());
        entry.tag = tag.clone();
        entry.version.clone_from(&package.version);
        entry.linux_only = package.linux_only;
    }
    Ok(entries)
}

pub(super) fn community(repo: String, data: &[u8]) -> Result<Entry, Failure> {
    let release: Release = serde_json::from_slice(data).map_err(|_| Failure::InvalidRelease)?;
    let tag = release.tag_name;
    let version = tag.strip_prefix('v').unwrap_or(&tag);
    if !identifier(version, 48) || version.contains('_') {
        return Err(Failure::InvalidRelease);
    }
    let native = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let mut builds = Vec::new();
    for asset in release.assets {
        let Some(stem) = asset.name.strip_suffix(".tar.gz") else {
            continue;
        };
        let Some((id, target)) = ["wasm32", &native].into_iter().find_map(|target| {
            stem.strip_suffix(target)?
                .strip_suffix('-')
                .map(|id| (id, target))
        }) else {
            continue;
        };
        if !name(id)
            || !is_supported_target(target)
            || asset.size == 0
            || asset.size > super::ARCHIVE_LIMIT as u64
        {
            continue;
        }
        let digest = asset.hash()?;
        builds.push((id.to_owned(), target, digest.to_ascii_lowercase()));
    }
    builds.sort_by_key(|(_, target, _)| *target != "wasm32");
    let (id, target, digest) = builds.first().ok_or(Failure::InvalidRelease)?;
    if builds.iter().skip(1).any(|b| b.0 != *id || b.1 == *target) {
        return Err(Failure::InvalidRelease);
    }
    Ok(Entry {
        id: id.clone(),
        title: Label {
            en: id.clone(),
            ru: id.clone(),
        },
        version: version.into(),
        repository: repo,
        target: (*target).into(),
        tag,
        sha256: Some(digest.clone()),
        linux_only: false,
        expected_from: None,
    })
}

pub(super) fn valid_digest(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|c| c.is_ascii_hexdigit())
}

#[cfg(not(target_os = "espidf"))]
pub(super) fn get(url: &str, limit: usize) -> Result<Vec<u8>> {
    use reqwest::{blocking::Client, redirect::Policy};
    use std::{io::Read, time::Duration};

    let client = Client::builder()
        .tls_backend_preconfigured(crate::http_tls::client_config())
        .https_only(true)
        .user_agent("Goodwin")
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(90))
        .redirect(Policy::custom(|attempt| {
            let url = attempt.url();
            if attempt.previous().len() < 6
                && url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.port().is_none()
                && matches!(
                    url.host_str(),
                    Some(
                        "github.com"
                            | "release-assets.githubusercontent.com"
                            | "objects.githubusercontent.com"
                            | "api.github.com"
                    )
                )
            {
                attempt.follow()
            } else {
                attempt.error("Unexpected GitHub redirect")
            }
        }))
        .build()?;
    let response = client
        .get(url)
        .send()
        .and_then(|response| response.error_for_status())
        .map_err(reqwest::Error::without_url)?;
    ensure!(
        response.content_length().is_none_or(|n| n <= limit as u64),
        "GitHub response exceeds size limit"
    );
    let mut bytes = Vec::new();
    response
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .context("Read GitHub release")?;
    ensure!(bytes.len() <= limit, "GitHub response exceeds size limit");
    Ok(bytes)
}
