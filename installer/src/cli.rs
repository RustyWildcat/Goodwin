use std::{ffi::OsString, path::PathBuf};

use goodwin_error::{Context, Result, bail, ensure};

use crate::{
    package::Source,
    station::{self, Address, Model},
    wake_catalog::valid_model_id,
};

pub(crate) const USAGE: &str = "\
Использование
  goodwin-installer install <адрес[:порт]> [--package <путь>] [--adb <путь>] [--model keep|<id>] [--model-dir <путь>]
  goodwin-installer --help
  goodwin-installer --version
  goodwin-installer list-usb
  goodwin-installer wifi-list <адрес|usb|usb:серийный-номер> [--adb <путь>]
  goodwin-installer wifi-add <адрес|usb|usb:серийный-номер> <SSID> [--open] [--adb <путь>]

Для wifi-add передайте пароль одной строкой через стандартный ввод или укажите --open.

Укажите IP-адрес, имя Станции, usb для автопоиска или usb:СЕРИЙНЫЙ_НОМЕР. Сетевой порт ADB по умолчанию 5555.
  --package  Локальный архив или папка со сборкой. По умолчанию свежий релиз с GitHub.
  --adb      Путь к adb. По умолчанию рядом с установщиком или в PATH.
  --model    ID из каталога Goodwin-wakeword, например egor-micro.
             По умолчанию keep, при первой установке goodwin-standard.
  --model-dir  Локальная папка релиза с metadata.json и файлом выбранной модели.

Ход установки выводится в stderr, адрес панели при успехе в stdout.
";

pub(crate) enum Action {
    Wifi(WifiOptions),
    ListUsb,
    Gui,
    Help,
    Version,
    Install(InstallOptions),
}

pub(crate) struct WifiOptions {
    address: Option<Address>,
    adb: Option<PathBuf>,
    ssid: Option<String>,
    open: bool,
}

pub(crate) struct InstallOptions {
    address: Option<Address>,
    adb: Option<PathBuf>,
    source: Source,
    model: Model,
    model_dir: Option<PathBuf>,
}

pub(crate) fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Action> {
    let Some(mode) = args.next() else {
        return Ok(Action::Gui);
    };
    if matches!(
        mode.to_str(),
        Some("--help" | "-h" | "--version" | "-V" | "list-usb")
    ) {
        ensure!(
            args.next().is_none(),
            "После {mode:?} аргументы не ожидаются"
        );
        return Ok(match mode.to_str() {
            Some("list-usb") => Action::ListUsb,
            Some("--version" | "-V") => Action::Version,
            _ => Action::Help,
        });
    }
    let wifi = mode == "wifi-add" || mode == "wifi-list";
    ensure!(mode == "install" || wifi, "Неизвестная команда {mode:?}");
    let address = args.next().context("Укажите адрес Станции")?;
    if address == "--help" || address == "-h" {
        ensure!(args.next().is_none(), "После --help аргументы не ожидаются");
        return Ok(Action::Help);
    }
    let address = address.to_str().context("Некорректная кодировка адреса")?;
    let address = (address != "usb")
        .then(|| Address::parse(address))
        .transpose()?;
    let mut adb = None;
    if wifi {
        let ssid = if mode == "wifi-add" {
            Some(
                args.next()
                    .context("Укажите SSID")?
                    .into_string()
                    .map_err(|_| goodwin_error::report!("Некорректная кодировка SSID"))?,
            )
        } else {
            None
        };
        let mut open = false;
        while let Some(option) = args.next() {
            match option.to_str() {
                Some("--open") if ssid.is_some() && !open => open = true,
                Some("--adb") if adb.is_none() => adb = Some(value(&mut args, "--adb")?.into()),
                _ => bail!("Неизвестный или повторный параметр Wi-Fi"),
            }
        }
        return Ok(Action::Wifi(WifiOptions {
            address,
            adb,
            ssid,
            open,
        }));
    }
    let mut package = None;
    let mut model = None;
    let mut model_dir = None;
    while let Some(option) = args.next() {
        match option.to_str() {
            Some("--adb") => {
                ensure!(adb.is_none(), "Параметр --adb указан повторно");
                adb = Some(PathBuf::from(value(&mut args, "--adb")?));
            }
            Some("--package") => {
                ensure!(package.is_none(), "Параметр --package указан повторно");
                package = Some(PathBuf::from(value(&mut args, "--package")?));
            }
            Some("--model-dir") => {
                ensure!(model_dir.is_none(), "Параметр --model-dir указан повторно");
                model_dir = Some(PathBuf::from(value(&mut args, "--model-dir")?));
            }
            Some("--model") => {
                ensure!(model.is_none(), "Параметр --model указан повторно");
                model = Some(match value(&mut args, "--model")?.to_str() {
                    Some("keep") => Model::Keep,
                    Some(id) if valid_model_id(id) => Model::Id(id.into()),
                    _ => bail!("Для --model используйте keep или ID модели из каталога"),
                });
            }
            _ => bail!("Неизвестный параметр {option:?}"),
        }
    }
    Ok(Action::Install(InstallOptions {
        address,
        adb,
        source: package.map_or(Source::Latest, Source::Local),
        model: model.unwrap_or_default(),
        model_dir,
    }))
}

pub(crate) fn add_wifi(options: WifiOptions) -> Result<String> {
    use std::io::{self, BufRead, IsTerminal, Read};
    let adb = options.adb.unwrap_or_else(station::default_adb);
    let address = match options.address {
        Some(a) => a,
        None => station::usb::scan(&adb)?.single()?,
    };
    let mut networks = station::wifi::load(&adb, &address)?;
    let Some(ssid) = options.ssid else {
        let mut lines = vec![
            if networks.writable {
                "Доступно редактирование"
            } else {
                "Только чтение"
            }
            .to_owned(),
        ];
        lines.extend(
            networks
                .rows
                .iter()
                .map(|n| format!("{}\t{}", n.priority, n.name)),
        );
        return Ok(lines.join("\n"));
    };
    let mut password = String::new();
    if !options.open {
        ensure!(
            !io::stdin().is_terminal(),
            "Передайте пароль через стандартный ввод."
        );
        io::stdin().lock().take(67).read_line(&mut password)?;
        if password.ends_with('\n') {
            password.pop();
            if password.ends_with('\r') {
                password.pop();
            }
        }
        ensure!(!password.is_empty(), "Передайте пароль или укажите --open.");
    }
    networks.edit(None, ssid, password, options.open)?;
    let (_, message) = station::wifi::save(&adb, &address, &networks)?;
    Ok(message.into())
}

fn value(args: &mut impl Iterator<Item = OsString>, option: &str) -> Result<OsString> {
    args.next()
        .filter(|value| !value.is_empty() && !value.as_encoded_bytes().starts_with(b"--"))
        .with_context(|| format!("Укажите значение для {option}"))
}

pub(crate) fn install(options: InstallOptions) -> Result<()> {
    let adb = options.adb.unwrap_or_else(station::default_adb);
    let address = match options.address {
        Some(address) => address,
        None => station::usb::scan(&adb)?.single()?,
    };
    let installed = station::install(
        &adb,
        address,
        options.source,
        options.model,
        options.model_dir.as_deref(),
        |line| {
            eprintln!("{line}");
        },
    )?;
    let action = if installed.updated {
        "Goodwin обновлён"
    } else {
        "Goodwin установлен"
    };
    eprintln!("{action}. Пакет {}", installed.source);
    println!("{}", installed.panel);
    Ok(())
}

#[cfg(test)]
mod tests;
