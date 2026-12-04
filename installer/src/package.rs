use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use goodwin_error::{Context, Result, bail, ensure};
use reqwest::blocking::Client;

use crate::checksum::Sha256Writer;
use crate::station_profile::{RELEASE_REPO, StationProfile};

const SUMS: &str = "SHA256SUMS";
const PACKAGE_LIMIT: u64 = 128 * 1024 * 1024;
const METADATA_LIMIT: u64 = 64 * 1024;

pub(crate) enum Source {
    Latest,
    Local(PathBuf),
}

pub(crate) fn prepare(
    source: Source,
    work: &Path,
    profile: &StationProfile,
    log: &impl Fn(String),
) -> Result<String> {
    let unpack = work.join("payload");
    let name = profile.archive();
    let prefix = profile.prefix();
    fs::create_dir_all(&unpack)?;
    let label = match source {
        Source::Latest => {
            let archive = work.join(&name);
            let tag = download_release(work, &name, log)?;
            log("Проверяем пакет Goodwin…".into());
            unpack_archive(&archive, &unpack, &prefix)?;
            tag
        }
        Source::Local(path) => {
            log("Проверяем локальную сборку…".into());
            ensure!(
                path.is_file() || path.is_dir(),
                "Локальная сборка недоступна: {}",
                path.display()
            );
            let archive = if path.is_file() {
                path.clone()
            } else {
                path.join(&name)
            };
            if archive.is_file() {
                let manifest = archive.with_file_name(SUMS);
                if archive
                    .file_name()
                    .is_some_and(|file| file == name.as_str())
                    && manifest.is_file()
                {
                    verify(&archive, &name, &read_checksums(&manifest)?)?;
                }
                unpack_archive(&archive, &unpack, &prefix)?;
            } else {
                let nested = path.join(&prefix);
                let files = if !path.join("goodwin").is_file() && nested.is_dir() {
                    &nested
                } else {
                    &path
                };
                copy_folder(files, &unpack, &name)?;
            }
            path.display().to_string()
        }
    };
    profile.verify_binary(File::open(unpack.join("goodwin"))?)?;
    Ok(label)
}

fn download_release(work: &Path, archive_name: &str, log: &impl Fn(String)) -> Result<String> {
    let client = Client::builder()
        .tls_backend_preconfigured(crate::http_tls::client_config())
        .https_only(true)
        .user_agent("GoodwinInstaller")
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(240))
        .build()?;
    let release = client
        .get(format!("https://github.com/{RELEASE_REPO}/releases/latest"))
        .timeout(Duration::from_secs(30))
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .context("Не удалось получить последний релиз Goodwin с GitHub")?;
    let tag = release
        .url()
        .path()
        .strip_prefix(&format!("/{RELEASE_REPO}/releases/tag/"))
        .filter(|tag| release.url().host_str() == Some("github.com") && release_tag(tag))
        .context("GitHub не вернул тег последнего релиза Goodwin")?
        .to_owned();
    log(format!("Найден релиз {tag}. Скачиваем пакет…"));
    for (name, limit) in [(SUMS, METADATA_LIMIT), (archive_name, PACKAGE_LIMIT)] {
        let response = client
            .get(format!(
                "https://github.com/{RELEASE_REPO}/releases/download/{tag}/{name}"
            ))
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .map_err(reqwest::Error::without_url)
            .with_context(|| format!("Не удалось скачать {name} из релиза {tag}"))?;
        copy_limited(response, &work.join(name), limit)?;
    }
    verify(
        &work.join(archive_name),
        archive_name,
        &read_checksums(&work.join(SUMS))?,
    )?;
    Ok(tag)
}

fn release_tag(tag: &str) -> bool {
    tag.strip_prefix('v').is_some_and(|version| {
        let mut parts = version.split('.');
        (&mut parts)
            .take(3)
            .filter(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
            .count()
            == 3
            && parts.next().is_none()
    })
}

fn unpack_archive(source: &Path, output: &Path, prefix: &str) -> Result<()> {
    let input = File::open(source)?;
    ensure!(
        input.metadata()?.len() <= PACKAGE_LIMIT,
        "Пакет слишком большой"
    );
    let mut archive = tar::Archive::new(GzDecoder::new(input));
    let mut seen = HashSet::new();
    let mut left = PACKAGE_LIMIT;
    let directory = format!("{prefix}/");
    for (index, entry) in archive.entries()?.enumerate() {
        let entry = entry?;
        ensure!(index < 32 && entry.size() <= left, "Пакет слишком большой");
        left -= entry.size();
        let path = entry.path_bytes();
        let path = std::str::from_utf8(&path)?;
        let kind = entry.header().entry_type();
        if kind.is_dir() && path.trim_end_matches('/') == prefix {
            continue;
        }
        ensure!(kind.is_file(), "В пакете есть специальный файл: {path}");
        let name = path.strip_prefix(&directory).with_context(|| {
            format!("Для этой Станции ожидается каталог {directory}, в пакете: {path}")
        })?;
        ensure!(seen.insert(name.to_owned()), "Повторяющийся файл: {name}");
        if matches!(name, "README.md" | "LICENSE" | "start.sh") {
            continue;
        }
        ensure!(
            name == "goodwin" || name == SUMS,
            "Неожиданный файл: {name}"
        );
        let dest = output.join(name);
        let limit = if name == SUMS {
            METADATA_LIMIT
        } else {
            PACKAGE_LIMIT
        };
        copy_limited(entry, &dest, limit)?;
    }
    let sums = read_checksums(&output.join(SUMS)).context("Некорректный манифест пакета")?;
    verify(&output.join("goodwin"), "goodwin", &sums)
}

fn copy_folder(source: &Path, output: &Path, archive_name: &str) -> Result<()> {
    let manifest = source.join(SUMS);
    let sums = manifest
        .is_file()
        .then(|| read_checksums(&manifest))
        .transpose()?;
    let file = File::open(source.join("goodwin")).with_context(|| {
        format!("В папке нет файла goodwin. Выберите папку с архивом {archive_name} или распакованной сборкой")
    })?;
    let dest = output.join("goodwin");
    copy_limited(file, &dest, PACKAGE_LIMIT)?;
    if let Some(sums) = &sums {
        verify(&dest, "goodwin", sums)?;
    }
    Ok(())
}

fn copy_limited(input: impl Read, dest: &Path, limit: u64) -> Result<u64> {
    let copied = io::copy(&mut input.take(limit + 1), &mut File::create(dest)?)?;
    ensure!(
        copied <= limit,
        "Файл превышает допустимый размер: {}",
        dest.display()
    );
    Ok(copied)
}

fn read_checksums(path: &Path) -> Result<HashMap<String, String>> {
    let mut manifest = String::new();
    File::open(path)?
        .take(METADATA_LIMIT + 1)
        .read_to_string(&mut manifest)?;
    ensure!(
        manifest.len() as u64 <= METADATA_LIMIT,
        "SHA256SUMS слишком большой"
    );
    let mut sums = HashMap::new();
    for line in manifest.lines() {
        let Some((hash, name)) = line.split_once(' ') else {
            bail!("Некорректная строка SHA256SUMS");
        };
        let name = name
            .strip_prefix([' ', '*'])
            .context("Некорректная строка SHA256SUMS")?;
        ensure!(
            hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "Некорректный SHA-256"
        );
        ensure!(
            sums.insert(name.to_owned(), hash.to_owned()).is_none(),
            "Повторяющаяся запись в SHA256SUMS: {name}"
        );
    }
    Ok(sums)
}

fn checksum(path: &Path) -> Result<String> {
    let mut hash = Sha256Writer::default();
    io::copy(
        &mut File::open(path).with_context(|| format!("Не удалось открыть {}", path.display()))?,
        &mut hash,
    )?;
    Ok(hash.finish())
}

fn verify(path: &Path, name: &str, sums: &HashMap<String, String>) -> Result<()> {
    let expected = sums
        .get(name)
        .with_context(|| format!("Нет SHA-256 для {name}"))?;
    ensure!(
        expected.eq_ignore_ascii_case(&checksum(path)?),
        "SHA-256 не совпадает для {name}"
    );
    Ok(())
}

pub(crate) fn build_payload(work: &Path, model: Option<&str>) -> Result<u64> {
    let input = work.join("payload");
    let output = work.join("payload.tar.gz");
    let mut manifest = File::create(input.join(SUMS))?;
    let files = std::iter::once("goodwin")
        .chain(model.into_iter().flat_map(|name| [name, "wake-model.json"]));
    for name in files.clone() {
        writeln!(manifest, "{}  {name}", checksum(&input.join(name))?)?;
    }
    let mut archive =
        tar::Builder::new(GzEncoder::new(File::create(&output)?, Compression::fast()));
    let mut unpacked_bytes = 0;
    for name in files.chain([SUMS]) {
        let file = input.join(name);
        unpacked_bytes += file.metadata()?.len();
        archive.append_path_with_name(file, name)?;
    }
    archive.into_inner()?.finish()?;
    Ok((output.metadata()?.len() + unpacked_bytes).div_ceil(1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mini3() -> &'static StationProfile {
        StationProfile::from_board("bergamot").unwrap()
    }

    fn fixture_profile() -> StationProfile {
        StationProfile {
            id: "fixture".into(),
            board: "fixture-board".into(),
            target: mini3().target.clone(),
            label: "Fixture Station".into(),
            legacy_binaries: Default::default(),
        }
    }

    fn local_fixture(folder: &Path) {
        let mut elf = vec![0; 20];
        elf[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
        elf[16] = 2;
        elf[18] = 0xb7;
        elf.extend_from_slice(b"Goodwin/station-build/v1/mini3/aarch64-unknown-linux-musl\0");
        fs::write(folder.join("goodwin"), elf).unwrap();
    }

    #[test]
    fn an_untagged_local_build_must_match_a_published_binary_byte_for_byte() {
        let input = tempfile::tempdir().unwrap();
        local_fixture(input.path());
        let binary = input.path().join("goodwin");
        let mut data = fs::read(&binary).unwrap();
        data.truncate(20);
        fs::write(&binary, &data).unwrap();
        let mut profile = fixture_profile();
        profile
            .legacy_binaries
            .insert("v0.1.0".into(), checksum(&binary).unwrap());
        profile.verify_binary(File::open(&binary).unwrap()).unwrap();
        data.push(0);
        fs::write(&binary, data).unwrap();
        assert!(profile.verify_binary(File::open(binary).unwrap()).is_err());
    }

    #[test]
    fn packages_for_different_boards_cannot_be_interchanged_even_with_the_same_cpu() {
        for (board, other_board) in [
            ("yandexmini", "yandexmini2nc"),
            ("yandexmini2", "yandexmini"),
            ("yandexmini2", "yandexmini2nc"),
            ("yandexmini2nc", "yandexmini2"),
            ("plum", "plumnc"),
            ("plumnc", "plum"),
            ("pickle", "bergamot"),
            ("bergamot", "pickle"),
        ] {
            let profile = StationProfile::from_board(board).unwrap();
            let other = StationProfile::from_board(other_board).unwrap();
            let mut elf = vec![0; 20];
            elf[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
            elf[16] = 2;
            elf[18] = 183;
            elf.extend_from_slice(
                format!(
                    "Goodwin/station-build/v1/{}/{}\0",
                    profile.id, profile.target
                )
                .as_bytes(),
            );
            assert!(profile.verify_binary(std::io::Cursor::new(&elf)).is_ok());
            assert!(other.verify_binary(std::io::Cursor::new(&elf)).is_err());
        }
    }

    #[test]
    fn archive_must_match_both_the_directory_and_the_compiled_profile() {
        let other = fixture_profile();
        let input = tempfile::tempdir().unwrap();
        local_fixture(input.path());
        let binary = input.path().join("goodwin");
        let archives = tempfile::tempdir().unwrap();
        let mut elf = fs::read(&binary).unwrap();
        elf.truncate(20);
        elf.extend_from_slice(b"Goodwin/station-build/v1/fixture/aarch64-unknown-linux-musl\0");
        fs::write(&binary, elf).unwrap();
        fs::write(
            input.path().join(SUMS),
            format!("{}  goodwin\n", checksum(&binary).unwrap()),
        )
        .unwrap();
        for (profile, prefix, expected) in [
            (&other, other.prefix(), None),
            (
                mini3(),
                other.prefix(),
                Some("ожидается каталог goodwin-mini3/"),
            ),
            (mini3(), mini3().prefix(), Some("метку профиля mini3")),
        ] {
            let mut archive = tar::Builder::new(GzEncoder::new(
                File::create(archives.path().join(profile.archive())).unwrap(),
                Compression::fast(),
            ));
            for name in ["goodwin", SUMS] {
                archive
                    .append_path_with_name(input.path().join(name), format!("{prefix}/{name}"))
                    .unwrap();
            }
            archive.into_inner().unwrap().finish().unwrap();
            let work = tempfile::tempdir().unwrap();
            let result = prepare(
                Source::Local(archives.path().into()),
                work.path(),
                profile,
                &|_| {},
            );
            match expected {
                Some(message) => assert!(result.unwrap_err().to_string().contains(message)),
                None => {
                    result.unwrap();
                }
            }
        }
    }

    #[test]
    fn local_archive_and_unpacked_directory_produce_the_same_payload() {
        let input = tempfile::tempdir().unwrap();
        local_fixture(input.path());
        let unpacked = tempfile::tempdir().unwrap();
        let source = Source::Local(input.path().into());
        prepare(source, unpacked.path(), mini3(), &|_| {}).unwrap();
        build_payload(unpacked.path(), None).unwrap();

        let mut archive = tar::Builder::new(GzEncoder::new(
            File::create(input.path().join(mini3().archive())).unwrap(),
            Compression::fast(),
        ));
        for name in ["goodwin", SUMS] {
            archive
                .append_path_with_name(
                    unpacked.path().join("payload").join(name),
                    format!("{}/{name}", mini3().prefix()),
                )
                .unwrap();
        }
        archive.into_inner().unwrap().finish().unwrap();
        let packed = tempfile::tempdir().unwrap();
        prepare(
            Source::Local(input.path().into()),
            packed.path(),
            mini3(),
            &|_| {},
        )
        .unwrap();
        build_payload(packed.path(), None).unwrap();
        let selected_archive = tempfile::tempdir().unwrap();
        prepare(
            Source::Local(input.path().join(mini3().archive())),
            selected_archive.path(),
            mini3(),
            &|_| {},
        )
        .unwrap();
        build_payload(selected_archive.path(), None).unwrap();
        assert_eq!(
            fs::read(unpacked.path().join("payload/SHA256SUMS")).unwrap(),
            fs::read(packed.path().join("payload/SHA256SUMS")).unwrap(),
        );
        assert_eq!(
            fs::read(unpacked.path().join("payload/SHA256SUMS")).unwrap(),
            fs::read(selected_archive.path().join("payload/SHA256SUMS")).unwrap(),
        );
    }

    #[test]
    fn local_checksum_mismatch_stops_package_preparation() {
        let input = tempfile::tempdir().unwrap();
        local_fixture(input.path());
        let sha = checksum(&input.path().join("goodwin")).unwrap();
        fs::write(input.path().join(SUMS), format!("{sha}  goodwin\n")).unwrap();
        let mut binary = File::options()
            .append(true)
            .open(input.path().join("goodwin"))
            .unwrap();
        binary.write_all(b"changed").unwrap();
        drop(binary);
        let work = tempfile::tempdir().unwrap();
        let error = prepare(
            Source::Local(input.path().into()),
            work.path(),
            mini3(),
            &|_| {},
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("SHA-256 не совпадает для goodwin")
        );
        assert!(!work.path().join("payload.tar.gz").exists());
    }

    #[test]
    #[ignore = "downloads the public Station package from GitHub"]
    fn latest_public_release_has_a_valid_station_package() {
        let work = tempfile::tempdir().unwrap();
        let tag = prepare(Source::Latest, work.path(), mini3(), &|line| {
            println!("{line}")
        })
        .unwrap();
        build_payload(work.path(), None).unwrap();
        assert!(release_tag(&tag));
        assert!(work.path().join("payload.tar.gz").is_file());
    }
}
