//! openHAB (4 and 5), by its REST API. Each of its items is a device here, what it is comes from its type and from the semantic
//! model of the house, when there is one: the room, the equipment an item is a point of, and what it is about.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::systems::{Ask, Known, Order, Takes, VALUE, number, on_off, plain_id};
use super::{Action, Kind};

pub(super) fn asks() -> Vec<Ask> {
    vec![
        Ask::get(
            "/items",
            json!({
                "metadata": "semantics",
                "fields": "name,type,label,state,metadata,stateDescription,unitSymbol",
            }),
        ),
        Ask::get("/rules", json!({ "summary": "true", "tags": "Scene" })).seldom(),
    ]
}

/// The semantic model around an item.
struct House<'a>(HashMap<&'a str, &'a Value>);

impl<'a> House<'a> {
    /// What it is in the model: `Point_Setpoint`, `Equipment_Lock`.
    fn is(item: &'a Value) -> &'a str {
        item["metadata"]["semantics"]["value"]
            .as_str()
            .unwrap_or_default()
    }

    fn says(item: &'a Value, key: &str) -> Option<&'a str> {
        item["metadata"]["semantics"]["config"][key].as_str()
    }

    /// The equipment that it is a point of, or that it is itself.
    fn equipment(&self, item: &'a Value) -> &'a str {
        if Self::is(item).starts_with("Equipment") {
            return Self::is(item);
        }
        Self::says(item, "isPointOf")
            .and_then(|of| self.0.get(of))
            .map(|of| Self::is(of))
            .unwrap_or_default()
    }

    fn room(&self, item: &'a Value) -> Option<String> {
        let mut at = item;
        // An equipment is in another, which is in a room; a model that turns in circles ends here.
        for _ in 0..10 {
            if let Some(room) = Self::says(at, "hasLocation").and_then(|r| self.0.get(r)) {
                return Some(label(room).chars().take(80).collect());
            }
            let up = Self::says(at, "isPointOf").or_else(|| Self::says(at, "isPartOf"))?;
            at = self.0.get(up)?;
        }
        None
    }

    /// The temperature that is measured where this one is set.
    fn measured(&self, item: &'a Value) -> Option<f64> {
        let of = Self::says(item, "isPointOf")?;
        let there = self.0.values().find(|i| {
            Self::is(i).starts_with("Point_Measurement")
                && Self::says(i, "isPointOf") == Some(of)
                && Self::says(i, "relatesTo").is_some_and(|p| p.ends_with("Temperature"))
        })?;
        quantity(there["state"].as_str()?).0
    }
}

fn label(item: &Value) -> &str {
    item["label"]
        .as_str()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .or_else(|| item["name"].as_str())
        .unwrap_or_default()
}

/// `21.5 °C`: the figure and its unit.
fn quantity(state: &str) -> (Option<f64>, Option<&str>) {
    match state.trim().split_once(' ') {
        Some((n, unit)) => (number(&json!(n)), Some(unit.trim())),
        None => (number(&json!(state)), None),
    }
}

/// The way in that an equipment is, as its class: what moves it may let somebody in.
fn way_in(equipment: &str, about: &str) -> Option<&'static str> {
    let has = |word: &str| equipment.contains(word);
    if has("Lock") || about.contains("LockState") {
        Some("lock")
    } else if has("GarageDoor") {
        Some("garage")
    } else if has("Gate") {
        Some("gate")
    } else if has("Door") && !has("Doorbell") {
        Some("door")
    } else if has("Alarm") {
        Some("alarm")
    } else {
        None
    }
}

/// What a figure measures.
fn measures(kind: &str, about: &str) -> Option<&'static str> {
    let has = |word: &str| about.contains(word);
    Some(match kind.strip_prefix("Number:") {
        _ if has("Humidity") => "humidity",
        _ if has("Battery") => "battery",
        _ if has("CO2") => "carbon_dioxide",
        _ if has("PM25") => "pm25",
        Some("Temperature") => "temperature",
        Some("Power") => "power",
        Some("Energy") => "energy",
        Some("Illuminance") => "illuminance",
        Some("Pressure") => "pressure",
        _ => return None,
    })
}

/// What a yes or no says.
fn tells(about: &str) -> Option<&'static str> {
    let of = [
        ("Motion", "motion"),
        ("Presence", "presence"),
        ("Smoke", "smoke"),
        ("Water", "moisture"),
        ("Gas", "gas"),
        ("Battery", "battery"),
        ("Tampered", "tamper"),
        ("Vibration", "vibration"),
    ];
    of.into_iter()
        .find(|(word, _)| about.contains(word))
        .map(|(_, class)| class)
}

fn order(name: &str, says: &str) -> Order {
    // The order is the body itself, as text: what versions 4 and 5 both take.
    Order::new("POST", format!("/items/{name}"), Some(json!(says)))
}

fn level(name: &str) -> Order {
    order(name, VALUE).takes(Takes::Percent {
        none: 0.0,
        all: 100.0,
    })
}

fn one(item: &Value, house: &House) -> Option<Known> {
    let name = item["name"].as_str().filter(|n| plain_id(n))?;
    let kind = item["type"].as_str()?;
    let state = item["state"].as_str().unwrap_or_default().trim();
    // Nothing was read yet, or what was read means nothing.
    let silent = matches!(state, "NULL" | "UNDEF" | "");
    let (point, about) = (
        House::is(item),
        House::says(item, "relatesTo").unwrap_or_default(),
    );
    let equipment = house.equipment(item);
    let opens = way_in(equipment, about);
    let described = &item["stateDescription"];
    let only_says = described["readOnly"] == true
        || ["Point_Measurement", "Point_Status", "Point_Alarm"]
            .iter()
            .any(|p| point.starts_with(p));
    let new = |kind| Known::new(name, kind, label(item));
    Some(match kind {
        "Contact" => {
            let class = if equipment.contains("Window") {
                "window"
            } else {
                match opens {
                    Some("garage") => "garage_door",
                    Some("door" | "gate") => "door",
                    _ => "opening",
                }
            };
            Known::sign(
                name,
                label(item),
                (!silent).then_some(state == "OPEN"),
                Some(class),
            )
        }
        "Switch" if only_says => Known::sign(
            name,
            label(item),
            (!silent).then_some(state == "ON"),
            tells(about),
        ),
        "Switch" => {
            let mut it = new(if equipment.contains("LightSource") {
                Kind::Light
            } else if equipment.contains("Fan") {
                Kind::Fan
            } else {
                Kind::Switch
            });
            if !silent {
                it.device.state = on_off(state == "ON");
            }
            // Whether ON locks or unlocks depends on what is connected, and a relay may open a door: it is only shown.
            match opens {
                Some(class) => it.device.class = Some(class.into()),
                None => {
                    it.may(Action::On, order(name, "ON"));
                    it.may(Action::Off, order(name, "OFF"));
                }
            }
            it
        }
        "Dimmer" | "Color" => {
            let volume = about.contains("SoundVolume");
            let mut it = new(if volume {
                Kind::MediaPlayer
            } else if equipment.contains("Fan") {
                Kind::Fan
            } else {
                Kind::Light
            });
            // A colour is `hue,saturation,brightness`.
            let bright = number(&json!(state.rsplit(',').next().unwrap_or_default()));
            it.device.level = bright.and_then(|b| super::percent(b, 100.0));
            if let Some(bright) = bright {
                it.device.state = on_off(bright > 0.0);
            }
            if let Some(class) = opens {
                it.device.class = Some(class.into());
            } else if !only_says {
                if !volume {
                    it.may(Action::On, order(name, "ON"));
                    it.may(Action::Off, order(name, "OFF"));
                }
                it.may(Action::Level, level(name));
            }
            it
        }
        "Rollershutter" => {
            let mut it = new(Kind::Cover);
            it.device.class = Some(opens.unwrap_or("shutter").into());
            // There, 0 is open and 100 is closed.
            if let Some(closed) = number(&json!(state)) {
                it.device.level = super::percent(100.0 - closed, 100.0);
                it.device.state = if closed >= 100.0 { "closed" } else { "open" }.into();
            }
            if !only_says {
                it.may(Action::Open, order(name, "UP"));
                it.may(Action::Close, order(name, "DOWN"));
                it.may(
                    Action::Level,
                    order(name, VALUE).takes(Takes::Percent {
                        none: 100.0,
                        all: 0.0,
                    }),
                );
                it.may(Action::Stop, order(name, "STOP"));
            }
            it
        }
        "Player" => {
            let mut it = new(Kind::MediaPlayer);
            it.device.state = match state {
                "PLAY" => "playing",
                "PAUSE" => "paused",
                _ => "unknown",
            }
            .into();
            it.may(Action::Play, order(name, "PLAY"));
            it.may(Action::Pause, order(name, "PAUSE"));
            it
        }
        "Number:Temperature" if point.starts_with("Point_Setpoint") && !only_says => {
            let mut it = new(Kind::Climate);
            let (target, unit) = quantity(state);
            it.device.target = target;
            it.device.current = house.measured(item);
            // What it does now is another item, when it says it at all.
            it.device.state = String::new();
            let unit = unit.or_else(|| item["unitSymbol"].as_str());
            let of = |key: &str| number(&described[key]);
            let takes = it.heats(unit, of("minimum"), of("maximum"), of("step"));
            it.may(Action::Temperature, order(name, VALUE).takes(takes));
            it
        }
        "DateTime" => Known::sensor(
            name,
            label(item),
            &json!(if silent { "" } else { state }),
            None,
            Some("timestamp"),
        ),
        "String" | "Number" => Known::sensor(
            name,
            label(item),
            &json!(if silent { "" } else { state }),
            None,
            measures(kind, about),
        ),
        _ if kind.starts_with("Number:") => {
            let (figure, unit) = quantity(state);
            Known::sensor(
                name,
                label(item),
                &json!(figure),
                unit.or_else(|| item["unitSymbol"].as_str()),
                measures(kind, about),
            )
        }
        // A group is what its members are; a picture, a place and a call are not devices.
        _ => return None,
    })
}

pub(super) fn known(answers: &[Value]) -> Vec<Known> {
    let none = Vec::new();
    let list = |n: usize| answers.get(n).and_then(Value::as_array).unwrap_or(&none);
    let items = list(0);
    let house = House(
        items
            .iter()
            .filter_map(|i| Some((i["name"].as_str()?, i)))
            .collect(),
    );
    let devices = items.iter().filter_map(|item| {
        let mut it = one(item, &house)?;
        it.device.room = house.room(item);
        Some(it)
    });
    let scenes = list(1).iter().filter_map(|rule| {
        let id = rule["uid"].as_str().filter(|id| plain_id(id))?;
        let mut it = Known::new(
            format!("scene:{id}"),
            Kind::Scene,
            rule["name"].as_str().unwrap_or_default(),
        );
        it.may(
            Action::Run,
            Order::new("POST", format!("/rules/{id}/runnow"), None),
        );
        Some(it)
    });
    devices.chain(scenes).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn point(kind: &str, name: &str, state: &str, is: &str, about: &str, of: &str) -> Value {
        json!({ "type": kind, "name": name, "label": name.replace('_', " "), "state": state,
            "metadata": { "semantics": { "value": is, "config": { "relatesTo": about, "isPointOf": of } } } })
    }

    fn group(name: &str, label: &str, is: &str, config: Value) -> Value {
        json!({ "type": "Group", "name": name, "label": label, "state": "NULL",
            "metadata": { "semantics": { "value": is, "config": config } } })
    }

    fn house() -> Vec<Known> {
        let mut set = point(
            "Number:Temperature",
            "Set",
            "21.5 °C",
            "Point_Setpoint",
            "Property_Temperature",
            "eHeat",
        );
        set["stateDescription"] = json!({ "minimum": 5, "maximum": 30, "step": 0.5, "readOnly": false });
        let items = json!([
            group("gLiving", "Living room", "Location_Indoor_Room_LivingRoom", json!({})),
            group("eLamp", "Lamp", "Equipment_LightSource_Lightbulb", json!({ "hasLocation": "gLiving" })),
            group("eBlind", "Blind", "Equipment_WindowCovering_Blinds", json!({ "isPartOf": "eLamp" })),
            group("eHeat", "Heating", "Equipment_HVAC_Thermostat", json!({ "hasLocation": "gLiving" })),
            group("eDoor", "Front door", "Equipment_Lock", json!({})),
            group("eGarage", "Garage", "Equipment_Door_GarageDoor", json!({})),
            point("Dimmer", "Lamp_Level", "40", "Point_Control", "Property_Brightness", "eLamp"),
            point("Color", "Strip", "120,100,0", "Point_Control", "Property_Color", "eLamp"),
            point("Rollershutter", "Blind_Pos", "30", "Point_Control", "Property_Opening", "eBlind"),
            set,
            point("Number:Temperature", "Now", "70.123456 °F", "Point_Measurement", "Property_Temperature", "eHeat"),
            point("Switch", "Door_Lock", "ON", "Point_Control", "Property_Opening_LockState", "eDoor"),
            point("Switch", "Garage_Relay", "OFF", "Point_Control", "Property_Opening", "eGarage"),
            point("Rollershutter", "Garage_Door", "100", "Point_Control", "Property_Opening", "eGarage"),
            point("Switch", "Hall_Motion", "ON", "Point_Status", "Property_Motion", ""),
            { "type": "Switch", "name": "Pump", "state": "NULL" },
            { "type": "Contact", "name": "Window_1", "label": "", "state": "OPEN" },
            { "type": "Image", "name": "Camera", "state": "NULL" },
            { "type": "Switch", "name": "../rules/x", "state": "ON" },
        ]);
        known(&[
            items,
            json!([{ "uid": "evening", "name": "Evening" }, { "uid": "a/b", "name": "No" }]),
        ])
    }

    fn the(id: &str) -> Known {
        house().into_iter().find(|k| k.device.id == id).unwrap()
    }

    fn can(one: &Known) -> Vec<Action> {
        one.orders.iter().map(|(a, _)| *a).collect()
    }

    fn told(id: &str, action: Action, value: Option<f64>) -> Value {
        let one = the(id);
        let order = one.orders.iter().find(|(a, _)| *a == action).unwrap();
        order.1.told(value).unwrap()
    }

    #[test]
    fn an_item_is_what_its_type_and_the_model_say() {
        let lamp = the("Lamp_Level");
        assert_eq!((lamp.device.kind, lamp.device.level), (Kind::Light, Some(40)));
        assert_eq!(lamp.device.room.as_deref(), Some("Living room"));
        assert_eq!(the("Strip").device.state, "off");
        // In an equipment that is in another, which is in the room.
        let blind = the("Blind_Pos");
        assert_eq!(
            (blind.device.level, blind.device.state.as_str()),
            (Some(70), "open")
        );
        assert_eq!(blind.device.room.as_deref(), Some("Living room"));
        let heating = the("Set").device;
        assert_eq!((heating.target, heating.current), (Some(21.5), Some(70.123_456)));
        assert_eq!(
            (heating.least, heating.most, heating.step),
            (Some(5.0), Some(30.0), Some(0.5))
        );
        let now = the("Now").device;
        assert_eq!((now.state.as_str(), now.unit.as_deref()), ("70.12", Some("°F")));
        assert_eq!(the("Hall_Motion").device.class.as_deref(), Some("motion"));
        assert_eq!(the("Pump").device.state, "unknown");
        assert_eq!(the("Window_1").device.name, "Window_1");
    }

    #[test]
    fn a_press_is_one_command_to_its_item() {
        assert_eq!(
            told("Lamp_Level", Action::Level, Some(60.0)),
            json!({ "method": "POST", "path": "/items/Lamp_Level", "body": "60" })
        );
        // Open at 70 % is closed at 30 % there.
        assert_eq!(told("Blind_Pos", Action::Level, Some(70.0))["body"], "30");
        assert_eq!(told("Blind_Pos", Action::Open, None)["body"], "UP");
        assert_eq!(told("Set", Action::Temperature, Some(19.5))["body"], "19.5");
        assert_eq!(
            told("scene:evening", Action::Run, None)["path"],
            "/rules/evening/runnow"
        );
    }

    #[test]
    fn what_may_open_a_door_without_saying_how_is_only_shown() {
        for id in ["Door_Lock", "Garage_Relay", "Hall_Motion", "Window_1"] {
            assert!(can(&the(id)).is_empty(), "{id}");
        }
        // A garage that moves as a shutter does is known: who asks for it is asked first.
        let garage = the("Garage_Door");
        assert!(garage.device.lets_in() && can(&garage).contains(&Action::Open));
        assert!(!the("Blind_Pos").device.lets_in());
    }

    #[test]
    fn a_name_that_is_an_address_is_nobody() {
        assert!(house().iter().all(|k| !k.device.id.contains('/')));
        assert!(known(&[]).is_empty() && known(&[json!("ok"), Value::Null]).is_empty());
    }
}
