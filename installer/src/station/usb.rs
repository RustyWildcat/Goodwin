use std::path::Path;

use goodwin_error::{Context, Result, bail};
use nusb::MaybeFuture;

use super::{Adb, Address, FIRMWARE_CONFIG, StationProfile};

const BOOT_ID: (u16, u16) = (0x1b8e, 0xc003);
const ADB_ID: (u16, u16) = (0x18d1, 0x4e26);
pub(crate) const BOOT_HINT: &str =
    "USB Boot (1B8E:C003). Для установки загрузите Мини 1 без зажатых кнопок.";

#[derive(Default)]
pub(crate) struct Scan {
    pub boot: bool,
    pub stations: Vec<String>,
    pub waiting_for_adb: bool,
}

impl Scan {
    pub fn single(&self) -> Result<Address> {
        match self.stations.as_slice() {
            [serial] => Ok(Address::Usb(serial.clone())),
            [] if self.boot => bail!("{BOOT_HINT}"),
            [] if self.waiting_for_adb => {
                bail!("USB-устройство обнаружено. Проверьте драйвер ADB и обычную загрузку Мини 1.")
            }
            [] => bail!("Станция по USB не найдена"),
            _ => bail!("Подключено несколько Станций. Выберите usb:СЕРИЙНЫЙ_НОМЕР из list-usb."),
        }
    }
}

pub(crate) fn scan(executable: &Path) -> Result<Scan> {
    let mut scan = Scan::default();
    let mut candidates = Vec::new();
    for device in nusb::list_devices()
        .wait()
        .context("Не удалось получить список USB-устройств")?
    {
        match (device.vendor_id(), device.product_id()) {
            BOOT_ID => scan.boot = true,
            ADB_ID => candidates.push(device.serial_number().map(str::to_owned)),
            _ if device
                .interfaces()
                .any(|i| (i.class(), i.subclass(), i.protocol()) == (0xff, 0x42, 1)) =>
            {
                candidates.push(device.serial_number().map(str::to_owned))
            }
            _ => {}
        }
    }
    for candidate in candidates {
        let serial = match candidate {
            Some(serial) => serial,
            None => {
                // ADB -d is unambiguous only when exactly one USB transport is present.
                let adb = Adb {
                    executable,
                    serial: "",
                };
                let Ok(serial) = adb.run(None, 4, ["-d", "get-serialno"]) else {
                    scan.waiting_for_adb = true;
                    continue;
                };
                serial
            }
        };
        if Address::parse(&format!("usb:{serial}")).is_err() {
            continue;
        }
        let adb = Adb {
            executable,
            serial: &serial,
        };
        // Android phones can share the USB ID. Confirm Station firmware before offering it.
        match adb.on_station(4, ["shell", FIRMWARE_CONFIG]) {
            Ok(config) if StationProfile::firmware_board(config.as_bytes()).is_ok() => {
                scan.stations.push(serial)
            }
            Err(_) => {
                // A connected phone can answer ADB while lacking Station firmware.
                scan.waiting_for_adb |= !adb
                    .on_station(4, ["get-state"])
                    .is_ok_and(|s| s == "device");
            }
            _ => {}
        }
    }
    scan.stations.sort();
    scan.stations.dedup();
    Ok(scan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_running_station_is_an_automatic_install_target() {
        let mut scan = Scan {
            boot: true,
            ..Default::default()
        };
        assert!(scan.single().is_err());
        scan.stations.push("MINI1".into());
        assert_eq!(scan.single().unwrap().serial(), "MINI1");
        scan.stations.push("MINI2".into());
        assert!(scan.single().is_err());
    }
}
