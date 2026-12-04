#![cfg(unix)]

use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn headless_installer_returns_the_panel_url_and_propagates_remote_failures() {
    let scratch = tempfile::tempdir().unwrap();
    let package = scratch.path().join("Local build");
    fs::create_dir(&package).unwrap();
    let mut elf = vec![0; 20];
    elf[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    elf[16] = 2;
    elf[18] = 0xb7;
    elf.extend_from_slice(b"Goodwin/station-build/v1/mini3/aarch64-unknown-linux-musl\0");
    fs::write(package.join("goodwin"), &elf).unwrap();

    let adb = scratch.path().join("mock adb");
    fs::write(
        &adb,
        r#"#!/bin/sh
set -eu
if [ "$1" = connect ]; then
    [ "$2" = station.local:5556 ]
    echo 'mock ADB connected'
    exit
fi
[ "$1" = -s ] && [ "$2" = station.local:5556 ]
case "$3" in
    get-state) echo device ;;
    push) [ -f "$4" ] ;;
    shell)
        case "$4" in
            *S95data-services*)
                if [ "$MOCK_RECOVERY_STATUS" = skip ]; then
                    echo GOODWIN_STATION_READY aarch64 data
                else
                    echo GOODWIN_STATION_RECOVERY aarch64 data
                fi
                ;;
            *quasar.cfg) printf '{"common":{"deviceType":"%s"}}' "$MOCK_BOARD" ;;
            *config.json*)
                [ "$MOCK_RECOVERY_STATUS" = skip ] || [ -f "$MOCK_RECOVERED" ]
                echo update
                ;;
            'df -Pk /tmp')
                printf 'Filesystem 1024-blocks Used Available Capacity Mounted on\ntmpfs 65536 0 %s 0%% /tmp\n' "$MOCK_TMP_KIB"
                ;;
            *'mktemp -d /tmp/.goodwin-recovery.XXXXXX') echo /tmp/.goodwin-recovery.test02 ;;
            *mktemp*)
                case "$4" in *" $MOCK_UPLOAD_PARENT/.goodwin-upload.XXXXXX") ;; *) exit 95 ;; esac
                echo "$MOCK_UPLOAD_PARENT/.goodwin-upload.test01"
                ;;
            'sh /tmp/.goodwin-recovery.test02/install-station.sh --recover;'*)
                if [ "$MOCK_RECOVERY_STATUS" = 0 ]; then
                    touch "$MOCK_RECOVERED"
                    echo GOODWIN_INSTALL_RECOVERY_OK
                else
                    echo 'GOODWIN_INSTALL_ERROR locked'
                fi
                echo "GOODWIN_INSTALL_EXIT $MOCK_RECOVERY_STATUS"
                ;;
            'sh '*)
                case "$4" in *' keep; status='*) ;; *) exit 92 ;; esac
                if [ "$MOCK_INSTALL_STATUS" = 0 ]; then echo 'GOODWIN_INSTALL_OK update'; fi
                echo "GOODWIN_INSTALL_EXIT $MOCK_INSTALL_STATUS"
                ;;
            'rm -rf '*) ;;
            'rm -f /tmp/.goodwin-recovery.test02/install-station.sh; rmdir /tmp/.goodwin-recovery.test02') ;;
            *) exit 93 ;;
        esac
        ;;
    *) exit 94 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&adb, fs::Permissions::from_mode(0o700)).unwrap();

    let run = |status: &str, tmp_kib: &str, upload_parent: &str, recovery: &str, board: &str| {
        Command::new(env!("CARGO_BIN_EXE_goodwin-installer"))
            .args(["install", "station.local:5556", "--model", "keep", "--adb"])
            .arg(&adb)
            .arg("--package")
            .arg(&package)
            .env("MOCK_INSTALL_STATUS", status)
            .env("MOCK_BOARD", board)
            .env("MOCK_TMP_KIB", tmp_kib)
            .env("MOCK_UPLOAD_PARENT", upload_parent)
            .env("MOCK_RECOVERY_STATUS", recovery)
            .env("MOCK_RECOVERED", scratch.path().join("recovered"))
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .output()
            .unwrap()
    };
    let success = run("0", "65536", "/tmp", "skip", "bergamot");
    assert!(
        success.status.success(),
        "{}",
        String::from_utf8_lossy(&success.stderr)
    );
    assert_eq!(success.stdout, b"http://station.local:8787/\n");
    assert!(String::from_utf8_lossy(&success.stderr).contains("mock ADB connected"));

    let failure = run("2", "0", "/data/opt", "skip", "bergamot");
    assert_eq!(failure.status.code(), Some(1));
    assert!(failure.stdout.is_empty());
    assert!(String::from_utf8_lossy(&failure.stderr).contains("завершился с кодом 2"));

    let locked = run("0", "65536", "/tmp", "1", "bergamot");
    assert_eq!(locked.status.code(), Some(1));
    assert!(locked.stdout.is_empty());
    assert!(String::from_utf8_lossy(&locked.stderr).contains("Другая установка ещё идёт"));

    let unknown = run("0", "65536", "/tmp", "0", "unknown-board");
    assert_eq!(unknown.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&unknown.stderr)
            .contains("Неизвестная плата Станции: unknown-board")
    );
    assert!(!scratch.path().join("recovered").exists());
    fs::write(package.join("goodwin"), &elf[..20]).unwrap();
    let incompatible = run("0", "65536", "/tmp", "0", "bergamot");
    assert!(String::from_utf8_lossy(&incompatible.stderr).contains("метку профиля mini3"));
    assert!(!scratch.path().join("recovered").exists());
    fs::write(package.join("goodwin"), elf).unwrap();
    let recovered = run("0", "65536", "/tmp", "0", "bergamot");
    assert!(
        recovered.status.success(),
        "{}",
        String::from_utf8_lossy(&recovered.stderr)
    );
    assert_eq!(recovered.stdout, b"http://station.local:8787/\n");
}
