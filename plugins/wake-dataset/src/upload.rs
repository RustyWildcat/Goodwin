use std::{
    io::Write,
    path::{Path, PathBuf},
};

#[path = "../../../shared/checksum.rs"]
mod checksum;

use base64::{Engine, engine::general_purpose::STANDARD};
use goodwin_error::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    files,
    store::{Clip, Store},
};

#[derive(Default, Deserialize)]
#[serde(default)]
struct Settings {
    storage_url: String,
    #[cfg(not(target_arch = "wasm32"))]
    storage_token: String,
    auto_upload: bool,
    delete_uploaded: bool,
}

impl Settings {
    fn read(root: &Path) -> Result<Self> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let data = goodwin_plugin::settings::SettingsData::read(root)?;
            let mut public: Self = serde_json::from_value(Value::Object(data.values))?;
            public.storage_token = data
                .secrets
                .get("storage_token")
                .cloned()
                .unwrap_or_default();
            Ok(public)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = root;
            goodwin_plugin::services::guest::read_settings()
        }
    }
}

pub struct Upload {
    root: PathBuf,
    settings: Settings,
    destination: Option<u64>,
    // A manual batch never picks up later recordings or follows a changed URL.
    manual: Option<u64>,
    last: Option<(u64, bool)>,
    pub delay_ms: Option<u64>,
}

impl Upload {
    pub fn open(root: &Path, has_clips: bool) -> Result<Self> {
        let bytes = files::read(&root.join("upload.result"), 0, 9, true)?;
        let last = match bytes.split_last() {
            Some((&ok, tag)) if tag.len() == 8 => {
                Some((u64::from_le_bytes(tag.try_into()?), ok == 1))
            }
            _ => None,
        };
        let mut upload = Self {
            root: root.into(),
            settings: Settings::default(),
            destination: None,
            manual: None,
            last,
            delay_ms: has_clips.then_some(1000),
        };
        upload.refresh()?;
        Ok(upload)
    }

    pub fn refresh(&mut self) -> Result<()> {
        let settings = Settings::read(&self.root)?;
        if settings.storage_url != self.settings.storage_url {
            self.destination = (!settings.storage_url.is_empty()).then(|| {
                let digest = Sha256::digest(settings.storage_url.trim_end_matches('/').as_bytes());
                u64::from_le_bytes(digest[..8].try_into().expect("SHA-256 prefix"))
            });
            self.manual = None;
        }
        self.settings = settings;
        Ok(())
    }

    pub fn reserved_bytes(&self) -> usize {
        // The host's private settings file shares the ESP quota. Leave space for
        // the URL, escaped bearer token, switches and a nine-byte result record.
        if self.destination.is_some() {
            8192
        } else {
            usize::from(self.last.is_some()) * 9
        }
    }

    fn pending(&self, clip: &Clip) -> bool {
        self.destination.is_none()
            || clip.uploaded_to != self.destination
            || self.settings.delete_uploaded
    }

    pub fn status(&self, store: &Store) -> Value {
        json!({
            "configured": self.destination.is_some(),
            "automatic": self.settings.auto_upload,
            "deleteUploaded": self.settings.delete_uploaded,
            "pending": store.clips.values().filter(|clip| self.pending(clip)).count(),
            "manual": self.manual.is_some(),
            "lastOk": self.last.filter(|(tag, _)| Some(*tag) == self.destination).map(|(_, ok)| ok),
        })
    }

    pub fn start(&mut self, store: &Store) -> bool {
        if self.destination.is_none() {
            return false;
        }
        self.manual = store.clips.last_key_value().map(|(&id, _)| id);
        self.delay_ms = Some(10);
        true
    }

    pub fn tick(&mut self, store: &mut Store) -> Result<()> {
        if store.clips.is_empty() {
            self.manual = None;
            self.delay_ms = None;
            return Ok(());
        }
        self.delay_ms = Some(10_000);
        self.refresh()?;
        let Some(tag) = self.destination else {
            return Ok(());
        };
        let cutoff = if self.settings.auto_upload {
            u64::MAX
        } else if let Some(id) = self.manual {
            id
        } else {
            return Ok(());
        };
        let Some(id) = store
            .clips
            .range(..=cutoff)
            .find_map(|(&id, clip)| self.pending(clip).then_some(id))
        else {
            self.manual = None;
            return Ok(());
        };
        let ok = self.send_clip(store, id, tag).is_ok();
        self.delay_ms = Some(if ok { 100 } else { 30_000 });
        if self.last != Some((tag, ok)) {
            self.last = Some((tag, ok));
            let mut record = tag.to_le_bytes().to_vec();
            record.push(u8::from(ok));
            files::write(&self.root.join("upload.result"), &record, true)?;
        }
        // Return a successful tick even on a network failure so the host applies
        // the retry delay. The local recording still represents the pending work.
        Ok(())
    }

    fn send_clip(&mut self, store: &mut Store, id: u64, tag: u64) -> Result<()> {
        let clip = &store.clips[&id];
        let wav = store.wav(clip)?;
        let (name, body) = object(clip, &wav)?;
        let delete = self.settings.delete_uploaded;
        put(&self.settings, &name, body)?;
        // A Linux host can update settings while the request is in flight.
        self.refresh()?;
        if delete && self.destination == Some(tag) && self.settings.delete_uploaded {
            store.remove(id)
        } else {
            store.confirm(id, tag)
        }
    }
}

fn object(clip: &Clip, wav: &[u8]) -> Result<(String, Vec<u8>)> {
    let mut hash = checksum::Sha256Writer::default();
    hash.write_all(&clip.id.to_le_bytes())?;
    serde_json::to_writer(&mut hash, &clip.info)?;
    hash.write_all(wav)?;
    let name = format!("{}.json", hash.finish());
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Object<'a> {
        format_version: u8,
        clip: &'a Clip,
        wav: String,
    }
    Ok((
        name,
        serde_json::to_vec(&Object {
            format_version: 1,
            clip,
            wav: STANDARD.encode(wav),
        })?,
    ))
}

#[cfg(target_arch = "wasm32")]
fn put(settings: &Settings, name: &str, body: Vec<u8>) -> Result<()> {
    use goodwin_plugin::services::{HttpBody, HttpRequest, HttpResponse, Request, guest};
    let request = HttpRequest {
        path: vec![name.into()],
        get: false,
        query: Vec::new(),
        accept: None,
        timeout_ms: 2000,
        body: HttpBody::PutJson {
            base_url: settings.storage_url.clone(),
        },
    };
    let response = guest::call_vec(Request::HttpStart { request }, &body, 2048)?;
    guest::call(Request::HttpClose, &[], &mut [])?;
    let head: HttpResponse = goodwin_plugin::json_codec::from_slice(&response)?;
    confirmed(head.status)
}

#[cfg(not(target_arch = "wasm32"))]
fn put(settings: &Settings, name: &str, body: Vec<u8>) -> Result<()> {
    use reqwest::{Url, blocking::Client, redirect::Policy};
    let mut url = Url::parse(&settings.storage_url)?;
    ensure!(
        matches!(url.scheme(), "https" | "http")
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "Invalid upload directory"
    );
    url.path_segments_mut()
        .map_err(|_| goodwin_error::report!("Invalid upload directory"))?
        .pop_if_empty()
        .push(name);
    let client = Client::builder()
        .tls_backend_preconfigured(crate::http_tls::client_config())
        .timeout(std::time::Duration::from_secs(2))
        .redirect(Policy::none())
        .build()?;
    let mut request = client
        .put(url)
        .header(reqwest::header::CONTENT_TYPE, "application/json");
    if !settings.storage_token.is_empty() {
        request = request.bearer_auth(&settings.storage_token);
    }
    confirmed(request.body(body).send()?.status().as_u16())
}

fn confirmed(status: u16) -> Result<()> {
    ensure!(
        matches!(status, 200 | 201 | 204),
        "Storage did not confirm the PUT ({status})"
    );
    Ok(())
}
