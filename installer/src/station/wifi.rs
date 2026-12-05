use std::{ffi::OsStr, fmt::Write as _, io::Write as _, path::Path};

use goodwin_error::{Context, Result, bail, ensure, report};

use super::{Adb, Address, FIRMWARE_CONFIG, StationProfile, connect_transport};
use crate::{checksum::hex, wifi::WifiCredentials};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Security {
    Open,
    Psk,
    Other,
}

#[derive(Clone)]
pub(crate) struct Network {
    id: Option<u32>,
    pub name: String,
    pub security: Security,
    pub priority: i32,
    original_priority: Option<i32>,
    ssid_change: Option<String>,
    key_change: Option<String>,
}

#[derive(Clone)]
pub(crate) struct Networks {
    revision: String,
    pub writable: bool,
    pub rows: Vec<Network>,
}

impl Networks {
    pub fn edit(
        &mut self,
        index: Option<usize>,
        ssid: String,
        password: String,
        open: bool,
    ) -> Result<()> {
        ensure!(self.writable, "Конфигурация доступна только для чтения.");
        let next = WifiCredentials { ssid, password }.validate().map_err(|_| report!(
            "Имя сети должно занимать 1–32 байта, пароль — 8–63 байта или 64 шестнадцатеричные цифры. Управляющие символы недопустимы."
        ))?;
        let old = index
            .map(|i| self.rows.get(i).context("Сеть отсутствует"))
            .transpose()?;
        if old.is_none() || old.is_some_and(|row| row.name != next.ssid) {
            ensure!(
                !self.rows.iter().any(|row| row.name == next.ssid),
                "Сеть с таким именем уже есть. Выберите её в списке для редактирования."
            );
        }
        ensure!(
            !old.is_some_and(|row| row.security == Security::Other),
            "Для этого типа защиты можно менять только приоритет."
        );
        let keep = !open && next.password.is_empty();
        ensure!(
            !keep || old.is_some_and(|row| row.security == Security::Psk && row.name == next.ssid),
            "Введите пароль для защищённой сети. При смене имени сети ключ нужно вычислить заново."
        );
        let security = if open { Security::Open } else { Security::Psk };
        let key = if keep {
            None
        } else if open {
            Some("open".into())
        } else {
            Some(next.psk())
        };
        let name_hex = hex(next.ssid.as_bytes());
        if let Some(i) = index {
            let row = &mut self.rows[i];
            if row.name != next.ssid {
                row.ssid_change = Some(name_hex);
                row.name = next.ssid;
            }
            if (!open || row.security != security) && key.is_some() {
                row.key_change = key;
            }
            row.security = security;
        } else {
            let priority = self.rows.last().map_or(0, |row| row.priority);
            self.rows.push(Network {
                id: None,
                name: next.ssid,
                security,
                priority,
                original_priority: None,
                ssid_change: Some(name_hex),
                key_change: key,
            });
        }
        Ok(())
    }

    #[cfg(feature = "gui")]
    pub fn move_row(&mut self, from: usize, to: usize) {
        let row = self.rows.remove(from);
        self.rows.insert(to, row);
        for (priority, row) in self.rows.iter_mut().rev().enumerate() {
            row.priority = priority as i32;
        }
    }

    #[cfg(feature = "gui")]
    pub fn has_changes(&self) -> bool {
        self.rows.iter().any(|row| {
            row.original_priority != Some(row.priority)
                || row.ssid_change.is_some()
                || row.key_change.is_some()
        })
    }

    fn changes(&self) -> Result<String> {
        let mut input = format!("{}\n", self.revision);
        let mut changed = false;
        for row in &self.rows {
            let priority =
                (row.original_priority != Some(row.priority)).then(|| row.priority.to_string());
            if priority.is_none() && row.ssid_change.is_none() && row.key_change.is_none() {
                continue;
            }
            changed = true;
            writeln!(
                input,
                "{} {} {} {}",
                row.id.map_or_else(|| "new".into(), |id| id.to_string()),
                priority.as_deref().unwrap_or("-"),
                row.ssid_change.as_deref().unwrap_or("-"),
                row.key_change.as_deref().unwrap_or("-")
            )?;
        }
        ensure!(changed, "Нет изменений для сохранения.");
        input.push_str("END\n");
        Ok(input)
    }
}

fn network_name(value: &str) -> Option<String> {
    let name = if let Some(name) = value.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        name.to_owned()
    } else if let Some(encoded) = value.strip_prefix("P\"").and_then(|s| s.strip_suffix('"')) {
        let mut bytes = encoded.bytes();
        let mut decoded = Vec::new();
        while let Some(c) = bytes.next() {
            decoded.push(if c == b'\\' {
                match bytes.next()? {
                    c @ (b'"' | b'\\') => c,
                    b'x' => {
                        let high = char::from(bytes.next()?).to_digit(16)?;
                        let low = char::from(bytes.next()?).to_digit(16)?;
                        (high * 16 + low) as u8
                    }
                    _ => return None,
                }
            } else {
                c
            });
        }
        String::from_utf8(decoded).ok()?
    } else {
        if !value.len().is_multiple_of(2) || !value.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let bytes = (0..value.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&value[i..i + 2], 16))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        String::from_utf8(bytes).ok()?
    };
    (!name.contains(char::REPLACEMENT_CHARACTER) && !name.chars().any(char::is_control))
        .then_some(name)
}

fn exchange(executable: &Path, address: &Address, input: Option<&str>) -> Result<String> {
    let serial = address.serial();
    let adb = Adb {
        executable,
        serial: &serial,
    };
    connect_transport(&adb, address, &|_| {})?;
    let firmware = adb.on_station(10, ["shell", FIRMWARE_CONFIG])?;
    StationProfile::firmware_board(firmware.as_bytes())
        .context("Выбранное устройство не распознано как Станция")?;
    let mode = if input.is_some() { "save" } else { "scan" };
    let transport = if matches!(address, Address::Usb(_)) {
        "usb"
    } else {
        "network"
    };
    // Some Station adbd versions limit inline shell commands to 4 KiB.
    // Push into a private directory and unlink the file as soon as sh opens it.
    let mut script = tempfile::NamedTempFile::new()?;
    writeln!(script, "rm -f \"$0\"\nmode={mode}\ntransport={transport}")?;
    if let Some(input) = input {
        writeln!(script, "exec <<'GOODWIN_INPUT'\n{input}GOODWIN_INPUT")?;
    }
    script.write_all(
        include_str!("../../station-wifi.sh")
            .replace("\r\n", "\n")
            .as_bytes(),
    )?;
    script.flush()?;
    let dir = adb.on_station(
        10,
        ["shell", "umask 077; mktemp -d /tmp/.goodwin-wlan.XXXXXX"],
    )?;
    ensure!(
        dir.strip_prefix("/tmp/.goodwin-wlan.")
            .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_alphanumeric())),
        "Не удалось создать временную папку Wi-Fi."
    );
    let remote = format!("{dir}/wifi.sh");
    let result = adb
        .on_station(
            20,
            [
                OsStr::new("push"),
                script.path().as_os_str(),
                OsStr::new(&remote),
            ],
        )
        .and_then(|_| adb.on_station(45, ["shell", &format!("sh {remote}")]));
    let _ = adb.on_station(5, ["shell", &format!("rm -f {remote}; rmdir {dir}")]);
    result
        .map_err(|_| report!("Станция не подтвердила результат через ADB. Обновите список сетей."))
}

fn status(output: &str) -> Result<&str> {
    match output
        .lines()
        .last()
        .and_then(|s| s.strip_prefix("GOODWIN_WIFI "))
    {
        Some("STALE") => {
            bail!("Конфигурация Wi-Fi изменилась. Обновите список и повторите изменения.")
        }
        Some("BUSY") => bail!("Настройки Wi-Fi заняты другой операцией."),
        Some("AMBIGUOUS") => {
            bail!("Обнаружено несколько конфигураций Wi-Fi. Выбрать активную не удалось.")
        }
        Some("READ_ONLY") => bail!("Конфигурация Wi-Fi доступна только для чтения."),
        Some("UNAVAILABLE") => bail!("Не найдена доступная конфигурация wpa_supplicant."),
        Some("FORMAT") => bail!("Не удалось разобрать формат конфигурации Wi-Fi."),
        Some("WRITE_FAILED") => bail!("Не удалось записать настройки Wi-Fi на Станции."),
        Some("UNCONFIRMED") => bail!(
            "Не удалось подтвердить запись конфигурации Wi-Fi на постоянный раздел. Обновите список сетей."
        ),
        Some(s) => Ok(s),
        None => bail!("Станция не подтвердила результат через ADB."),
    }
}

pub(crate) fn load(executable: &Path, address: &Address) -> Result<Networks> {
    parse(&exchange(executable, address, None)?)
}

pub(crate) fn parse(output: &str) -> Result<Networks> {
    let mut fields = status(output)?.split_whitespace();
    ensure!(
        fields.next() == Some("LIST"),
        "Не удалось получить список сетей."
    );
    let writable = match fields.next() {
        Some("writable") => true,
        Some("readonly") => false,
        _ => bail!("Неизвестный режим Wi-Fi."),
    };
    let revision = fields
        .next()
        .filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit() || c == b'-'))
        .context("Нет версии конфигурации")?
        .to_owned();
    let mut rows = Vec::new();
    for line in output
        .lines()
        .filter_map(|line| line.strip_prefix("PROFILE\t"))
    {
        let mut fields = line.splitn(4, '\t');
        let id = fields
            .next()
            .and_then(|s| s.parse().ok())
            .context("Некорректный номер сети")?;
        ensure!(id as usize == rows.len(), "Неполный список сетей");
        let priority = fields
            .next()
            .and_then(|s| s.parse().ok())
            .context("Некорректный приоритет сети")?;
        let security = match fields.next() {
            Some("open") => Security::Open,
            Some("psk") => Security::Psk,
            _ => Security::Other,
        };
        let raw_name = fields.next().context("Нет имени сети")?;
        // A binary SSID can still be reordered. Deriving its PSK from a display
        // fallback would silently use the wrong salt.
        let (name, security) = match network_name(raw_name) {
            Some(name) => (name, security),
            None => (raw_name.escape_default().to_string(), Security::Other),
        };
        rows.push(Network {
            id: Some(id),
            name,
            security,
            priority,
            original_priority: Some(priority),
            ssid_change: None,
            key_change: None,
        });
    }
    rows.sort_by_key(|row| std::cmp::Reverse(row.priority));
    Ok(Networks {
        writable,
        revision,
        rows,
    })
}

pub(crate) fn save(
    executable: &Path,
    address: &Address,
    networks: &Networks,
) -> Result<(Networks, &'static str)> {
    ensure!(
        networks.writable,
        "Конфигурация доступна только для чтения."
    );
    let output = exchange(executable, address, Some(&networks.changes()?))?;
    let (result, revision) = status(&output)?
        .split_once(' ')
        .context("Станция не подтвердила записанную версию конфигурации Wi-Fi.")?;
    let message = match result {
        "RELOADED" => "Сети сохранены. Станция перечитала настройки Wi-Fi.",
        "SAVED" => "Сети сохранены. Перезагрузите Станцию, чтобы применить настройки Wi-Fi.",
        _ => bail!("Станция не подтвердила сохранение."),
    };
    let saved = load(executable, address)
        .context("После записи не удалось перечитать конфигурацию Wi-Fi. Обновите список сетей.")?;
    confirm_saved(networks, revision, &saved)?;
    Ok((saved, message))
}

fn confirm_saved(requested: &Networks, revision: &str, saved: &Networks) -> Result<()> {
    fn profile(row: &Network) -> (&str, Security, i32) {
        (&row.name, row.security, row.priority)
    }
    ensure!(
        saved.revision == revision
            && requested
                .rows
                .iter()
                .map(profile)
                .eq(saved.rows.iter().map(profile)),
        "После записи конфигурация Wi-Fi отличается от отправленной. Обновите список сетей и проверьте изменения."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_confirmation_checks_the_file_revision_and_requested_profiles() {
        let before = "PROFILE\t0\t5\topen\t\"Guest\"\nGOODWIN_WIFI LIST writable 1-50";
        let mut requested = parse(before).unwrap();
        requested
            .edit(None, "LabWiFi".into(), "test-password".into(), false)
            .unwrap();
        assert!(confirm_saved(&requested, "1-50", &parse(before).unwrap()).is_err());
        let after = "PROFILE\t0\t5\topen\t\"Guest\"\nPROFILE\t1\t5\tpsk\t4c616257694669\nGOODWIN_WIFI LIST writable 2-99";
        let saved = parse(after).unwrap();
        assert!(confirm_saved(&requested, "1-50", &saved).is_err());
        confirm_saved(&requested, "2-99", &saved).unwrap();
    }

    #[test]
    fn encoded_network_names_use_the_original_bytes_for_password_changes() {
        assert_eq!(
            network_name(r#"P"\xd0\x94\xd0\xbe\xd0\xbc""#).as_deref(),
            Some("Дом")
        );
        assert!(network_name("feff").is_none());
    }

    #[test]
    fn editing_preserves_an_existing_key_and_uses_the_original_file_index() {
        let mut networks = parse("PROFILE\t0\t-1\topen\t\"Guest\"\nPROFILE\t1\t100\tpsk\t49454545\nGOODWIN_WIFI LIST writable 100-50").unwrap();
        assert_eq!(networks.rows[0].name, "IEEE");
        networks
            .edit(Some(0), "IEEE".into(), String::new(), false)
            .unwrap();
        assert!(networks.changes().is_err());
        assert!(
            networks
                .edit(Some(0), "New".into(), String::new(), false)
                .is_err()
        );
        networks
            .edit(Some(0), "IEEE".into(), "password".into(), false)
            .unwrap();
        assert_eq!(
            networks.changes().unwrap(),
            "100-50\n1 - - f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e\nEND\n"
        );
    }

    #[test]
    fn read_only_profiles_remain_visible_and_duplicate_adds_leave_no_changes() {
        let mut networks =
            parse("PROFILE\t0\t10\topen\t\"Дом #1\"\nGOODWIN_WIFI LIST readonly 5-20").unwrap();
        assert_eq!(networks.rows[0].name, "Дом #1");
        assert!(
            networks
                .edit(None, "Guest".into(), String::new(), true)
                .is_err()
        );
        networks.writable = true;
        assert!(
            networks
                .edit(None, "Дом #1".into(), String::new(), true)
                .is_err()
        );
        networks
            .edit(None, "Guest".into(), String::new(), true)
            .unwrap();
        assert!(
            networks
                .changes()
                .unwrap()
                .contains("new 10 4775657374 open")
        );
    }
}
