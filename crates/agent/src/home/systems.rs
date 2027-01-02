//! The systems of a home besides Home Assistant (ADR-0311): each says its devices in its own way, and takes its own orders.
//!
//! - A system is read with a few requests that change nothing. What comes back is made into the same devices, each with the
//!   orders it takes now.
//! - What is asked of a device is always one of these orders, never an address that a caller wrote: a device that does not take
//!   it is not asked.
//! - What opens a way in and says so in a manner that is not sure (a relay on a door, a lock whose states mean nothing certain)
//!   is shown, and not commanded.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bragnan_apis::Setup;
use bragnan_apis::store::Connection;
use bragnan_core::error::Error;
use futures_util::future::join_all;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Action, Device, Kind, MOST_BYTES};
use crate::live::Live;

use super::{homey, hubitat, jeedom, openhab};

/// What is asked seldom (the rooms, the scenes), and the orders a device takes, are kept this long.
const KEPT: Duration = Duration::from_secs(600);
/// Systems that are remembered.
const MOST_KEPT: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    HomeAssistant,
    OpenHab,
    Jeedom,
    Homey,
    Hubitat,
}

impl System {
    pub const ALL: [Self; 5] = [
        Self::HomeAssistant,
        Self::OpenHab,
        Self::Jeedom,
        Self::Homey,
        Self::Hubitat,
    ];

    /// The ready-made API it is (`crates/apis/services.json`).
    pub fn service(self) -> &'static str {
        match self {
            Self::HomeAssistant => "homeassistant",
            Self::OpenHab => "openhab",
            Self::Jeedom => "jeedom",
            Self::Homey => "homey",
            Self::Hubitat => "hubitat",
        }
    }

    pub fn of(c: &Connection) -> Option<Self> {
        let Some(Setup::Service { service, .. }) = c.setup.as_ref().map(|s| &s.0) else {
            return None;
        };
        Self::ALL.into_iter().find(|s| s.service() == service)
    }

    /// Whether a call to it says by itself what it opens. Of the others nobody can tell a lamp from a lock in the call: they are
    /// commanded by their devices only, never by an address that the assistant writes.
    pub fn says_what_it_opens(self) -> bool {
        self == Self::HomeAssistant
    }

    fn asks(self) -> Vec<Ask> {
        match self {
            Self::HomeAssistant => Vec::new(),
            Self::OpenHab => openhab::asks(),
            Self::Jeedom => jeedom::asks(),
            Self::Homey => homey::asks(),
            Self::Hubitat => hubitat::asks(),
        }
    }

    /// The devices, from what it answered to each of `asks`.
    fn known(self, answers: &[Value]) -> Vec<Known> {
        let mut all = match self {
            Self::HomeAssistant => Vec::new(),
            Self::OpenHab => openhab::known(answers),
            Self::Jeedom => jeedom::known(answers),
            Self::Homey => homey::known(answers),
            Self::Hubitat => hubitat::known(answers),
        };
        for one in &mut all {
            one.settle();
        }
        all
    }
}

/// A request that changes nothing.
pub(super) struct Ask {
    pub told: Value,
    /// Its answer seldom changes: it is kept.
    pub seldom: bool,
    /// The devices are shown without it: a key that may not read it, or an older version.
    pub spare: bool,
}

impl Ask {
    pub fn get(path: &str, query: Value) -> Self {
        Self {
            told: json!({ "method": "GET", "path": path, "query": query }),
            seldom: false,
            spare: false,
        }
    }

    pub fn seldom(mut self) -> Self {
        self.seldom = true;
        self.spare = true;
        self
    }
}

/// Where the value of an order goes, in its address or in its body.
pub(super) const VALUE: &str = "{value}";

/// What a value is for the system.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Takes {
    /// Ours go from 0 to 100; its own from `none` to `all`, which is the smaller one where 0 is open.
    Percent {
        none: f64,
        all: f64,
    },
    Degrees {
        least: f64,
        most: f64,
    },
}

/// One thing that a device can be asked.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Order {
    method: &'static str,
    path: String,
    body: Option<Value>,
    takes: Option<Takes>,
}

impl Order {
    pub fn new(method: &'static str, path: String, body: Option<Value>) -> Self {
        Self {
            method,
            path,
            body,
            takes: None,
        }
    }

    pub fn takes(mut self, takes: Takes) -> Self {
        self.takes = Some(takes);
        self
    }

    /// The call, with its value.
    pub fn told(&self, value: Option<f64>) -> Result<Value, Error> {
        let Some(takes) = self.takes else {
            return Ok(json!({ "method": self.method, "path": self.path, "body": self.body }));
        };
        let value = value.ok_or_else(|| Error::field("value", "required"))?;
        let (within, sent) = match takes {
            Takes::Percent { none, all } => (0.0..=100.0, none + (all - none) * value / 100.0),
            Takes::Degrees { least, most } => (least..=most, value),
        };
        if !within.contains(&value) {
            return Err(Error::field("value", "invalid"));
        }
        // A share of 0 to 1 keeps its hundredths.
        let sent = (sent * 100.0).round() / 100.0;
        let written = if sent.fract() == 0.0 {
            format!("{sent:.0}")
        } else {
            sent.to_string()
        };
        let body = self.body.as_ref().map(|body| match body {
            // The body is the order itself, as text.
            Value::String(text) => json!(text.replace(VALUE, &written)),
            body => with_value(body, &written),
        });
        Ok(json!({ "method": self.method, "path": self.path.replace(VALUE, &written), "body": body }))
    }

    /// What was asked, for Activity: where everything goes to one address, its body says it.
    pub fn shown(&self) -> String {
        match self.body.as_ref().and_then(|b| b["method"].as_str()) {
            Some(method) => {
                let id = &self.body.as_ref().map(|b| b["params"]["id"].clone());
                format!("{method} {}", id.clone().unwrap_or_default())
            }
            None => self.path.clone(),
        }
    }
}

/// `body`, its value written as a number.
fn with_value(body: &Value, written: &str) -> Value {
    match body {
        Value::String(text) if text == VALUE => {
            serde_json::from_str(written).unwrap_or_else(|_| json!(written))
        }
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| (k.clone(), with_value(v, written)))
            .collect(),
        Value::Array(all) => all.iter().map(|v| with_value(v, written)).collect(),
        other => other.clone(),
    }
}

/// A device, with what it can be asked.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Known {
    pub device: Device,
    pub orders: Vec<(Action, Order)>,
}

impl Known {
    pub fn new(id: impl Into<String>, kind: Kind, name: &str) -> Self {
        let id = id.into();
        let name = cut(name);
        Self {
            device: Device {
                name: if name.is_empty() { id.clone() } else { name },
                id,
                kind,
                room: None,
                own_name: None,
                own_room: None,
                hidden: false,
                state: "unknown".into(),
                unit: None,
                class: None,
                level: None,
                current: None,
                target: None,
                least: None,
                most: None,
                step: None,
                playing: None,
                code: false,
                can: Vec::new(),
            },
            orders: Vec::new(),
        }
    }

    pub fn may(&mut self, action: Action, order: Order) {
        self.orders.push((action, order));
    }

    /// Something that is measured: `21.5`, in its unit.
    pub fn sensor(
        id: impl Into<String>,
        name: &str,
        value: &Value,
        unit: Option<&str>,
        class: Option<&str>,
    ) -> Self {
        let mut one = Self::new(id, Kind::Sensor, name);
        one.device.state = match number(value) {
            Some(n) => ((n * 100.0).round() / 100.0).to_string(),
            None => match value.as_str().map(cut).filter(|s| !s.is_empty()) {
                Some(words) => words,
                None => "unknown".into(),
            },
        };
        one.device.unit = unit.map(cut).filter(|u| !u.is_empty());
        one.device.class = class.map(str::to_owned);
        one
    }

    /// Something that is, or is not: a door that is open, a movement.
    pub fn sign(id: impl Into<String>, name: &str, on: Option<bool>, class: Option<&str>) -> Self {
        let mut one = Self::new(id, Kind::BinarySensor, name);
        one.device.state = match on {
            Some(true) => "on",
            Some(false) => "off",
            None => "unknown",
        }
        .into();
        one.device.class = class.map(str::to_owned);
        one
    }

    /// Between what it is set, as its system says or as a house is heated: a system that checks nothing is not sent 200 degrees.
    pub fn heats(
        &mut self,
        unit: Option<&str>,
        least: Option<f64>,
        most: Option<f64>,
        step: Option<f64>,
    ) -> Takes {
        let d = &mut self.device;
        // Nobody heats to 45 °C: a figure above it is in degrees Fahrenheit, where the system does not say.
        let warm = |n: Option<f64>| n.is_some_and(|n| n > 45.0);
        let fahrenheit = match unit {
            Some(unit) => unit.contains('F'),
            None => warm(d.target) || warm(d.current),
        };
        let (low, high) = if fahrenheit { (40.0, 95.0) } else { (4.0, 35.0) };
        let (least, most) = match (least, most) {
            (Some(a), Some(b)) if a < b => (a, b),
            _ => (low, high),
        };
        d.least = Some(least);
        d.most = Some(most);
        d.step = step
            .filter(|s| *s > 0.0)
            .or(Some(if fahrenheit { 1.0 } else { 0.5 }));
        d.unit = unit.map(cut).or_else(|| fahrenheit.then(|| "°F".into()));
        Takes::Degrees { least, most }
    }

    /// What can be asked of it now, from its orders.
    fn settle(&mut self) {
        if self.device.state == "unavailable" {
            self.orders.clear();
        }
        self.device.can = self.orders.iter().map(|(a, _)| *a).collect();
    }
}

pub(super) fn cut(s: &str) -> String {
    s.trim().chars().filter(|c| !c.is_control()).take(200).collect()
}

/// A number, also when it is written as a text.
pub(super) fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.trim().parse().ok())
        .filter(|n: &f64| n.is_finite())
}

/// Yes or no, in any of the ways these systems write it.
pub(super) fn yes(value: &Value) -> Option<bool> {
    value.as_bool().or_else(|| number(value).map(|n| n > 0.0))
}

/// What can be a part of an address as it is: an id that a system gave is never trusted to be one.
pub(super) fn plain_id(id: &str) -> bool {
    (1..=120).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `on` or `off`.
pub(super) fn on_off(on: bool) -> String {
    if on { "on" } else { "off" }.into()
}

type Kept<T> = LazyLock<Mutex<HashMap<(Uuid, usize), (Instant, Arc<T>)>>>;
static ANSWERS: Kept<Value> = LazyLock::new(Mutex::default);
static ORDERS: Kept<HashMap<String, Vec<(Action, Order)>>> = LazyLock::new(Mutex::default);

fn kept<T>(all: &Kept<T>, key: (Uuid, usize)) -> Option<Arc<T>> {
    let all = all.lock().unwrap_or_else(PoisonError::into_inner);
    all.get(&key)
        .filter(|k| k.0.elapsed() < KEPT)
        .map(|k| k.1.clone())
}

fn keep<T>(all: &Kept<T>, key: (Uuid, usize), what: Arc<T>) {
    let mut all = all.lock().unwrap_or_else(PoisonError::into_inner);
    if all.len() >= MOST_KEPT {
        all.retain(|_, k| k.0.elapsed() < KEPT);
        if all.len() >= MOST_KEPT {
            all.clear();
        }
    }
    all.insert(key, (Instant::now(), what));
}

impl Live<'_> {
    /// The devices of a system, or the code of why there are none.
    pub(super) async fn of_system(
        &self,
        c: &Connection,
        system: System,
    ) -> Result<Result<Vec<Device>, String>, Error> {
        let asked = system.asks().into_iter().enumerate().map(|(n, ask)| async move {
            if ask.seldom
                && let Some(known) = kept(&ANSWERS, (c.id, n))
            {
                return Ok(Ok(known));
            }
            let read = self
                .asked_up_to(c, &ask.told, system.service(), MOST_BYTES)
                .await?;
            Ok::<_, Error>(match read {
                Ok(answer) => {
                    let answer = Arc::new(answer);
                    if ask.seldom {
                        keep(&ANSWERS, (c.id, n), answer.clone());
                    }
                    Ok(answer)
                }
                // Asked again with the next reading, which is one light request.
                Err(_) if ask.spare => Ok(Arc::new(Value::Null)),
                Err((problem, _)) => Err(problem),
            })
        });
        let mut answers = Vec::new();
        for answer in join_all(asked).await {
            match answer? {
                Ok(answer) => answers.push((*answer).clone()),
                Err(problem) => return Ok(Err(problem)),
            }
        }
        let known = system.known(&answers);
        let orders = known
            .iter()
            .map(|k| (k.device.id.clone(), k.orders.clone()))
            .collect();
        keep(&ORDERS, (c.id, 0), Arc::new(orders));
        Ok(Ok(known.into_iter().map(|k| k.device).collect()))
    }

    /// The order that does it, as the system said it takes it; the house is not read again for each press.
    pub(super) async fn order_of(
        &self,
        c: &Connection,
        system: System,
        device: &str,
        action: Action,
    ) -> Result<Result<Order, String>, Error> {
        let find = || {
            let known = kept(&ORDERS, (c.id, 0))?;
            let orders = known.get(device)?;
            orders.iter().find(|(a, _)| *a == action).map(|(_, o)| o.clone())
        };
        if let Some(order) = find() {
            return Ok(Ok(order));
        }
        if let Err(problem) = self.of_system(c, system).await? {
            return Ok(Err(problem));
        }
        find().map(Ok).ok_or_else(|| Error::field("action", "invalid"))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_value_is_written_the_way_its_system_counts() {
        let share = Order::new("PUT", "/x".into(), Some(json!({ "value": VALUE })));
        let share = share.takes(Takes::Percent { none: 0.0, all: 1.0 });
        assert_eq!(share.told(Some(35.0)).unwrap()["body"]["value"], json!(0.35));
        assert_eq!(share.told(Some(100.0)).unwrap()["body"]["value"], json!(1));
        // Open is 0 there.
        let upside_down = Order::new("POST", "/x".into(), Some(json!(VALUE)));
        let upside_down = upside_down.takes(Takes::Percent {
            none: 100.0,
            all: 0.0,
        });
        assert_eq!(upside_down.told(Some(30.0)).unwrap()["body"], json!("70"));
        let in_address = Order::new("POST", format!("/devices/1/setLevel/{VALUE}"), None);
        let in_address = in_address.takes(Takes::Percent {
            none: 0.0,
            all: 100.0,
        });
        assert_eq!(
            in_address.told(Some(40.0)).unwrap()["path"],
            "/devices/1/setLevel/40"
        );
    }

    #[test]
    fn a_value_outside_of_what_makes_sense_is_not_sent() {
        let heat = Order::new("PUT", "/x".into(), Some(json!({ "value": VALUE })));
        let heat = heat.takes(Takes::Degrees {
            least: 5.0,
            most: 30.0,
        });
        assert_eq!(heat.told(Some(20.5)).unwrap()["body"]["value"], json!(20.5));
        for wrong in [None, Some(4.0), Some(200.0), Some(f64::NAN)] {
            assert!(heat.told(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_heating_that_does_not_say_its_unit_is_read_from_its_figures() {
        let mut one = Known::new("1", Kind::Climate, "Heating");
        one.device.target = Some(68.0);
        one.heats(None, None, None, None);
        assert_eq!((one.device.least, one.device.most), (Some(40.0), Some(95.0)));
        assert_eq!(one.device.unit.as_deref(), Some("°F"));
        one.device.target = Some(20.0);
        one.heats(None, None, None, None);
        assert_eq!((one.device.least, one.device.most), (Some(4.0), Some(35.0)));
    }

    #[test]
    fn the_apps_and_the_terminal_know_the_same_systems() {
        for list in [
            include_str!("../../../../packages/client/src/home.ts"),
            include_str!("../../../terminal/src/homes.rs"),
        ] {
            let at = list.find("SYSTEMS").unwrap();
            let line = list[at..].split(';').find(|part| part.contains('"')).unwrap();
            let listed: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
            assert_eq!(listed, System::ALL.map(System::service));
        }
    }

    #[test]
    fn every_system_is_a_ready_made_api_of_homes() {
        for system in System::ALL {
            let service = bragnan_apis::services::find(system.service()).unwrap();
            assert_eq!(service.category, "home", "{}", service.id);
            // What it is read with is never what its API counts as a change.
            let target = service.target(Some("https://home.example")).unwrap();
            for ask in system.asks() {
                let path = ask.told["path"].as_str().unwrap();
                let reads = match ask.told["method"].as_str().unwrap() {
                    "GET" => target.get_reads(path),
                    _ => target.post_reads(path, &ask.told),
                };
                assert!(reads, "{}", ask.told);
            }
        }
    }
}
