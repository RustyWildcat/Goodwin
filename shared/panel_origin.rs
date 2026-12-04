pub(crate) fn same_origin(
    origin: Option<&str>,
    host: Option<&str>,
    fetch_site: Option<&str>,
) -> bool {
    fetch_site != Some("cross-site")
        && origin.is_none_or(|origin| {
            host.is_some()
                && origin
                    .strip_prefix("http://")
                    .or_else(|| origin.strip_prefix("https://"))
                    == host
        })
}

pub(crate) const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; font-src 'self' data:; img-src 'self' data:; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";
