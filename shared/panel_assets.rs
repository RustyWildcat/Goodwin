pub(crate) const INDEX: (&str, &[u8]) = (
    "text/html; charset=utf-8",
    include_bytes!("../web/dist/index.html.gz"),
);

pub(crate) const ASSET_CACHE_CONTROL: &str = "public, max-age=0, must-revalidate";

pub(crate) struct Asset {
    pub path: &'static str,
    pub mime: &'static str,
    pub gzip: &'static [u8],
    pub etag: &'static str,
}

impl Asset {
    pub fn cached(&self, if_none_match: Option<&str>) -> bool {
        if_none_match.is_some_and(|header| {
            header
                .split(',')
                .map(str::trim)
                .any(|tag| tag == "*" || tag.strip_prefix("W/").unwrap_or(tag) == self.etag)
        })
    }
}

macro_rules! embedded_asset {
    ($name:literal, $mime:literal) => {
        Asset {
            path: concat!("/", $name),
            mime: $mime,
            gzip: include_bytes!(concat!("../web/dist/", $name, ".gz")),
            etag: include_str!(concat!("../web/dist/", $name, ".etag")),
        }
    };
}

pub(crate) const ASSETS: &[Asset] = &[
    embedded_asset!("panel.js", "text/javascript; charset=utf-8"),
    embedded_asset!("openrouter-models.js", "text/javascript; charset=utf-8"),
    embedded_asset!("plugin-runtime-v1.js", "text/javascript; charset=utf-8"),
    embedded_asset!("panel.css", "text/css; charset=utf-8"),
    embedded_asset!("panel-licenses.md", "text/plain; charset=utf-8"),
];
