use goodwin_error::Result;
use mdns_sd::{ResolvedService, ServiceDaemon, ServiceEvent};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    net::IpAddr,
    time::{Duration, Instant},
};

include!("speaker_discovery.rs");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Speaker {
    pub id: String,
    pub name: String,
    pub panel_url: String,
    pub addresses: Vec<IpAddr>,
}

fn speaker(record: &ResolvedService) -> Option<Speaker> {
    let id = record.get_property_val_str("id")?;
    let host = format!("{}.local", hostname(id));
    if !valid_id(id)
        || record.get_port() == 0
        || !record
            .get_hostname()
            .trim_end_matches('.')
            .eq_ignore_ascii_case(&host)
    {
        return None;
    }
    let mut addresses: Vec<_> = record
        .get_addresses()
        .iter()
        .map(|ip| ip.to_ip_addr())
        .collect();
    addresses.sort_unstable();
    addresses.dedup();
    Some(Speaker {
        id: id.into(),
        name: mdns_sd::instance_name_unescaped(record.get_fullname()),
        panel_url: format!("http://{host}:{}/", record.get_port()),
        addresses,
    })
}

pub(super) fn browse() -> Result<Vec<Speaker>> {
    let daemon = ServiceDaemon::new()?;
    let events = daemon.browse(SERVICE_TYPE)?;
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut records = BTreeMap::new();
    while let Ok(event) = events.recv_deadline(deadline) {
        match event {
            ServiceEvent::ServiceResolved(record) => {
                let key = record.get_fullname().to_owned();
                if let Some(found) = speaker(&record) {
                    records.insert(key, found);
                } else {
                    records.remove(&key);
                }
            }
            ServiceEvent::ServiceRemoved(_, key) => {
                records.remove(&key);
            }
            _ => {}
        }
    }
    daemon.shutdown()?;
    Ok(records.into_values().collect())
}

/// Keep the four-second multicast browse off request threads and bound simultaneous work.
pub(crate) async fn nearby() -> axum::response::Response {
    use axum::{Json, http::StatusCode, response::IntoResponse};
    static SCAN: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let Ok(permit) = SCAN.try_acquire() else {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({"error":"discovery_busy"})),
        )
            .into_response();
    };
    match tokio::task::spawn_blocking(move || {
        let _permit = permit;
        browse()
    })
    .await
    {
        Ok(Ok(speakers)) => Json(speakers).into_response(),
        _ => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"error":"discovery_failed"})),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdns_sd::ServiceInfo;

    #[test]
    fn address_changes_keep_the_same_panel_and_unrelated_hosts_are_rejected() -> Result<()> {
        let id = "0123456789abcdef0123456789abcdef";
        let host = format!("{}.local.", hostname(id));
        let record = |host: &str, ip| {
            ServiceInfo::new(
                SERVICE_TYPE,
                "Goodwin Kitchen",
                host,
                ip,
                8787,
                &[("id", id)][..],
            )
            .unwrap()
            .as_resolved_service()
        };
        let first = speaker(&record(&host, "192.168.1.7")).unwrap();
        let moved = speaker(&record(&host, "192.168.1.9")).unwrap();
        assert_eq!(first.id, moved.id);
        assert_eq!(first.panel_url, moved.panel_url);
        assert_ne!(first.addresses, moved.addresses);
        assert_eq!(first.name, "Goodwin Kitchen");
        assert!(speaker(&record("unrelated.local.", "192.168.1.7")).is_none());
        Ok(())
    }

    #[test]
    #[ignore = "requires local multicast sockets"]
    fn discovers_an_advertised_panel() -> Result<()> {
        let id = "2dbcb92058164668b72b5e59939d6a16";
        let daemon = ServiceDaemon::new()?;
        let record = ServiceInfo::new(
            SERVICE_TYPE,
            "Goodwin discovery test",
            &format!("{}.local.", hostname(id)),
            "",
            18787,
            &[("id", id)][..],
        )?
        .enable_addr_auto();
        daemon.register(record)?;
        let found = browse()?;
        daemon.shutdown()?;
        assert!(
            found
                .iter()
                .any(|s| s.id == id && s.panel_url.ends_with(":18787/"))
        );
        Ok(())
    }
}
