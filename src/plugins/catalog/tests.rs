use super::*;
use serde_json::json;

const REPO: &str = "alice/lights";
const BYTES: &[u8] = b"fixture release asset";

fn release(id: &str, version: &str, bytes: &[u8]) -> Vec<u8> {
    let target = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    serde_json::to_vec(&json!({
        "tag_name": format!("v{version}"),
        "assets": [{
            "name": format!("{id}-{target}.tar.gz"), "size": bytes.len(),
            "digest": format!("sha256:{}", crate::checksum::hex(&Sha256::digest(bytes))),
        }]
    }))
    .unwrap()
}

fn add(catalog: &Catalog, repo: &str, release: &[u8]) -> Result<(), Failure> {
    let action = Action::Add {
        url: format!("https://github.com/{repo}"),
    };
    let result = catalog.run_with(action, |url, limit| {
        assert_eq!(
            url,
            format!("https://api.github.com/repos/{repo}/releases/latest")
        );
        assert_eq!(limit, METADATA_LIMIT);
        Ok(release.to_owned())
    })?;
    assert!(result.is_none());
    Ok(())
}

fn install() -> Action {
    Action::Install {
        id: "lights".into(),
        repository: REPO.into(),
        version: "1.0".into(),
        from: None,
    }
}

#[test]
fn repository_links_are_canonical_and_cannot_select_another_download_host() {
    assert_eq!(
        github::repository(" https://github.com/Alice/Lights.git/ ").unwrap(),
        REPO
    );
    for link in [
        "http://github.com/a/b",
        "https://github.com.evil.invalid/a/b",
        "https://user@github.com/a/b",
        "https://github.com/a/b/releases",
        "https://github.com/a/b?repo=c",
        "https://github.com/a/b#readme",
        "https://github.com:444/a/b",
        "https://github.com/a/%2F",
        "https://github.com/rustywildcat/goodwin",
    ] {
        assert_eq!(
            github::repository(link),
            Err(Failure::InvalidRepository),
            "{link}"
        );
    }
}

#[test]
fn adding_a_source_only_saves_metadata_and_install_uses_the_reviewed_release() {
    let dir = tempfile::tempdir().unwrap();
    add(
        &Catalog::new(dir.path()),
        REPO,
        &release("lights", "1.0", BYTES),
    )
    .unwrap();
    let catalog = Catalog::new(dir.path());
    let entry = catalog.list(|_| None).unwrap().pop().unwrap();
    assert!(!entry.official && entry.compatible);
    let (entry, bytes) = catalog
        .run_with(install(), |url, limit| {
            assert!(
                url.starts_with("https://github.com/alice/lights/releases/download/v1.0/lights-")
            );
            assert_eq!(limit, ARCHIVE_LIMIT);
            Ok(BYTES.to_vec())
        })
        .unwrap()
        .unwrap();
    assert_eq!(entry.version, "1.0");
    assert_eq!(bytes, BYTES);
    assert!(matches!(
        catalog.run_with(install(), |_, _| Ok(b"changed".to_vec())),
        Err(Failure::InvalidRelease)
    ));
    add(&catalog, REPO, &release("lights", "1.1", b"new")).unwrap();
    assert!(matches!(
        catalog.run_with(install(), |_, _| panic!("stale selection fetched")),
        Err(Failure::InvalidRelease)
    ));
    catalog
        .run_with(
            Action::Forget {
                id: "lights".into(),
                repository: REPO.into(),
            },
            |_, _| panic!("offline removal"),
        )
        .unwrap();
    assert!(
        Catalog::new(dir.path())
            .list(|_| None)
            .unwrap()
            .iter()
            .all(|e| e.official)
    );
}

#[test]
fn different_repositories_and_replaced_assets_cannot_take_over_catalog_ids() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::new(dir.path());
    add(&catalog, REPO, &release("lights", "1.0", BYTES)).unwrap();
    assert_eq!(
        add(&catalog, "mallory/lights", &release("lights", "2.0", BYTES)),
        Err(Failure::SourceConflict)
    );
    assert_eq!(
        add(&catalog, REPO, &release("lights", "1.0", b"replacement")),
        Err(Failure::SourceConflict)
    );
    assert_eq!(
        add(&catalog, REPO, &release("timers", "1.0", BYTES)),
        Err(Failure::SourceConflict)
    );
}

#[test]
fn checking_an_installed_source_offers_only_a_newer_semantic_version() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::new(dir.path());
    let check = || Action::Check {
        repository: REPO.into(),
    };
    assert!(matches!(
        catalog.run_with(check(), |_, _| panic!("unregistered source fetched")),
        Err(Failure::NotFound)
    ));
    add(&catalog, REPO, &release("lights", "1.9", BYTES)).unwrap();
    catalog
        .run_with(check(), |_, _| Ok(release("lights", "1.10.0", BYTES)))
        .unwrap();
    for (old, status) in [
        ("1.9", UpdateStatus::Available),
        ("1.10.0-rc.2", UpdateStatus::Available),
        ("1.10", UpdateStatus::Current),
        ("1.10.0+build", UpdateStatus::Current),
        ("2", UpdateStatus::Current),
        ("nightly", UpdateStatus::Unordered),
    ] {
        let listing = catalog
            .list(|id| (id == "lights").then(|| old.to_owned()))
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(listing.update_status, Some(status));
        assert_eq!(listing.installed_version.as_deref(), Some(old));
    }
}

#[test]
fn official_check_reads_the_verified_index_and_pins_the_plugin_asset() {
    use super::github::official;
    let hash = |bytes: &[u8]| format!("sha256:{}", crate::checksum::hex(&Sha256::digest(bytes)));
    let index = serde_json::to_vec(&json!([{
        "id":"timers","version":"42.0.0","target":"wasm32","api_version":1,"linux_only":false
    }]))
    .unwrap();
    let metadata = json!({"tag_name":"v99.0.0","assets":[
        {"name":"plugin-registry.json","digest":hash(&index),"size":index.len()},
        {"name":"timers-wasm32.tar.gz","digest":hash(BYTES),"size":BYTES.len()}
    ]});
    let bytes = serde_json::to_vec(&metadata).unwrap();
    let entries = official(&bytes, |url, _| {
        assert_eq!(
            url,
            format!(
                "https://github.com/{OFFICIAL_REPO}/releases/download/v99.0.0/plugin-registry.json"
            )
        );
        Ok(index.clone())
    })
    .unwrap();
    let entry = entries.iter().find(|e| e.id == "timers").unwrap();
    assert_eq!((&*entry.version, &*entry.tag), ("42.0.0", "v99.0.0"));
    assert_eq!(entry.sha256.as_deref(), hash(BYTES).strip_prefix("sha256:"));
    assert!(matches!(
        official(&bytes, |_, _| Ok(b"modified".to_vec())),
        Err(Failure::InvalidRelease)
    ));
    let current = json!({"tag_name":format!("v{}",env!("CARGO_PKG_VERSION")),"assets":[]});
    let entries = official(&serde_json::to_vec(&current).unwrap(), |_, _| {
        panic!("embedded catalog needs no index")
    })
    .unwrap();
    assert!(entries.iter().all(|e| e.sha256.is_none()));
}

#[test]
fn updating_requires_the_same_installed_version_and_publisher_at_commit() {
    let dir = tempfile::tempdir().unwrap();
    let slot = dir.path().join("installed");
    let staged = dir.path().join("candidate");
    let mut entry = github::community(REPO.into(), &release("lights", "1.10", BYTES)).unwrap();
    entry.expected_from = Some("1.9".into());
    let mut metadata = json!({"id":"lights","version":"1.10","title":{"en":"Lights","ru":"Свет"},
        "apiVersion":1,"target":entry.target,"executable":"bin/lights"});
    let manifest = serde_json::from_value(metadata.clone()).unwrap();
    assert_eq!(
        entry.stage(&manifest, &slot, &staged),
        Err(Failure::NotFound)
    );
    fs::create_dir(&staged).unwrap();
    fs::create_dir_all(slot.join("package/bin")).unwrap();
    fs::write(slot.join("package/bin/lights"), BYTES).unwrap();
    fs::write(slot.join("source"), REPO).unwrap();
    metadata["version"] = json!("2.0");
    let path = slot.join("package/manifest.json");
    fs::write(&path, metadata.to_string()).unwrap();
    assert_eq!(
        entry.stage(&manifest, &slot, &staged),
        Err(Failure::InvalidRelease)
    );
    metadata["version"] = json!("1.9");
    fs::write(path, metadata.to_string()).unwrap();
    entry.stage(&manifest, &slot, &staged).unwrap();
    fs::remove_file(slot.join("source")).unwrap();
    entry.stage(&manifest, &slot, &staged).unwrap();
    fs::write(slot.join("source"), "another/publisher").unwrap();
    assert_eq!(
        entry.stage(&manifest, &slot, &staged),
        Err(Failure::SourceConflict)
    );
    assert_eq!(fs::read_to_string(staged.join("source")).unwrap(), REPO);
}

#[test]
fn package_identity_and_installed_source_are_checked_before_staging() {
    let dir = tempfile::tempdir().unwrap();
    let staged = dir.path().join("candidate");
    let installed = dir.path().join("current");
    fs::create_dir(&staged).unwrap();
    let entry = github::community(REPO.into(), &release("lights", "1.0", BYTES)).unwrap();
    let mut manifest: Manifest = serde_json::from_value(json!({
        "id":"timers","title":{"en":"Lights","ru":"Свет"},"version":"1.0",
        "target":entry.target,"apiVersion":1,"executable":"bin/lights"
    }))
    .unwrap();
    assert_eq!(
        entry.stage(&manifest, &installed, &staged),
        Err(Failure::InvalidRelease)
    );
    manifest.id = entry.id.clone();
    manifest.version = "1.1".into();
    assert_eq!(
        entry.stage(&manifest, &installed, &staged),
        Err(Failure::InvalidRelease)
    );
    manifest.version = entry.version.clone();
    fs::create_dir(&installed).unwrap();
    assert_eq!(
        entry.stage(&manifest, &installed, &staged),
        Err(Failure::SourceConflict)
    );
    fs::write(installed.join("source"), "another/publisher").unwrap();
    assert_eq!(
        entry.stage(&manifest, &installed, &staged),
        Err(Failure::SourceConflict)
    );
    let installed = dir.path().join("fresh");
    entry.stage(&manifest, &installed, &staged).unwrap();
    assert_eq!(fs::read_to_string(staged.join("source")).unwrap(), REPO);
}

#[cfg(all(target_os = "linux", feature = "wasm-plugins"))]
#[test]
fn official_packages_use_the_matching_core_release_and_its_checksum() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = Catalog::new(dir.path());
    let plugin = OFFICIAL.iter().find(|e| e.id == "timers").unwrap();
    let action = Action::Install {
        id: plugin.id.clone(),
        repository: OFFICIAL_REPO.into(),
        version: plugin.version.clone(),
        from: None,
    };
    let base = format!(
        "https://github.com/{OFFICIAL_REPO}/releases/download/v{}/",
        env!("CARGO_PKG_VERSION")
    );
    let (_, bytes) = catalog
        .run_with(action, |url, _| match url.strip_prefix(&base).unwrap() {
            "SHA256SUMS" => Ok(format!(
                "{}  timers-wasm32.tar.gz\n",
                crate::checksum::hex(&Sha256::digest(BYTES))
            )
            .into_bytes()),
            "timers-wasm32.tar.gz" => Ok(BYTES.to_vec()),
            _ => panic!("unexpected download"),
        })
        .unwrap()
        .unwrap();
    assert_eq!(bytes, BYTES);
}
