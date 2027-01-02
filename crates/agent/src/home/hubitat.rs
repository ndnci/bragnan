//! Hubitat Elevation, by its Maker API: the devices that its owner chose there, and no other. What a device is comes from its
//! capabilities; every one of its values is a text.
//!
//! A mere GET commands a device there: only the addresses that `services.json` lists as reading are read.

use serde_json::Value;

use super::systems::{Ask, Known, Order, Takes, VALUE, cut, number, on_off, plain_id};
use super::{Action, Kind};

pub(super) fn asks() -> Vec<Ask> {
    vec![Ask::get("/devices/all", Value::Null)]
}

struct Thing<'a> {
    id: String,
    name: &'a str,
    it: &'a Value,
}

impl<'a> Thing<'a> {
    fn is(&self, capability: &str) -> bool {
        let all = self.it["capabilities"].as_array();
        all.is_some_and(|all| all.iter().any(|c| c.as_str() == Some(capability)))
    }

    /// The order of this name, when the device takes it: `setLevel` with a value is `setLevel/{value}`.
    fn order(&self, command: &str) -> Option<Order> {
        let name = command.split('/').next().unwrap_or_default();
        let takes = self.it["commands"].as_array()?.iter().any(|c| {
            let said = c["command"].as_str().or_else(|| c.as_str());
            said == Some(name)
        });
        takes.then(|| Order::new("POST", format!("/devices/{}/{command}", self.id), None))
    }

    fn says(&self, attribute: &str) -> Option<&'a str> {
        self.it["attributes"][attribute]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "null")
    }

    fn figure(&self, attribute: &str) -> Option<f64> {
        number(&self.it["attributes"][attribute])
    }

    fn level(&self, attribute: &str) -> Option<u8> {
        self.figure(attribute).and_then(|n| super::percent(n, 100.0))
    }
}

const ALL: Takes = Takes::Percent {
    none: 0.0,
    all: 100.0,
};

/// What the device does, if it does anything.
fn main(thing: &Thing) -> Option<Known> {
    let new = |kind| Known::new(thing.id.clone(), kind, thing.name);
    let put = |it: &mut Known, action, order: Option<Order>| {
        if let Some(order) = order {
            it.may(action, order);
        }
    };
    let with = |command: &str| thing.order(&format!("{command}/{VALUE}")).map(|o| o.takes(ALL));
    let on = thing.says("switch").map(|s| s == "on");
    if thing.is("Lock") {
        let mut it = new(Kind::Lock);
        it.device.state = match thing.says("lock") {
            Some("locked") => "locked",
            Some("unlocked" | "unlocked with timeout") => "unlocked",
            _ => "unknown",
        }
        .into();
        put(&mut it, Action::Lock, thing.order("lock"));
        put(&mut it, Action::Unlock, thing.order("unlock"));
        return Some(it);
    }
    let covers = [
        ("GarageDoorControl", "door", "garage"),
        ("DoorControl", "door", "door"),
        ("WindowShade", "windowShade", "shade"),
        ("WindowBlind", "windowBlind", "blind"),
    ];
    if let Some((_, attribute, class)) = covers.into_iter().find(|(c, _, _)| thing.is(c)) {
        let mut it = new(Kind::Cover);
        it.device.class = Some(class.into());
        it.device.state = match thing.says(attribute) {
            Some(state @ ("open" | "closed" | "opening" | "closing")) => state,
            Some("partially open") => "open",
            _ => "unknown",
        }
        .into();
        put(&mut it, Action::Open, thing.order("open"));
        put(&mut it, Action::Close, thing.order("close"));
        if attribute != "door" {
            it.device.level = thing.level("position");
            put(&mut it, Action::Level, with("setPosition"));
            put(&mut it, Action::Stop, thing.order("stopPositionChange"));
        }
        return Some(it);
    }
    if thing.is("Valve") {
        let mut it = new(Kind::Valve);
        it.device.state = thing
            .says("valve")
            .filter(|s| matches!(*s, "open" | "closed"))
            .unwrap_or("unknown")
            .into();
        put(&mut it, Action::Open, thing.order("open"));
        put(&mut it, Action::Close, thing.order("close"));
        return Some(it);
    }
    if thing.is("Thermostat") {
        let mut it = new(Kind::Climate);
        let mode = thing.says("thermostatMode");
        // Between two temperatures, one figure is not what is set.
        let set = match mode {
            Some("cool") => Some(("coolingSetpoint", "setCoolingSetpoint")),
            Some("heat" | "emergency heat") => Some(("heatingSetpoint", "setHeatingSetpoint")),
            _ => None,
        };
        it.device.current = thing.figure("temperature");
        it.device.target = set.and_then(|(attribute, _)| thing.figure(attribute));
        it.device.state = match mode {
            Some(mode @ ("auto" | "off" | "heat" | "cool")) => mode,
            Some("emergency heat") => "heat",
            _ => "",
        }
        .into();
        let takes = it.heats(None, None, None, None);
        put(&mut it, Action::Off, thing.order("off"));
        if it.device.target.is_some()
            && let Some((_, command)) = set
        {
            let order = thing.order(&format!("{command}/{VALUE}"));
            put(&mut it, Action::Temperature, order.map(|o| o.takes(takes)));
        }
        return Some(it);
    }
    if ["MusicPlayer", "MediaTransport", "AudioVolume"]
        .iter()
        .any(|c| thing.is(c))
    {
        let mut it = new(Kind::MediaPlayer);
        it.device.state = match thing.says("transportStatus").or_else(|| thing.says("status")) {
            Some("playing") => "playing".into(),
            Some("paused") => "paused".into(),
            Some("stopped") => "idle".into(),
            _ => on.map_or_else(|| "unknown".into(), on_off),
        };
        it.device.playing = thing.says("trackDescription").map(cut);
        put(&mut it, Action::Play, thing.order("play"));
        put(&mut it, Action::Pause, thing.order("pause"));
        let (volume, command) = if thing.is("AudioVolume") {
            ("volume", "setVolume")
        } else {
            ("level", "setLevel")
        };
        it.device.level = thing.level(volume);
        put(&mut it, Action::Level, with(command));
        put(&mut it, Action::On, thing.order("on"));
        put(&mut it, Action::Off, thing.order("off"));
        return Some(it);
    }
    let light = ["SwitchLevel", "Bulb", "Light", "ColorControl", "ColorTemperature"]
        .iter()
        .any(|c| thing.is(c));
    if light || thing.is("Switch") || thing.is("FanControl") {
        let mut it = new(if thing.is("FanControl") {
            Kind::Fan
        } else if light {
            Kind::Light
        } else {
            Kind::Switch
        });
        let on = on.or_else(|| thing.says("speed").map(|s| s != "off"));
        if let Some(on) = on {
            it.device.state = on_off(on);
        }
        put(&mut it, Action::On, thing.order("on"));
        put(&mut it, Action::Off, thing.order("off"));
        if thing.is("SwitchLevel") {
            it.device.level = thing.level("level");
            put(&mut it, Action::Level, with("setLevel"));
        }
        return Some(it);
    }
    if thing.is("Momentary") {
        let mut it = new(Kind::Button);
        put(&mut it, Action::Run, thing.order("push"));
        return Some(it);
    }
    None
}

/// What is measured: its attribute, its class and its unit. That of a temperature is that of the hub, which does not say it.
const FIGURES: [(&str, &str, Option<&str>); 6] = [
    ("temperature", "temperature", None),
    ("humidity", "humidity", Some("%")),
    ("battery", "battery", Some("%")),
    ("power", "power", Some("W")),
    ("energy", "energy", Some("kWh")),
    ("illuminance", "illuminance", Some("lx")),
];

/// What is, or is not: its attribute, its class, and the word for yes.
const SIGNS: [(&str, &str, &str); 7] = [
    ("contact", "opening", "open"),
    ("motion", "motion", "active"),
    ("water", "moisture", "wet"),
    ("smoke", "smoke", "detected"),
    ("carbonMonoxide", "carbon_monoxide", "detected"),
    ("presence", "presence", "present"),
    ("tamper", "tamper", "detected"),
];

/// What the device measures, each by its own name.
fn measures(thing: &Thing, alone: bool) -> Vec<Known> {
    let figures = FIGURES
        .iter()
        .filter(|(a, _, _)| thing.says(a).is_some() || thing.figure(a).is_some())
        .filter(|(a, _, _)| alone || *a != "temperature" || !thing.is("Thermostat"))
        .map(|(attribute, class, unit)| {
            let value = &thing.it["attributes"][*attribute];
            let mut one = Known::sensor(String::new(), "", value, *unit, Some(class));
            if *attribute == "temperature" {
                one.device.unit = Some("°".into());
            }
            (*attribute, one)
        });
    let signs = SIGNS.iter().filter_map(|(attribute, class, yes)| {
        let said = thing.says(attribute)?;
        Some((
            *attribute,
            Known::sign(String::new(), "", Some(said == *yes), Some(class)),
        ))
    });
    let mut all: Vec<_> = figures.chain(signs).collect();
    let only = alone && all.len() == 1;
    for (attribute, one) in &mut all {
        one.device.id = format!("{}:{attribute}", thing.id);
        one.device.name = if only {
            cut(thing.name)
        } else {
            cut(&format!("{} · {attribute}", thing.name))
        };
    }
    all.into_iter().map(|(_, one)| one).collect()
}

pub(super) fn known(answers: &[Value]) -> Vec<Known> {
    let mut all = Vec::new();
    for it in answers.first().and_then(Value::as_array).into_iter().flatten() {
        let id = match &it["id"] {
            Value::String(id) => id.clone(),
            Value::Number(id) => id.to_string(),
            _ => continue,
        };
        if !plain_id(&id) {
            continue;
        }
        let word = |key: &str| it[key].as_str().map(str::trim).filter(|s| !s.is_empty());
        let thing = Thing {
            name: word("label").or_else(|| word("name")).unwrap_or("?"),
            id,
            it,
        };
        let room = word("room").map(|r| cut(r).chars().take(80).collect::<String>());
        let does = main(&thing);
        let measured = measures(&thing, does.is_none());
        for mut one in does.into_iter().chain(measured) {
            one.device.room.clone_from(&room);
            all.push(one);
        }
    }
    all
}

/// The body a test of a hub answers with.
#[cfg(test)]
pub(super) fn sample() -> Value {
    use serde_json::json;

    let commands = |all: &[&str]| all.iter().map(|c| json!({ "command": c })).collect::<Vec<_>>();
    json!([
        { "id": "12", "name": "Generic Zigbee Dimmer", "label": "Hall", "room": "Entrance",
          "capabilities": ["Switch", "SwitchLevel", "Refresh"],
          "attributes": { "level": "50", "dataType": "ENUM", "values": ["on", "off"], "switch": "on" },
          "commands": commands(&["off", "on", "setLevel"]) },
        { "id": "13", "name": "Lock", "label": "Front door", "capabilities": ["Lock", "Battery"],
          "attributes": { "lock": "locked", "battery": "24" }, "commands": commands(&["lock", "unlock"]) },
        { "id": "14", "name": "Garage", "label": "", "capabilities": ["GarageDoorControl"],
          "attributes": { "door": "closed" }, "commands": commands(&["open", "close"]) },
        { "id": "15", "name": "Shade", "label": "Shade", "capabilities": ["WindowShade"],
          "attributes": { "windowShade": "partially open", "position": "40" },
          "commands": commands(&["open", "close", "setPosition"]) },
        { "id": "16", "name": "Thermostat", "label": "Heating", "capabilities": ["Thermostat"],
          "attributes": { "temperature": "67", "heatingSetpoint": "68", "coolingSetpoint": "75", "thermostatMode": "heat" },
          "commands": commands(&["off", "heat", "setHeatingSetpoint", "setCoolingSetpoint"]) },
        { "id": "17", "name": "Sensor", "label": "Window", "capabilities": ["ContactSensor"],
          "attributes": { "contact": "open" }, "commands": [] },
        { "id": "../hsm", "name": "No", "capabilities": ["Switch"], "attributes": {}, "commands": commands(&["on"]) },
    ])
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn the(id: &str) -> Known {
        known(&[sample()])
            .into_iter()
            .find(|k| k.device.id == id)
            .unwrap()
    }

    fn told(id: &str, action: Action, value: Option<f64>) -> Value {
        let one = the(id);
        let order = one.orders.iter().find(|(a, _)| *a == action).unwrap();
        order.1.told(value).unwrap()
    }

    #[test]
    fn a_device_is_read_from_its_capabilities() {
        let hall = the("12").device;
        assert_eq!(
            (hall.kind, hall.level, hall.room.as_deref()),
            (Kind::Light, Some(50), Some("Entrance"))
        );
        assert_eq!(the("13").device.state, "locked");
        assert_eq!(the("13:battery").device.name, "Front door · battery");
        let garage = the("14").device;
        assert!(garage.lets_in() && garage.name == "Garage");
        assert_eq!(the("15").device.level, Some(40));
        let heating = the("16").device;
        assert_eq!((heating.target, heating.current), (Some(68.0), Some(67.0)));
        assert_eq!((heating.least, heating.most), (Some(40.0), Some(95.0)));
        let window = the("17:contact").device;
        assert_eq!((window.name.as_str(), window.state.as_str()), ("Window", "on"));
        assert!(known(&[sample()]).iter().all(|k| !k.device.id.contains('/')));
    }

    #[test]
    fn a_press_is_a_post_to_one_command_it_says_it_takes() {
        assert_eq!(
            told("12", Action::Level, Some(30.0))["path"],
            "/devices/12/setLevel/30"
        );
        assert_eq!(
            told("16", Action::Temperature, Some(70.0))["path"],
            "/devices/16/setHeatingSetpoint/70"
        );
        assert_eq!(told("13", Action::Unlock, None)["method"], "POST");
        // It did not say that it can be stopped.
        assert!(the("15").orders.iter().all(|(a, _)| *a != Action::Stop));
    }
}
