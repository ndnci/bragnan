//! Homey Pro, by its local Web API. A device is one thing with capabilities: what it does is one device here, and each thing that
//! it measures is another.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::systems::{Ask, Known, Order, Takes, VALUE, cut, number, on_off, plain_id, yes};
use super::{Action, Kind};

const DEVICES: &str = "/api/manager/devices/device";

pub(super) fn asks() -> Vec<Ask> {
    vec![
        Ask::get(DEVICES, Value::Null),
        Ask::get("/api/manager/zones/zone", Value::Null).seldom(),
        Ask::get("/api/manager/moods/mood", Value::Null).seldom(),
    ]
}

struct Thing<'a> {
    id: &'a str,
    it: &'a Value,
}

impl<'a> Thing<'a> {
    fn cap(&self, name: &str) -> Option<&'a Value> {
        self.it["capabilitiesObj"].get(name).filter(|c| c.is_object())
    }

    fn value(&self, name: &str) -> Option<&'a Value> {
        self.cap(name)
            .filter(|c| c["getable"] != false)
            .map(|c| &c["value"])
    }

    /// The order that sets a capability, when it can be set.
    fn set(&self, name: &str, to: Value) -> Option<Order> {
        self.cap(name).filter(|c| c["setable"] != false)?;
        Some(Order::new(
            "PUT",
            format!("{DEVICES}/{}/capability/{name}", self.id),
            Some(json!({ "value": to })),
        ))
    }

    /// Set between its two ends, which are 0 and 1 where it does not say.
    fn share(&self, name: &str) -> Option<Order> {
        let (least, most) = self.ends(name);
        Some(self.set(name, json!(VALUE))?.takes(Takes::Percent {
            none: least,
            all: most,
        }))
    }

    fn ends(&self, name: &str) -> (f64, f64) {
        let cap = self.cap(name).unwrap_or(&Value::Null);
        match (number(&cap["min"]), number(&cap["max"])) {
            (Some(a), Some(b)) if a < b => (a, b),
            _ => (0.0, 1.0),
        }
    }

    fn level(&self, name: &str) -> Option<u8> {
        let (least, most) = self.ends(name);
        super::percent(number(self.value(name)?)? - least, most - least)
    }
}

/// What it covers, by the class of the device.
fn covers(class: &str) -> &'static str {
    match class {
        "garagedoor" => "garage",
        "curtain" => "curtain",
        "blinds" => "blind",
        "sunshade" => "awning",
        _ => "shutter",
    }
}

/// What the device does, if it does anything.
fn main(thing: &Thing, class: &str, name: &str) -> Option<Known> {
    let new = |kind| Known::new(thing.id, kind, name);
    let has = |cap: &str| thing.cap(cap).is_some();
    let put = |it: &mut Known, action, order: Option<Order>| {
        if let Some(order) = order {
            it.may(action, order);
        }
    };
    let switch = |it: &mut Known| {
        put(it, Action::On, thing.set("onoff", json!(true)));
        put(it, Action::Off, thing.set("onoff", json!(false)));
    };
    let on = thing.value("onoff").and_then(yes);
    if has("locked") {
        let mut it = new(Kind::Lock);
        if let Some(locked) = thing.value("locked").and_then(yes) {
            it.device.state = if locked { "locked" } else { "unlocked" }.into();
        }
        put(&mut it, Action::Lock, thing.set("locked", json!(true)));
        put(&mut it, Action::Unlock, thing.set("locked", json!(false)));
        return Some(it);
    }
    if has("garagedoor_closed") {
        let mut it = new(Kind::Cover);
        it.device.class = Some("garage".into());
        if let Some(closed) = thing.value("garagedoor_closed").and_then(yes) {
            it.device.state = if closed { "closed" } else { "open" }.into();
        }
        put(
            &mut it,
            Action::Open,
            thing.set("garagedoor_closed", json!(false)),
        );
        put(
            &mut it,
            Action::Close,
            thing.set("garagedoor_closed", json!(true)),
        );
        return Some(it);
    }
    let (position, moves, closed) = (
        "windowcoverings_set",
        "windowcoverings_state",
        "windowcoverings_closed",
    );
    if [position, moves, closed].iter().any(|c| has(c)) {
        let mut it = new(Kind::Cover);
        it.device.class = Some(covers(class).into());
        it.device.level = thing.level(position);
        let shut = match it.device.level {
            Some(level) => Some(level == 0),
            None => thing.value(closed).and_then(yes),
        };
        if let Some(shut) = shut {
            it.device.state = if shut { "closed" } else { "open" }.into();
        }
        let (_, most) = thing.ends(position);
        let (least, _) = thing.ends(position);
        let way = |up: &str, shut: bool, to: f64| {
            thing
                .set(moves, json!(up))
                .or_else(|| thing.set(closed, json!(shut)))
                .or_else(|| thing.set(position, json!(to)))
        };
        put(&mut it, Action::Open, way("up", false, most));
        put(&mut it, Action::Close, way("down", true, least));
        put(&mut it, Action::Level, thing.share(position));
        put(&mut it, Action::Stop, thing.set(moves, json!("idle")));
        return Some(it);
    }
    if let Some(target) = thing.cap("target_temperature") {
        let mut it = new(Kind::Climate);
        it.device.target = thing.value("target_temperature").and_then(number);
        it.device.current = thing.value("measure_temperature").and_then(number);
        let mode = thing.value("thermostat_mode").and_then(Value::as_str);
        it.device.state = match (mode, on) {
            (Some(mode @ ("auto" | "heat" | "cool" | "off")), _) => mode.to_owned(),
            (_, Some(false)) => "off".to_owned(),
            _ => String::new(),
        };
        let of = |key: &str| number(&target[key]);
        let takes = it.heats(target["units"].as_str(), of("min"), of("max"), of("step"));
        switch(&mut it);
        let set = thing.set("target_temperature", json!(VALUE));
        put(&mut it, Action::Temperature, set.map(|o| o.takes(takes)));
        return Some(it);
    }
    if has("speaker_playing") || has("volume_set") && !has("dim") {
        let mut it = new(Kind::MediaPlayer);
        if let Some(playing) = thing.value("speaker_playing").and_then(yes) {
            it.device.state = if playing { "playing" } else { "paused" }.into();
        } else if let Some(on) = on {
            it.device.state = on_off(on);
        }
        it.device.playing = thing
            .value("speaker_track")
            .and_then(Value::as_str)
            .map(cut)
            .filter(|s| !s.is_empty());
        it.device.level = thing.level("volume_set");
        put(&mut it, Action::Play, thing.set("speaker_playing", json!(true)));
        put(&mut it, Action::Pause, thing.set("speaker_playing", json!(false)));
        put(&mut it, Action::Level, thing.share("volume_set"));
        switch(&mut it);
        return Some(it);
    }
    // A relay that its owner says is a door or a lock: what it does to it is not known.
    let way_in = matches!(class, "garagedoor" | "lock" | "doorbell" | "homealarm" | "gate");
    if has("onoff") || has("dim") {
        let mut it = new(match class {
            "light" => Kind::Light,
            "fan" => Kind::Fan,
            _ if has("dim") || has("light_hue") || has("light_temperature") => Kind::Light,
            _ => Kind::Switch,
        });
        it.device.level = thing.level("dim");
        if let Some(on) = on.or_else(|| it.device.level.map(|l| l > 0)) {
            it.device.state = on_off(on);
        }
        if way_in {
            it.device.class = Some(class.into());
        } else {
            switch(&mut it);
            put(&mut it, Action::Level, thing.share("dim"));
        }
        return Some(it);
    }
    if has("button") && !way_in {
        let mut it = new(Kind::Button);
        put(&mut it, Action::Run, thing.set("button", json!(true)));
        return Some(it);
    }
    None
}

/// The class of what a capability says: a figure, or a yes or no.
fn measure(cap: &str) -> Option<(bool, Option<&'static str>)> {
    if let Some(what) = cap.strip_prefix("alarm_") {
        let class = match what.split('.').next().unwrap_or_default() {
            "motion" => "motion",
            "contact" => "opening",
            "smoke" => "smoke",
            "water" => "moisture",
            "co" => "carbon_monoxide",
            "battery" => "battery",
            "tamper" => "tamper",
            "vibration" => "vibration",
            "occupancy" | "presence" => "occupancy",
            _ => "problem",
        };
        return Some((true, Some(class)));
    }
    let what = cap
        .strip_prefix("measure_")
        .or_else(|| cap.strip_prefix("meter_"))?;
    Some((
        false,
        match what.split('.').next().unwrap_or_default() {
            "temperature" => Some("temperature"),
            "humidity" => Some("humidity"),
            "battery" => Some("battery"),
            "co2" => Some("carbon_dioxide"),
            "pm25" => Some("pm25"),
            "power" if cap.starts_with("meter_") => Some("energy"),
            "power" => Some("power"),
            "luminance" => Some("illuminance"),
            "pressure" => Some("pressure"),
            _ => None,
        },
    ))
}

/// What the device measures, each by its own name.
fn measures(thing: &Thing, name: &str, alone: bool) -> Vec<Known> {
    let caps = thing.it["capabilitiesObj"].as_object().into_iter().flatten();
    let all: Vec<_> = caps
        .filter(|(cap, it)| it["getable"] != false && cap.len() <= 80 && !cap.chars().any(char::is_control))
        .filter_map(|(cap, it)| Some((cap, it, measure(cap)?)))
        .collect();
    let only = alone && all.len() == 1;
    all.into_iter()
        .map(|(cap, it, (sign, class))| {
            let called = match it["title"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
                _ if only => name.to_owned(),
                Some(title) => format!("{name} · {title}"),
                None => format!("{name} · {}", cap.replace(['_', '.'], " ")),
            };
            let id = format!("{}:{cap}", thing.id);
            if sign {
                Known::sign(id, &called, yes(&it["value"]), class)
            } else {
                Known::sensor(id, &called, &it["value"], it["units"].as_str(), class)
            }
        })
        .collect()
}

/// What is in an object by its id, or in a list: each thing with its id.
fn each(answer: Option<&Value>) -> Vec<&Value> {
    match answer {
        Some(Value::Object(all)) => all.values().collect(),
        Some(Value::Array(all)) => all.iter().collect(),
        _ => Vec::new(),
    }
}

pub(super) fn known(answers: &[Value]) -> Vec<Known> {
    let zones: HashMap<&str, &str> = each(answers.get(1))
        .into_iter()
        .filter_map(|z| Some((z["id"].as_str()?, z["name"].as_str()?)))
        .collect();
    let mut all = Vec::new();
    for it in each(answers.first()) {
        let Some(id) = it["id"].as_str().filter(|id| plain_id(id)) else {
            continue;
        };
        let thing = Thing { id, it };
        let class = it["virtualClass"]
            .as_str()
            .or_else(|| it["class"].as_str())
            .unwrap_or_default();
        let name = it["name"].as_str().unwrap_or_default();
        let room = it["zone"]
            .as_str()
            .and_then(|z| zones.get(z))
            .map(|name| cut(name).chars().take(80).collect::<String>())
            .filter(|name| !name.is_empty());
        let does = main(&thing, class, name);
        let measured = measures(&thing, name, does.is_none());
        for mut one in does.into_iter().chain(measured) {
            one.device.room.clone_from(&room);
            if it["available"] == false {
                one.device.state = "unavailable".into();
            }
            all.push(one);
        }
    }
    all.extend(each(answers.get(2)).into_iter().filter_map(|mood| {
        let id = mood["id"].as_str().filter(|id| plain_id(id))?;
        let mut one = Known::new(
            format!("mood:{id}"),
            Kind::Scene,
            mood["name"].as_str().unwrap_or_default(),
        );
        one.device.room = mood["zone"]
            .as_str()
            .and_then(|z| zones.get(z))
            .map(|z| cut(z).chars().take(80).collect());
        let path = format!("/api/manager/moods/mood/{id}/set");
        one.may(Action::Run, Order::new("POST", path, None));
        Some(one)
    }));
    all
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn cap(value: Value) -> Value {
        json!({ "value": value, "getable": true, "setable": true })
    }

    fn device(id: &str, class: &str, caps: Value) -> (String, Value) {
        let it = json!({ "id": id, "name": id, "class": class, "virtualClass": null, "zone": "z1", "available": true,
            "capabilitiesObj": caps });
        (id.to_owned(), it)
    }

    fn house() -> Vec<Known> {
        let mut gone = device("gone", "socket", json!({ "onoff": cap(json!(true)) }));
        gone.1["available"] = json!(false);
        let mut relay = device("relay", "socket", json!({ "onoff": cap(json!(false)) }));
        relay.1["virtualClass"] = json!("garagedoor");
        let heat = json!({ "value": 20, "min": 4, "max": 30, "step": 0.5, "units": "°C", "setable": true });
        let read = |value: Value, units: &str| json!({ "value": value, "units": units, "setable": false });
        let all: serde_json::Map<String, Value> = [
            device(
                "lamp",
                "light",
                json!({ "onoff": cap(json!(true)), "dim": cap(json!(0.5)) }),
            ),
            device(
                "blind",
                "blinds",
                json!({ "windowcoverings_set": cap(json!(0.25)) }),
            ),
            device(
                "awning",
                "sunshade",
                json!({ "windowcoverings_state": cap(json!("idle")) }),
            ),
            device(
                "garage",
                "garagedoor",
                json!({ "garagedoor_closed": cap(json!(true)) }),
            ),
            device(
                "door",
                "lock",
                json!({ "locked": cap(json!(true)), "measure_battery": read(json!(80), "%") }),
            ),
            device(
                "heating",
                "thermostat",
                json!({ "target_temperature": heat, "thermostat_mode": cap(json!("heat")),
                "measure_temperature": read(json!(19.5), "°C") }),
            ),
            device(
                "speaker",
                "speaker",
                json!({ "speaker_playing": cap(json!(false)), "volume_set": cap(json!(0.3)),
                "speaker_track": read(json!("The news"), "") }),
            ),
            device("hall", "sensor", json!({ "alarm_motion": read(json!(true), "") })),
            device("a/b", "socket", json!({ "onoff": cap(json!(true)) })),
            gone,
            relay,
        ]
        .into_iter()
        .collect();
        known(&[
            Value::Object(all),
            json!({ "z1": { "id": "z1", "name": "Living room" } }),
            json!({ "m1": { "id": "m1", "name": "Evening", "zone": "z1" } }),
        ])
    }

    fn the(id: &str) -> Known {
        house().into_iter().find(|k| k.device.id == id).unwrap()
    }

    fn told(id: &str, action: Action, value: Option<f64>) -> Value {
        let one = the(id);
        let order = one.orders.iter().find(|(a, _)| *a == action).unwrap();
        order.1.told(value).unwrap()
    }

    #[test]
    fn a_device_is_what_it_can_do_and_what_it_measures() {
        let lamp = the("lamp").device;
        assert_eq!(
            (lamp.kind, lamp.level, lamp.state.as_str()),
            (Kind::Light, Some(50), "on")
        );
        assert_eq!(lamp.room.as_deref(), Some("Living room"));
        assert_eq!(the("blind").device.level, Some(25));
        assert_eq!(the("door").device.state, "locked");
        let battery = the("door:measure_battery").device;
        assert_eq!(
            (battery.state.as_str(), battery.unit.as_deref()),
            ("80", Some("%"))
        );
        let heating = the("heating").device;
        assert_eq!((heating.target, heating.current), (Some(20.0), Some(19.5)));
        assert_eq!((heating.state.as_str(), heating.most), ("heat", Some(30.0)));
        // Alone, it has the name of its device.
        let motion = the("hall:alarm_motion").device;
        assert_eq!((motion.name.as_str(), motion.state.as_str()), ("hall", "on"));
        assert_eq!(the("speaker").device.playing.as_deref(), Some("The news"));
        assert!(house().iter().all(|k| !k.device.id.contains('/')));
    }

    #[test]
    fn a_press_sets_one_capability() {
        let sent = told("lamp", Action::Level, Some(35.0));
        assert_eq!(sent["path"], "/api/manager/devices/device/lamp/capability/dim");
        assert_eq!(
            (&sent["method"], &sent["body"]["value"]),
            (&json!("PUT"), &json!(0.35))
        );
        assert_eq!(told("blind", Action::Close, None)["body"]["value"], json!(0.0));
        assert_eq!(told("awning", Action::Stop, None)["body"]["value"], "idle");
        assert_eq!(told("door", Action::Unlock, None)["body"]["value"], false);
        assert_eq!(
            told("heating", Action::Temperature, Some(21.5))["body"]["value"],
            21.5
        );
        assert_eq!(
            told("mood:m1", Action::Run, None)["path"],
            "/api/manager/moods/mood/m1/set"
        );
    }

    #[test]
    fn a_relay_that_is_a_garage_is_only_shown() {
        assert!(the("relay").orders.is_empty());
        assert!(the("garage").device.lets_in());
        assert_eq!(the("gone").device.state, "unavailable");
        assert!(known(&[Value::Null]).is_empty());
    }
}
