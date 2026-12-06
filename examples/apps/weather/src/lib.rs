//! Weather: forecasts for any place, from Open-Meteo (free, no account or key needed).
//! Weather data by Open-Meteo.com, under CC BY 4.0.

use bragnan_app::{Error, Output, export, http};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub struct Args {
    place: String,
    #[serde(default = "three")]
    days: u8,
}

fn three() -> u8 {
    3
}

#[derive(Deserialize)]
struct Places {
    #[serde(default)]
    results: Vec<Place>,
}

#[derive(Deserialize)]
struct Place {
    name: String,
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    country: Option<String>,
    #[serde(default)]
    admin1: Option<String>,
}

#[derive(Deserialize)]
struct Forecast {
    daily: Daily,
    #[serde(default)]
    timezone: Option<String>,
}

#[derive(Deserialize)]
struct Daily {
    time: Vec<String>,
    temperature_2m_max: Vec<Option<f64>>,
    temperature_2m_min: Vec<Option<f64>>,
    precipitation_probability_max: Vec<Option<f64>>,
    weather_code: Vec<Option<u32>>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Day {
    date: String,
    conditions: &'static str,
    min_c: Option<f64>,
    max_c: Option<f64>,
    rain_chance_percent: Option<f64>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Report {
    place: String,
    timezone: Option<String>,
    days: Vec<Day>,
    source: &'static str,
}

/// WMO weather interpretation codes, as Open-Meteo documents them.
fn conditions(code: Option<u32>) -> &'static str {
    match code {
        Some(0) => "clear sky",
        Some(1) => "mainly clear",
        Some(2) => "partly cloudy",
        Some(3) => "overcast",
        Some(45 | 48) => "fog",
        Some(51 | 53 | 55) => "drizzle",
        Some(56 | 57) => "freezing drizzle",
        Some(61) => "light rain",
        Some(63) => "rain",
        Some(65) => "heavy rain",
        Some(66 | 67) => "freezing rain",
        Some(71 | 73 | 75 | 77) => "snow",
        Some(80..=82) => "rain showers",
        Some(85 | 86) => "snow showers",
        Some(95) => "thunderstorm",
        Some(96 | 99) => "thunderstorm with hail",
        _ => "unknown",
    }
}

fn forecast(args: Args) -> Result<Output, Error> {
    let place = args.place.trim();
    if place.is_empty() || place.chars().count() > 100 {
        return Err(Error::invalid("give a place name (city, town or region)"));
    }
    let days = args.days.clamp(1, 7);
    let found: Places = http::get(format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&format=json",
        http::encode(place)
    ))
    .send()?
    .json()?;
    let Some(p) = found.results.into_iter().next() else {
        return Err(Error::invalid(format!("no place called {place} was found")));
    };
    let f: Forecast = http::get(format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&daily=temperature_2m_max,temperature_2m_min,precipitation_probability_max,weather_code&timezone=auto&forecast_days={days}",
        p.latitude, p.longitude
    ))
    .send()?
    .json()?;
    let label = [Some(p.name.clone()), p.admin1, p.country]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
    let report = Report {
        place: label.clone(),
        timezone: f.timezone,
        days: f
            .daily
            .time
            .iter()
            .enumerate()
            .map(|(i, date)| Day {
                date: date.clone(),
                conditions: conditions(f.daily.weather_code.get(i).copied().flatten()),
                min_c: f.daily.temperature_2m_min.get(i).copied().flatten(),
                max_c: f.daily.temperature_2m_max.get(i).copied().flatten(),
                rain_chance_percent: f.daily.precipitation_probability_max.get(i).copied().flatten(),
            })
            .collect(),
        source: "Open-Meteo.com (CC BY 4.0)",
    };
    Ok(Output::json(report, format!("Forecast for {label}")))
}

export! {
    "forecast" => forecast,
}

#[cfg(test)]
mod tests {
    use bragnan_app::{json, testing};

    use super::*;

    #[test]
    fn geocodes_then_forecasts() {
        testing::mock(|req| {
            let url = req["url"].as_str().unwrap_or_default();
            if url.starts_with("https://geocoding-api.open-meteo.com/v1/search?name=Saint%20Malo") {
                Ok(json!({"status": 200, "headers": [], "body": json!({"results": [
                    {"name": "Saint-Malo", "latitude": 48.65, "longitude": -2.01, "country": "France", "admin1": "Brittany"}
                ]}).to_string()}))
            } else if url.starts_with("https://api.open-meteo.com/v1/forecast?latitude=48.65&longitude=-2.01")
            {
                assert!(url.ends_with("forecast_days=2"));
                Ok(
                    json!({"status": 200, "headers": [], "body": json!({"timezone": "Europe/Paris", "daily": {
                    "time": ["2027-05-01", "2027-05-02"],
                    "temperature_2m_max": [17.2, 15.0], "temperature_2m_min": [9.1, null],
                    "precipitation_probability_max": [10, 80], "weather_code": [2, 63]
                }}).to_string()}),
                )
            } else {
                Err(format!("unexpected {url}"))
            }
        });
        let out = call_tool("forecast", json!({"place": "Saint Malo", "days": 2}));
        assert_eq!(out["summary"], "Forecast for Saint-Malo, Brittany, France");
        assert_eq!(out["content"]["days"][1]["conditions"], "rain");
        assert_eq!(out["content"]["days"][1]["min_c"], json!(null));
        assert_eq!(out["content"]["days"][0]["rain_chance_percent"], 10.0);
    }

    #[test]
    fn unknown_places_and_bad_arguments_are_invalid() {
        testing::mock(|_| Ok(json!({"status": 200, "headers": [], "body": "{}"})));
        let out = call_tool("forecast", json!({"place": "Nowhere"}));
        assert_eq!(out["invalid"], true);
        assert!(out["error"].as_str().unwrap().contains("Nowhere"));
        assert_eq!(call_tool("forecast", json!({}))["invalid"], true);
        assert_eq!(call_tool("forecast", json!({"place": " "}))["invalid"], true);
    }

    #[test]
    fn service_errors_are_failures() {
        testing::mock(|_| Ok(json!({"status": 503, "headers": [], "body": ""})));
        let out = call_tool("forecast", json!({"place": "Lyon"}));
        assert_eq!(out["error"], "the service answered 503");
        assert!(out.get("invalid").is_none());
    }
}
