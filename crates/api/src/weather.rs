//! The weather of a place, for the pages people arrange (ADR-0260), from Open-Meteo.
//!
//! - Only the name typed to find a place, then its coordinates rounded to a kilometre or so, leave this server:
//!   nothing says who asks.
//! - What was read is kept in memory for half an hour, for everyone: a page open all day, or on ten screens, asks
//!   twice an hour. A service that does not answer is not asked again for a minute.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::Policy;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

const TIMEOUT: Duration = Duration::from_secs(8);
const KEPT: Duration = Duration::from_secs(30 * 60);
/// After a failure.
const LATER: Duration = Duration::from_secs(60);
const MOST_PLACES: usize = 500;
const MOST_BYTES: usize = 256 * 1024;
const DAYS: u8 = 6;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ToSchema)]
#[schema(as = WeatherPlace)]
pub struct Place {
    pub name: String,
    /// The region it is in, when it has one.
    #[serde(default, alias = "admin1")]
    pub region: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(alias = "latitude")]
    pub lat: f64,
    #[serde(alias = "longitude")]
    pub lon: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq, ToSchema)]
#[schema(as = WeatherDay)]
pub struct Day {
    /// `2027-07-14`, where the place is.
    pub day: String,
    /// The code of the World Meteorological Organization.
    pub code: Option<u8>,
    /// In degrees Celsius.
    pub low: Option<f64>,
    pub high: Option<f64>,
    /// The chance of rain or snow, in percent.
    pub rain: Option<u8>,
}

#[derive(Debug, Clone, Serialize, PartialEq, ToSchema)]
#[schema(as = Weather)]
pub struct Weather {
    /// Now, in degrees Celsius.
    pub temperature: f64,
    pub feels_like: Option<f64>,
    /// In kilometres an hour.
    pub wind: Option<f64>,
    /// The code of the World Meteorological Organization.
    pub code: Option<u8>,
    /// Whether the sun is up there.
    pub daylight: bool,
    /// Today first.
    pub days: Vec<Day>,
}

#[derive(Deserialize)]
struct Found {
    #[serde(default)]
    results: Vec<Place>,
}

#[derive(Deserialize)]
struct Answer {
    current: Current,
    daily: Daily,
}
#[derive(Deserialize)]
struct Current {
    temperature_2m: f64,
    apparent_temperature: Option<f64>,
    wind_speed_10m: Option<f64>,
    weather_code: Option<u8>,
    #[serde(default)]
    is_day: u8,
}
#[derive(Deserialize)]
struct Daily {
    time: Vec<String>,
    #[serde(default)]
    weather_code: Vec<Option<u8>>,
    #[serde(default)]
    temperature_2m_min: Vec<Option<f64>>,
    #[serde(default)]
    temperature_2m_max: Vec<Option<f64>>,
    #[serde(default)]
    precipitation_probability_max: Vec<Option<u8>>,
}

impl From<Answer> for Weather {
    fn from(a: Answer) -> Self {
        let d = a.daily;
        Self {
            temperature: a.current.temperature_2m,
            feels_like: a.current.apparent_temperature,
            wind: a.current.wind_speed_10m,
            code: a.current.weather_code,
            daylight: a.current.is_day == 1,
            days: d
                .time
                .into_iter()
                .take(DAYS.into())
                .enumerate()
                .map(|(i, day)| Day {
                    day,
                    code: d.weather_code.get(i).copied().flatten(),
                    low: d.temperature_2m_min.get(i).copied().flatten(),
                    high: d.temperature_2m_max.get(i).copied().flatten(),
                    rain: d.precipitation_probability_max.get(i).copied().flatten(),
                })
                .collect(),
        }
    }
}

type Place100 = (i32, i32);

/// What was read, by place. `None`: it did not answer.
#[derive(Default)]
pub struct Reader(Mutex<HashMap<Place100, (Instant, Option<Weather>)>>);

fn unreachable() -> Error {
    Error::new(
        ErrorKind::Unavailable,
        "The weather service did not answer. It is asked again in a minute.",
    )
}

impl Reader {
    pub async fn at(&self, lat: f64, lon: f64) -> Result<Weather, Error> {
        if !(lat.abs() <= 90.0 && lon.abs() <= 180.0) {
            return Err(Error::field("place", "invalid"));
        }
        #[allow(clippy::cast_possible_truncation)] // At most 18000.
        let place = ((lat * 100.0).round() as i32, (lon * 100.0).round() as i32);
        if let Some(kept) = self.kept(place) {
            return kept.ok_or_else(unreachable);
        }
        let url = format!(
            "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,\
             apparent_temperature,is_day,weather_code,wind_speed_10m&daily=weather_code,temperature_2m_max,\
             temperature_2m_min,precipitation_probability_max&timezone=auto&forecast_days={DAYS}",
            f64::from(place.0) / 100.0,
            f64::from(place.1) / 100.0
        );
        let read = ask::<Answer>(&url).await.map(Weather::from);
        let mut all = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if all.len() >= MOST_PLACES {
            all.retain(|_, (at, _)| at.elapsed() < KEPT);
        }
        if all.len() < MOST_PLACES {
            all.insert(place, (Instant::now(), read.clone()));
        }
        read.ok_or_else(unreachable)
    }

    fn kept(&self, place: Place100) -> Option<Option<Weather>> {
        let all = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (at, read) = all.get(&place)?;
        let long = if read.is_some() { KEPT } else { LATER };
        (at.elapsed() < long).then(|| read.clone())
    }
}

/// The places with this name, the best known first.
pub async fn places(name: &str, language: &str) -> Result<Vec<Place>, Error> {
    let name = name.trim();
    if name.chars().count() < 2 {
        return Ok(Vec::new());
    }
    if name.chars().count() > 100 {
        return Err(Error::field("q", "too_long"));
    }
    let query: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("name", name)
        .append_pair("count", "10")
        .append_pair("language", language)
        .append_pair("format", "json")
        .finish();
    ask::<Found>(&format!("https://geocoding-api.open-meteo.com/v1/search?{query}"))
        .await
        .map(|f| f.results)
        .ok_or_else(unreachable)
}

async fn ask<T: DeserializeOwned>(url: &str) -> Option<T> {
    serde_json::from_slice(&body(url).await?).ok()
}

/// What a public service answers, when it does.
pub(crate) async fn body(url: &str) -> Option<Vec<u8>> {
    let url = bragnan_net::validate_url(url).ok()?;
    let client = bragnan_net::client_for(&url, Policy::PublicOnly, TIMEOUT)
        .await
        .ok()?;
    let mut res = client.get(url.clone()).send().await.ok()?;
    if !res.status().is_success() {
        tracing::warn!(
            status = res.status().as_u16(),
            host = url.host_str(),
            "a public service refused"
        );
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.ok()? {
        if body.len() + chunk.len() > MOST_BYTES {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn what_the_service_says_is_read_day_by_day() {
        let said = r#"{"latitude":48.86,"timezone":"Europe/Paris",
            "current":{"time":"2026-12-30T12:00","interval":900,"temperature_2m":4.6,"apparent_temperature":1.2,"is_day":1,
                "weather_code":61,"wind_speed_10m":14.8},
            "daily":{"time":["2026-12-30","2026-12-31"],"weather_code":[61,null],"temperature_2m_max":[6.1,5.0],
                "temperature_2m_min":[1.9,0.4],"precipitation_probability_max":[80,null]}}"#;
        let w = Weather::from(serde_json::from_str::<Answer>(said).unwrap());
        assert_eq!((w.temperature, w.code, w.daylight), (4.6, Some(61), true));
        assert_eq!(w.days.len(), 2);
        assert_eq!(
            (w.days[0].low, w.days[0].high, w.days[0].rain),
            (Some(1.9), Some(6.1), Some(80))
        );
        assert_eq!((w.days[1].code, w.days[1].rain), (None, None));
    }

    #[test]
    fn a_place_nobody_knows_is_no_place() {
        assert!(
            serde_json::from_str::<Found>(r#"{"generationtime_ms":0.5}"#)
                .unwrap()
                .results
                .is_empty()
        );
        let found = r#"{"results":[{"id":1,"name":"Munich","latitude":48.14,"longitude":11.58,"admin1":"Bavaria","country":"Germany"}]}"#;
        let p = &serde_json::from_str::<Found>(found).unwrap().results[0];
        assert_eq!(
            (p.name.as_str(), p.region.as_deref(), p.lat),
            ("Munich", Some("Bavaria"), 48.14)
        );
    }

    #[tokio::test]
    async fn a_service_that_failed_is_left_alone_for_a_while() {
        let reader = Reader::default();
        reader
            .0
            .lock()
            .unwrap()
            .insert((4574, 484), (Instant::now(), None));
        assert_eq!(
            reader.at(45.74, 4.84).await.unwrap_err().kind,
            ErrorKind::Unavailable
        );
        assert!(reader.at(f64::NAN, 0.0).await.is_err() && reader.at(91.0, 0.0).await.is_err());
    }
}
