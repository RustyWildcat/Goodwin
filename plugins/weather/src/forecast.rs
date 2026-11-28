use reqwest::{Client, RequestBuilder};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::Outcome;

#[derive(Deserialize)]
struct Matches {
    #[serde(default)]
    results: Vec<Place>,
}

#[derive(Deserialize)]
struct Place {
    name: String,
    admin1: Option<String>,
    country_code: Option<String>,
    latitude: f64,
    longitude: f64,
}

#[derive(Deserialize)]
struct Response {
    timezone: String,
    current: Current,
    daily: Daily,
}

#[derive(Deserialize, Serialize)]
struct Current {
    time: String,
    temperature_2m: f64,
    apparent_temperature: Option<f64>,
    wind_speed_10m: Option<f64>,
    weather_code: Option<u8>,
}

#[derive(Deserialize)]
struct Daily {
    time: Vec<String>,
    weather_code: Vec<Option<u8>>,
    temperature_2m_min: Vec<Option<f64>>,
    temperature_2m_max: Vec<Option<f64>>,
    precipitation_probability_max: Vec<Option<u8>>,
}

#[derive(Serialize)]
struct Day {
    date: String,
    low_c: Option<f64>,
    high_c: Option<f64>,
    precipitation_chance_pct: Option<u8>,
    condition: Option<Condition>,
}

#[derive(Serialize)]
pub(crate) struct Forecast {
    location: String,
    timezone: String,
    source: &'static str,
    units: &'static str,
    current: Current,
    condition: Option<Condition>,
    days: Vec<Day>,
}

#[derive(Serialize)]
struct Condition {
    en: &'static str,
    ru: &'static str,
}

fn condition(code: Option<u8>) -> Option<Condition> {
    let (en, ru) = match code? {
        0 => ("Clear", "Ясно"),
        1 => ("Mostly clear", "Преимущественно ясно"),
        2 => ("Partly cloudy", "Переменная облачность"),
        3 => ("Overcast", "Пасмурно"),
        45 | 48 => ("Fog", "Туман"),
        51 | 53 | 55 => ("Drizzle", "Морось"),
        56 | 57 => ("Freezing drizzle", "Переохлаждённая морось"),
        61 => ("Light rain", "Небольшой дождь"),
        63 => ("Rain", "Дождь"),
        65 => ("Heavy rain", "Сильный дождь"),
        66 | 67 => ("Freezing rain", "Ледяной дождь"),
        71 => ("Light snow", "Небольшой снег"),
        73 => ("Snow", "Снег"),
        75 => ("Heavy snow", "Сильный снег"),
        77 => ("Snow grains", "Снежные зёрна"),
        80..=82 => ("Rain showers", "Ливневый дождь"),
        85 | 86 => ("Snow showers", "Снег зарядами"),
        95 => ("Thunderstorm", "Гроза"),
        96 | 99 => ("Thunderstorm with hail", "Гроза с градом"),
        _ => return None,
    };
    Some(Condition { en, ru })
}

impl Daily {
    fn days(self) -> Outcome<Vec<Day>> {
        let count = self.time.len();
        if !(1..=7).contains(&count)
            || [
                self.weather_code.len(),
                self.temperature_2m_min.len(),
                self.temperature_2m_max.len(),
                self.precipitation_probability_max.len(),
            ]
            .into_iter()
            .any(|len| len != count)
        {
            return Err("invalid_weather_response");
        }
        Ok(self
            .time
            .into_iter()
            .enumerate()
            .map(|(i, date)| Day {
                date,
                low_c: self.temperature_2m_min[i],
                high_c: self.temperature_2m_max[i],
                precipitation_chance_pct: self.precipitation_probability_max[i],
                condition: condition(self.weather_code[i]),
            })
            .collect())
    }
}

async fn read<T: DeserializeOwned>(request: RequestBuilder) -> Outcome<T> {
    let mut response = request.send().await.map_err(|_| "weather_unavailable")?;
    if response.status().as_u16() == 429 {
        return Err("rate_limited");
    }
    if !response.status().is_success() {
        return Err("weather_unavailable");
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "weather_unavailable")? {
        if chunk.len() > 32 * 1024 - data.len() {
            return Err("invalid_weather_response");
        }
        data.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&data).map_err(|_| "invalid_weather_response")
}

pub(crate) async fn fetch(
    client: &Client,
    city: &str,
    search: &str,
    forecast: &str,
) -> Outcome<Forecast> {
    let (name, country) = match city.split_once(',') {
        Some((name, country)) => {
            let country = country.trim();
            if name.trim().chars().count() < 2
                || country.len() != 2
                || !country.bytes().all(|b| b.is_ascii_alphabetic())
            {
                return Err("invalid_city");
            }
            (name.trim(), Some(country.to_ascii_uppercase()))
        }
        None => (city, None),
    };
    let language = if name.chars().any(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё')) {
        "ru"
    } else {
        "en"
    };
    let mut request =
        client
            .get(search)
            .query(&[("name", name), ("count", "1"), ("language", language)]);
    if let Some(country) = country.as_deref() {
        request = request.query(&[("countryCode", country)]);
    }
    let matches: Matches = read(request).await?;
    let place = matches.results.into_iter().next().ok_or("city_not_found")?;
    if country.is_some() && country != place.country_code {
        return Err("city_not_found");
    }
    let response: Response = read(client.get(forecast).query(&[
        ("latitude", place.latitude.to_string().as_str()),
        ("longitude", place.longitude.to_string().as_str()),
        ("timezone", "auto"),
        ("forecast_days", "7"),
        ("wind_speed_unit", "ms"),
        (
            "current",
            "temperature_2m,apparent_temperature,weather_code,wind_speed_10m",
        ),
        (
            "daily",
            "temperature_2m_min,temperature_2m_max,weather_code,precipitation_probability_max",
        ),
    ]))
    .await?;
    let mut location = vec![place.name];
    if let Some(region) = place.admin1
        && region != location[0]
    {
        location.push(region);
    }
    location.extend(place.country_code);
    Ok(Forecast {
        location: location.join(", "),
        timezone: response.timezone,
        source: "Open-Meteo",
        units: "°C, m/s, %",
        condition: condition(response.current.weather_code),
        current: response.current,
        days: response.daily.days()?,
    })
}
