#[cfg(target_arch = "wasm32")]
mod guest {
    use goodwin_error::Result;
    use goodwin_plugin::{HttpRequest, HttpResponse, Plugin, services::guest};
    use serde_json::{Value, json};

    #[derive(Default)]
    struct SmartDns;

    impl Plugin for SmartDns {
        fn registration(&self) -> Value {
            json!({"apiVersion": 1, "routes": [{"method": "POST", "path": "/check"}]})
        }

        fn http(&mut self, request: HttpRequest) -> Result<HttpResponse> {
            if request.method != "POST" || request.path != "/check" {
                return Ok(HttpResponse::json(404, json!({"error": "not_found"})));
            }
            let Some(hostname) = request.body.get("hostname").and_then(Value::as_str) else {
                return Ok(HttpResponse::json(
                    400,
                    json!({"error": "invalid_hostname"}),
                ));
            };
            if !valid_hostname(hostname) {
                return Ok(HttpResponse::json(
                    400,
                    json!({"error": "invalid_hostname"}),
                ));
            }
            Ok(match guest::smart_dns_lookup(hostname) {
                Ok(addresses) => HttpResponse::json(200, json!({"addresses": addresses})),
                Err(_) => HttpResponse::json(502, json!({"error": "dns_lookup_failed"})),
            })
        }
    }

    fn valid_hostname(hostname: &str) -> bool {
        hostname.len() <= 254
            && hostname
                .strip_suffix('.')
                .unwrap_or(hostname)
                .split('.')
                .all(|label| {
                    (1..=63).contains(&label.len())
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                })
    }

    fn open() -> Result<SmartDns> {
        Ok(SmartDns)
    }

    goodwin_plugin::wasm_plugin!(SmartDns, open);
}

fn main() {}
