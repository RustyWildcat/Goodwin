use serde::{Deserialize, Serialize};

#[cfg(target_arch = "wasm32")]
pub mod guest;

#[derive(Deserialize, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case", try_from = "RequestWire")]
pub enum Request {
    Settings,
    SocketOpen {
        query: Vec<(String, String)>,
    },
    SocketSend {
        handle: u64,
    },
    SocketRead {
        handle: u64,
        timeout_ms: u64,
    },
    SocketClose {
        handle: u64,
    },
    HttpStart {
        request: HttpRequest,
    },
    HttpRead {
        length: usize,
    },
    HttpClose,
    Chat,
    Speech,
    StorageLimit,
    List {
        path: String,
    },
    Read {
        path: String,
        offset: u64,
        length: usize,
        #[serde(default)]
        optional: bool,
    },
    Write {
        path: String,
        replace: bool,
    },
    Rename {
        from: String,
        to: String,
    },
    Remove {
        path: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Operation {
    Settings,
    SocketOpen,
    SocketSend,
    SocketRead,
    SocketClose,
    HttpStart,
    HttpRead,
    HttpClose,
    Chat,
    Speech,
    StorageLimit,
    List,
    Read,
    Write,
    Rename,
    Remove,
}

#[derive(Deserialize)]
struct RequestWire {
    operation: Operation,
    query: Option<Vec<(String, String)>>,
    handle: Option<u64>,
    timeout_ms: Option<u64>,
    request: Option<HttpRequest>,
    length: Option<usize>,
    path: Option<String>,
    offset: Option<u64>,
    #[serde(default)]
    optional: bool,
    replace: Option<bool>,
    from: Option<String>,
    to: Option<String>,
}

impl TryFrom<RequestWire> for Request {
    type Error = &'static str;

    fn try_from(wire: RequestWire) -> Result<Self, Self::Error> {
        Ok(match wire.operation {
            Operation::SocketOpen => Self::SocketOpen {
                query: wire.query.unwrap_or_default(),
            },
            Operation::SocketSend => Self::SocketSend {
                handle: wire.handle.ok_or("Missing socket handle")?,
            },
            Operation::SocketRead => Self::SocketRead {
                handle: wire.handle.ok_or("Missing socket handle")?,
                timeout_ms: wire.timeout_ms.ok_or("Missing socket timeout")?,
            },
            Operation::SocketClose => Self::SocketClose {
                handle: wire.handle.ok_or("Missing socket handle")?,
            },
            Operation::Settings => Self::Settings,
            Operation::HttpStart => Self::HttpStart {
                request: wire.request.ok_or("Missing HTTP request")?,
            },
            Operation::HttpRead => Self::HttpRead {
                length: wire.length.ok_or("Missing HTTP read length")?,
            },
            Operation::HttpClose => Self::HttpClose,
            Operation::Chat => Self::Chat,
            Operation::Speech => Self::Speech,
            Operation::StorageLimit => Self::StorageLimit,
            Operation::List => Self::List {
                path: wire.path.ok_or("Missing storage path")?,
            },
            Operation::Read => Self::Read {
                path: wire.path.ok_or("Missing storage path")?,
                offset: wire.offset.ok_or("Missing storage offset")?,
                length: wire.length.ok_or("Missing storage read length")?,
                optional: wire.optional,
            },
            Operation::Write => Self::Write {
                path: wire.path.ok_or("Missing storage path")?,
                replace: wire.replace.ok_or("Missing storage replace flag")?,
            },
            Operation::Rename => Self::Rename {
                from: wire.from.ok_or("Missing source path")?,
                to: wire.to.ok_or("Missing destination path")?,
            },
            Operation::Remove => Self::Remove {
                path: wire.path.ok_or("Missing storage path")?,
            },
        })
    }
}

#[derive(Deserialize, Serialize)]
pub struct HttpRequest {
    pub path: Vec<String>,
    pub get: bool,
    pub query: Vec<(String, String)>,
    pub accept: Option<String>,
    pub timeout_ms: u64,
    pub body: HttpBody,
}

#[derive(Deserialize, Serialize)]
pub enum HttpBody {
    Empty,
    Json,
    Wave {
        fields: Vec<(String, String)>,
    },
    /// Replace a JSON object at the configured destination. The host checks
    /// the snapshot so a concurrent settings edit cannot redirect a receipt.
    PutJson {
        base_url: String,
    },
}

impl HttpRequest {
    pub fn valid_endpoint(&self, base: &str) -> bool {
        if let HttpBody::PutJson { base_url } = &self.body {
            return !self.get
                && base_url == base
                && self.query.is_empty()
                && matches!(self.path.as_slice(), [name] if name.strip_suffix(".json").is_some_and(|stem|
                    (1..=64).contains(&stem.len()) && stem.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')));
        }
        (1..=8).contains(&self.path.len())
            && self.path.iter().all(|part| {
                !part.is_empty()
                    && part.len() <= 64
                    && part
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
            })
    }
}

#[derive(Deserialize, Serialize)]
pub struct HttpResponse {
    pub status: u16,
    pub content_type: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json_codec;

    #[test]
    fn put_objects_use_one_filename_and_the_configured_directory() {
        let mut request = HttpRequest {
            path: vec!["clip.json".into()],
            get: false,
            query: Vec::new(),
            accept: None,
            timeout_ms: 1000,
            body: HttpBody::PutJson {
                base_url: "https://store/clips".into(),
            },
        };
        assert!(request.valid_endpoint("https://store/clips"));
        assert!(!request.valid_endpoint("https://other/clips"));
        for name in [
            "../clip.json",
            "sub/clip.json",
            ".json",
            "clip.json?new",
            "file.wav",
        ] {
            request.path = vec![name.into()];
            assert!(!request.valid_endpoint("https://store/clips"));
        }
    }

    #[test]
    fn storage_limit_is_an_additive_storage_request() {
        let wire = br#"{"operation":"storage_limit"}"#;
        assert!(matches!(
            json_codec::from_slice(wire).unwrap(),
            Request::StorageLimit
        ));
        assert_eq!(json_codec::to_vec(&Request::StorageLimit).unwrap(), wire);
    }

    #[test]
    fn reads_the_existing_storage_wire_format_with_operation_last() {
        let wire = br#"{"length":85,"offset":18446744073709551615,"path":"state.json","operation":"read"}"#;
        let request: Request = json_codec::from_slice(wire).unwrap();
        assert!(matches!(
            &request,
            Request::Read { path, offset: u64::MAX, length: 85, optional: false }
                if path == "state.json"
        ));
        assert!(matches!(
            json_codec::from_slice::<Request>(&json_codec::to_vec(&request).unwrap()).unwrap(),
            Request::Read { .. }
        ));
    }

    #[test]
    fn reads_existing_http_requests_with_externally_tagged_bodies() {
        let wire = br#"{"operation":"http_start","request":{"path":["audio","transcriptions"],"get":false,"query":[],"accept":null,"timeout_ms":2000,"body":{"Wave":{"fields":[["model","speech"]]}}}}"#;
        let Request::HttpStart { request } = json_codec::from_slice(wire).unwrap() else {
            panic!("expected HTTP request");
        };
        assert!(matches!(request.body, HttpBody::Wave { fields } if fields[0].0 == "model"));
    }
}
