mod forecast;
#[path = "../../../shared/http_tls.rs"]
mod http_tls;
#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

use forecast::Forecast;
use goodwin_plugin::{
    HttpRequest, HttpResponse, Plugin, ToolCall, error::Result, settings::read_settings,
};
use serde::Deserialize;
use serde_json::{Value, json};

type Outcome<T> = std::result::Result<T, &'static str>;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Arguments {
    city: Option<String>,
}

impl Arguments {
    fn location<'a>(&'a self, home: &'a str) -> Outcome<&'a str> {
        let city = self.city.as_deref().unwrap_or(home).trim();
        if city.is_empty() {
            return Err("city_required");
        }
        if !(2..=120).contains(&city.chars().count()) || city.chars().any(char::is_control) {
            return Err("invalid_city");
        }
        Ok(city)
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Settings {
    city: String,
}

struct Weather {
    client: reqwest::Client,
    runtime: tokio::runtime::Runtime,
    cached: Option<(String, Instant, Forecast)>,
}

impl Weather {
    fn lookup(&mut self, args: Arguments) -> Outcome<Value> {
        let settings: Settings = read_settings().map_err(|_| "settings_unavailable")?;
        let city = args.location(&settings.city)?;
        if let Some((key, fetched, forecast)) = &self.cached
            && key == city
            && fetched.elapsed() < Duration::from_secs(600)
        {
            return Ok(json!(forecast));
        }
        // Both upstream calls share the host's three-second plugin RPC budget.
        let forecast = self.runtime.block_on(async {
            tokio::time::timeout(
                Duration::from_millis(2500),
                forecast::fetch(
                    &self.client,
                    city,
                    "https://geocoding-api.open-meteo.com/v1/search",
                    "https://api.open-meteo.com/v1/forecast",
                ),
            )
            .await
            .map_err(|_| "weather_unavailable")?
        })?;
        let value = json!(forecast);
        self.cached = Some((city.to_owned(), Instant::now(), forecast));
        Ok(value)
    }
}

impl Plugin for Weather {
    fn registration(&self) -> Value {
        json!({
            "apiVersion": 1,
            "pages": [{"id":"main","path":"","navigation":true,"title":{"en":"Weather","ru":"Погода"}}],
            "routes": [{"method":"GET","path":"/forecast"}],
            "tools": [{
                "name":"forecast",
                "description":"Get current weather and the next seven days including today, in local time. Omit city to use the home city. If city_required is returned, ask which city. Use the resolved location and the dates in the result.",
                "parameters":{"type":"object","properties":{"city":{"type":"string","description":"City in dictionary form, optionally followed by a comma and two-letter country code, e.g. Минск, BY."}},"required":[],"additionalProperties":false}
            }]
        })
    }

    fn tool(&mut self, call: ToolCall) -> Result<Value> {
        if call.name != "forecast" {
            return Ok(json!({"error":"unknown_tool"}));
        }
        let Ok(args) = serde_json::from_value(call.arguments) else {
            return Ok(json!({"error":"invalid_arguments"}));
        };
        Ok(self
            .lookup(args)
            .unwrap_or_else(|error| json!({"error":error})))
    }

    fn http(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        if request.method != "GET" || request.path != "/forecast" {
            return Ok(HttpResponse::json(404, json!({"error":"not_found"})));
        }
        Ok(match self.lookup(Arguments::default()) {
            Ok(data) => HttpResponse::json(200, data),
            Err(error) => {
                let status = match error {
                    "city_required" | "invalid_city" => 400,
                    "city_not_found" => 404,
                    "rate_limited" => 429,
                    _ => 503,
                };
                HttpResponse::json(status, json!({"error":error}))
            }
        })
    }
}

fn main() -> Result<()> {
    let mut builder = reqwest::Client::builder()
        .tls_backend_preconfigured(http_tls::client_config())
        .redirect(reqwest::redirect::Policy::none());
    if let Ok(proxy) = std::env::var("GOODWIN_PLUGIN_PROXY") {
        builder = builder.proxy(reqwest::Proxy::all(proxy)?);
    }
    goodwin_plugin::run(Weather {
        client: builder.build()?,
        runtime: tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?,
        cached: None,
    })
}
