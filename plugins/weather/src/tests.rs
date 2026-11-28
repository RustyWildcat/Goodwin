use std::collections::HashMap;

use super::*;
use axum::{Json, Router, extract::Query, http::StatusCode, routing::get};

#[path = "../../../src/test_support.rs"]
mod test_support;

#[test]
fn an_explicit_city_overrides_the_home_city_for_one_request() {
    let args: Arguments = serde_json::from_value(json!({"city":"  Брест, BY "})).unwrap();
    assert_eq!(args.location("Минск"), Ok("Брест, BY"));
    assert_eq!(Arguments::default().location("Минск"), Ok("Минск"));
    assert_eq!(Arguments::default().location(" "), Err("city_required"));
    assert_eq!(Arguments::default().location("x"), Err("invalid_city"));
}

async fn search(Query(query): Query<HashMap<String, String>>) -> Json<Value> {
    assert_eq!(query["name"], "Минск");
    assert_eq!(query["countryCode"], "BY");
    assert_eq!(query["language"], "ru");
    Json(
        json!({"results":[{"name":"Minsk","admin1":"Minsk","country_code":"BY",
        "latitude":53.9,"longitude":27.57}]}),
    )
}

async fn daily(Query(query): Query<HashMap<String, String>>) -> Json<Value> {
    assert_eq!(query["latitude"], "53.9");
    assert_eq!(query["longitude"], "27.57");
    assert_eq!(query["forecast_days"], "7");
    assert_eq!(query["timezone"], "auto");
    assert_eq!(query["wind_speed_unit"], "ms");
    Json(json!({"timezone":"Europe/Minsk",
        "current":{"time":"2026-01-10T12:15","temperature_2m":-2.0,"weather_code":71},
        "daily":{"time":["2026-01-10","2026-01-11"],"weather_code":[71,3],
        "temperature_2m_min":[-5.0,null],"temperature_2m_max":[-1.0,0.0],"precipitation_probability_max":[70,null]}}))
}

#[tokio::test]
async fn forecast_uses_the_resolved_city_and_preserves_local_dates_and_missing_values() {
    let (url, _server) = test_support::serve(
        Router::new()
            .route("/search", get(search))
            .route("/forecast", get(daily)),
    )
    .await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let result = forecast::fetch(
        &client,
        "Минск, BY",
        &format!("{url}/search"),
        &format!("{url}/forecast"),
    )
    .await
    .unwrap();
    let view = json!(result);
    assert_eq!(view["location"], "Minsk, BY");
    assert_eq!(view["condition"]["ru"], "Небольшой снег");
    assert_eq!(view["days"][1]["date"], "2026-01-11");
    assert_eq!(view["days"][1]["high_c"], 0.0);
    assert!(view["days"][1]["low_c"].is_null());
    assert!(view["days"][1]["precipitation_chance_pct"].is_null());
}

#[tokio::test]
async fn missing_city_upstream_limits_and_incomplete_forecasts_have_distinct_errors() {
    let invalid = || async {
        Json(
            json!({"timezone":"UTC","current":{"time":"2026-01-01T00:00","temperature_2m":1},
        "daily":{"time":["2026-01-01"],"temperature_2m_min":[],"temperature_2m_max":[2],"weather_code":[1],"precipitation_probability_max":[0]}}),
        )
    };
    let app = Router::new()
        .route("/search", get(search))
        .route("/empty", get(|| async { Json(json!({})) }))
        .route("/busy", get(|| async { StatusCode::TOO_MANY_REQUESTS }))
        .route("/invalid", get(invalid));
    let (url, _server) = test_support::serve(app).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    for (geocode, weather, expected) in [
        ("empty", "unused", "city_not_found"),
        ("search", "busy", "rate_limited"),
        ("search", "invalid", "invalid_weather_response"),
    ] {
        let result = forecast::fetch(
            &client,
            "Минск, BY",
            &format!("{url}/{geocode}"),
            &format!("{url}/{weather}"),
        )
        .await;
        assert_eq!(result.err(), Some(expected));
    }
}
