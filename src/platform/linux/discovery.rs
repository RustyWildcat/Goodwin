use std::{
    fs,
    io::{ErrorKind, Write},
    net::SocketAddr,
    path::Path,
};

use crate::discovery::{SERVICE_TYPE, hostname, instance, new_id, valid_id};
use goodwin_error::{Result, ensure};
use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};

fn speaker_id(dir: &Path) -> Result<String> {
    let path = dir.join("discovery-id");
    match fs::read_to_string(&path) {
        Ok(id) => {
            ensure!(valid_id(&id), "Invalid stored discovery ID");
            Ok(id)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let id = new_id()?;
            let mut file = tempfile::NamedTempFile::new_in(dir)?;
            file.write_all(id.as_bytes())?;
            file.as_file().sync_all()?;
            match file.persist_noclobber(&path) {
                Ok(_) => {
                    crate::persistence::sync_after_commit(dir);
                    Ok(id)
                }
                Err(error) if error.error.kind() == ErrorKind::AlreadyExists => {
                    let existing = fs::read_to_string(path)?;
                    ensure!(valid_id(&existing), "Invalid stored discovery ID");
                    Ok(existing)
                }
                Err(error) => Err(error.into()),
            }
        }
        Err(error) => Err(error.into()),
    }
}

pub(super) fn advertise(dir: &Path, address: SocketAddr) -> Result<Option<ServiceDaemon>> {
    let ip = address.ip();
    if ip.is_loopback() {
        return Ok(None);
    }
    let id = speaker_id(dir)?;
    let mut service = ServiceInfo::new(
        SERVICE_TYPE,
        &instance(&id),
        &format!("{}.local.", hostname(&id)),
        if ip.is_unspecified() {
            String::new()
        } else {
            ip.to_string()
        }
        .as_str(),
        address.port(),
        &[("id", id.as_str())][..],
    )?;
    if ip.is_unspecified() {
        service = service.enable_addr_auto();
        service.set_interfaces(vec![if ip.is_ipv4() {
            IfKind::IPv4
        } else {
            IfKind::IPv6
        }]);
    } else {
        service.set_interfaces(vec![IfKind::Addr(ip)]);
    }
    let daemon = ServiceDaemon::new()?;
    daemon.disable_interface(vec![IfKind::LoopbackV4, IfKind::LoopbackV6])?;
    daemon.register(service)?;
    Ok(Some(daemon))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_survives_restart_and_loopback_stays_private() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(advertise(dir.path(), "127.0.0.1:8787".parse()?)?.is_none());
        assert!(!dir.path().join("discovery-id").exists());
        let id = speaker_id(dir.path())?;
        assert!(valid_id(&id));
        assert_eq!(speaker_id(dir.path())?, id);
        assert_ne!(speaker_id(tempfile::tempdir()?.path())?, id);
        Ok(())
    }

    #[test]
    #[ignore = "requires a multicast-capable IPv4 interface"]
    fn publishes_the_bound_panel_port_and_persistent_id() -> Result<()> {
        use mdns_sd::ServiceEvent;
        use std::time::{Duration, Instant};
        let dir = tempfile::tempdir()?;
        let id = speaker_id(dir.path())?;
        let browser = ServiceDaemon::new()?;
        let events = browser.browse(SERVICE_TYPE)?;
        let publisher = advertise(dir.path(), "0.0.0.0:18787".parse()?)?.unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut found = false;
        while let Ok(event) = events.recv_deadline(deadline) {
            if let ServiceEvent::ServiceResolved(service) = event
                && service.get_property_val_str("id") == Some(id.as_str())
            {
                assert_eq!(service.get_port(), 18787);
                assert_eq!(service.get_hostname(), format!("{}.local.", hostname(&id)));
                found = true;
                break;
            }
        }
        publisher.shutdown()?;
        browser.shutdown()?;
        assert!(found, "Panel advertisement did not resolve");
        Ok(())
    }
}
