use esp_idf_svc::{
    handle::RawHandle, http::Method, sys::esp_http_client_is_complete_data_received,
};
use goodwin_error::{Context, Result, ensure};
use std::time::{Duration, Instant};
use url::Url;

use super::http_client;

const REQUEST_BUFFER: usize = 4096;

pub(crate) fn get(url: &str, limit: usize) -> Result<Vec<u8>> {
    let mut url = Url::parse(url)?;
    let deadline = Instant::now() + Duration::from_secs(90);
    for _ in 0..6 {
        let fixture = cfg!(feature = "esp-emulator")
            && url.scheme() == "http"
            && url.host_str() == Some("192.168.4.1")
            && url.port() == Some(8765);
        let github = url.scheme() == "https"
            && url.port().is_none()
            && matches!(
                url.host_str(),
                Some(
                    "api.github.com"
                        | "github.com"
                        | "release-assets.githubusercontent.com"
                        | "objects.githubusercontent.com"
                )
            );
        ensure!(
            (fixture || github) && url.username().is_empty() && url.password().is_none(),
            "Invalid release download address"
        );
        // ESP-IDF writes the full request line, including GitHub's signed query, at once.
        ensure!(
            url.as_str().len() <= REQUEST_BUFFER - 16,
            "Release download URL is too long"
        );
        let mut connection = http_client::open(Duration::from_secs(12), Some(REQUEST_BUFFER))?;
        connection
            .initiate_request(Method::Get, url.as_str(), &[("User-Agent", "Goodwin")])
            .with_context(|| {
                format!(
                    "Open release download at {}",
                    url.host_str().unwrap_or_default()
                )
            })?;
        connection
            .initiate_response()
            .context("Read release download headers")?;
        let status = connection.status();
        if (300..400).contains(&status) {
            let next = connection
                .header("Location")
                .context("Missing release redirect")?;
            url = url.join(next)?;
            ensure!(Instant::now() < deadline, "Release download timed out");
            continue;
        }
        ensure!((200..300).contains(&status), "Release HTTP {status}");
        let length = connection
            .header("Content-Length")
            .and_then(|value| value.parse::<usize>().ok());
        ensure!(
            length.is_none_or(|length| length <= limit),
            "Release download is too large"
        );
        let mut body = Vec::new();
        body.try_reserve_exact(length.unwrap_or(0))?;
        let mut buffer = [0; 2048];
        loop {
            ensure!(Instant::now() < deadline, "Release download timed out");
            let count = connection
                .read(&mut buffer)
                .context("Read release download content")?;
            if count == 0 {
                break;
            }
            ensure!(body.len() + count <= limit, "Release download is too large");
            body.try_reserve(count)?;
            body.extend_from_slice(&buffer[..count]);
        }
        // SAFETY: The connection and its client stay alive throughout the transfer.
        ensure!(
            unsafe { esp_http_client_is_complete_data_received(connection.handle()) },
            "Incomplete release download"
        );
        return Ok(body);
    }
    goodwin_error::bail!("Too many release redirects")
}
