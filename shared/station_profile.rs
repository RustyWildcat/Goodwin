use std::{
    collections::BTreeMap,
    io::{self, Read, Seek},
    sync::LazyLock,
};

use crate::checksum::Sha256Writer;
use goodwin_error::{Context, Result, ensure};
use serde::Deserialize;

pub(crate) const RELEASE_REPO: &str = "RustyWildcat/Goodwin";

#[derive(Debug, Deserialize)]
pub(crate) struct StationProfile {
    pub id: String,
    pub board: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub target: String,
    pub label: String,
    #[serde(default, deserialize_with = "goodwin_json::string_map::deserialize")]
    pub legacy_binaries: BTreeMap<String, String>,
}

pub(crate) static PROFILES: LazyLock<Vec<StationProfile>> = LazyLock::new(|| {
    goodwin_json::from_str(include_str!("station-profiles.json")).expect("Station profile catalog")
});

impl StationProfile {
    pub fn detect(config: &[u8], architecture: &str) -> Result<&'static Self> {
        #[derive(Deserialize)]
        struct Firmware {
            common: Common,
        }
        #[derive(Deserialize)]
        struct Common {
            #[serde(rename = "deviceType")]
            board: String,
        }

        let firmware: Firmware = goodwin_json::from_slice(config)
            .context("Не удалось определить плату по common.deviceType в quasar.cfg")?;
        let board = firmware.common.board;
        let profile = Self::from_board(&board)
            .with_context(|| format!("Неизвестная плата Станции: {board}"))?;
        ensure!(
            profile.architecture() == architecture,
            "Плата {board} сообщает архитектуру {architecture}, ожидается {}",
            profile.architecture()
        );
        Ok(profile)
    }

    pub fn from_board(board: &str) -> Option<&'static Self> {
        PROFILES.iter().find(|p| {
            p.board.eq_ignore_ascii_case(board)
                || p.aliases
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(board))
        })
    }

    pub fn architecture(&self) -> &str {
        self.target.split('-').next().expect("target architecture")
    }

    pub fn prefix(&self) -> String {
        format!("goodwin-{}", self.id)
    }

    pub fn archive(&self) -> String {
        format!("{}-{}.tar.gz", self.prefix(), self.architecture())
    }

    pub fn verify_binary(&self, mut binary: impl Read + Seek) -> Result<()> {
        let mut header = [0; 20];
        ensure!(
            binary.read_exact(&mut header).is_ok()
                && self.architecture() == "aarch64"
                && &header[..7] == b"\x7fELF\x02\x01\x01"
                && matches!(u16::from_le_bytes([header[16], header[17]]), 2 | 3)
                && header[18..] == [183, 0],
            "Для {} требуется исполняемый файл ELF {}",
            self.label,
            self.target
        );
        let marker = format!("Goodwin/station-build/v1/{}/{}\0", self.id, self.target);
        if contains_marker(&mut binary, marker.as_bytes())? {
            return Ok(());
        }
        // Untagged releases can still be identified offline, including extracted local packages.
        binary.rewind()?;
        let mut hash = Sha256Writer::default();
        io::copy(&mut binary, &mut hash)?;
        let digest = hash.finish();
        ensure!(
            self.legacy_binaries.values().any(|known| *known == digest),
            "Сборка не содержит метку профиля {} для {} и не совпадает с известным релизом",
            self.id,
            self.target
        );
        Ok(())
    }
}

// Keep the panel updater's memory bounded even for a large release executable.
fn contains_marker(mut input: impl Read, marker: &[u8]) -> std::io::Result<bool> {
    let mut buffer = vec![0; 64 * 1024 + marker.len()];
    let mut carry = 0;
    loop {
        let read = input.read(&mut buffer[carry..])?;
        if read == 0 {
            return Ok(false);
        }
        let length = carry + read;
        if buffer[..length]
            .windows(marker.len())
            .any(|part| part == marker)
        {
            return Ok(true);
        }
        carry = length.min(marker.len() - 1);
        buffer.copy_within(length - carry..length, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mini2_variants_share_the_package_for_the_firmware_board() {
        for board in ["yandexmini_2", "yandexmini2", "yandexmini2nc"] {
            let config = format!(r#"{{"common":{{"deviceType":"{board}"}}}}"#);
            let profile = StationProfile::detect(config.as_bytes(), "aarch64").unwrap();
            assert_eq!(profile.archive(), "goodwin-mini2-aarch64.tar.gz");
            assert!(StationProfile::detect(config.as_bytes(), "armv7l").is_err());
        }
    }

    #[test]
    fn firmware_board_and_cpu_must_both_match() {
        let config = br#"{"common":{"deviceType":"bergamot"}}"#;
        assert_eq!(
            StationProfile::detect(config, "aarch64").unwrap().id,
            "mini3"
        );
        assert!(StationProfile::detect(config, "armv7l").is_err());
        for board in ["pickle", "", "bergamot-pro"] {
            let config = format!(r#"{{"common":{{"deviceType":"{board}"}}}}"#);
            assert!(StationProfile::detect(config.as_bytes(), "aarch64").is_err());
        }
    }
}
