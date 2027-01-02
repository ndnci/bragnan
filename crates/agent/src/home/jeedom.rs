// cspell:ignore arrêt arret lecture
//! Jeedom (4.4 and later), by its JSON-RPC API: one address for everything, and the key in the body. An equipment has commands,
//! some that say something and some that do something, and their generic types say what they are about.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::systems::{Ask, Known, Order, Takes, VALUE, cut, number, on_off, yes};
use super::{Action, Kind};

const PATH: &str = "/jeeApi.php";

fn rpc(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": "1", "method": method, "params": params })
}

pub(super) fn asks() -> Vec<Ask> {
    let ask = |method: &str| Ask {
        told: json!({ "method": "POST", "path": PATH, "body": rpc(method, json!({})) }),
        seldom: false,
        spare: false,
    };
    vec![
        ask("eqLogic::all"),
        ask("cmd::all"),
        ask("jeeObject::all").seldom(),
    ]
}

/// An id is a number there, sometimes written as a text.
fn id_of(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.trim().parse().ok())
}

struct Equipment<'a> {
    id: u64,
    name: &'a str,
    commands: Vec<&'a Value>,
}

impl<'a> Equipment<'a> {
    /// The command of this generic type; `n`: of a module with several outlets, which one.
    fn of(&self, generic: &str, n: usize) -> Option<&'a Value> {
        let same = |c: &&&Value| c["generic_type"].as_str() == Some(generic);
        self.commands.iter().filter(same).nth(n).copied()
    }

    fn any(&self, generics: &[&str], n: usize) -> Option<&'a Value> {
        generics.iter().find_map(|g| self.of(g, n))
    }

    fn figure(&self, generics: &[&str], n: usize) -> Option<f64> {
        number(&self.any(generics, n)?["currentValue"])
    }

    fn does(&self, generic: &str, n: usize) -> Option<Order> {
        let id = id_of(&self.of(generic, n)?["id"])?;
        Some(Order::new(
            "POST",
            PATH.into(),
            Some(rpc("cmd::execCmd", json!({ "id": id }))),
        ))
    }

    /// The same with a value, between its own two ends.
    fn slides(&self, generic: &str, n: usize, takes: impl Fn(f64, f64) -> Takes) -> Option<Order> {
        let command = self.of(generic, n)?;
        let id = id_of(&command["id"])?;
        let (least, most) = ends(command);
        let body = rpc(
            "cmd::execCmd",
            json!({ "id": id, "options": { "slider": VALUE } }),
        );
        Some(Order::new("POST", PATH.into(), Some(body)).takes(takes(least, most)))
    }
}

/// Between what a command goes: 0 and 100 where it does not say.
fn ends(command: &Value) -> (f64, f64) {
    let of = |key: &str| number(&command["configuration"][key]);
    match (of("minValue"), of("maxValue")) {
        (least, Some(most)) if least.unwrap_or(0.0) < most => (least.unwrap_or(0.0), most),
        _ => (0.0, 100.0),
    }
}

const SHARE: fn(f64, f64) -> Takes = |none, all| Takes::Percent { none, all };

/// One of the things an equipment does.
fn one(eq: &Equipment, what: &str, n: usize) -> Option<Known> {
    let new = |kind| {
        let id = match n {
            0 => format!("{}:{what}", eq.id),
            n => format!("{}:{what}:{}", eq.id, n + 1),
        };
        let name = match n {
            0 => eq.name.to_owned(),
            n => format!("{} {}", eq.name, n + 1),
        };
        Known::new(id, kind, &name)
    };
    let put = |it: &mut Known, action, order: Option<Order>| {
        if let Some(order) = order {
            it.may(action, order);
        }
    };
    /// What a state is of its whole, in percent.
    fn part(command: Option<&Value>) -> Option<u8> {
        let command = command?;
        let (least, most) = ends(command);
        super::percent(number(&command["currentValue"])? - least, most - least)
    }
    let mut it = match what {
        "light" => {
            let mut it = new(Kind::Light);
            let bright = eq.any(&["LIGHT_BRIGHTNESS", "LIGHT_STATE"], n);
            let state = eq.any(&["LIGHT_STATE_BOOL", "LIGHT_STATE", "LIGHT_BRIGHTNESS"], n);
            if let Some(on) = state.and_then(|s| yes(&s["currentValue"])) {
                it.device.state = on_off(on);
            }
            put(&mut it, Action::On, eq.does("LIGHT_ON", n));
            put(&mut it, Action::Off, eq.does("LIGHT_OFF", n));
            if let Some(slider) = eq.slides("LIGHT_SLIDER", n, SHARE) {
                it.device.level = bright
                    .filter(|b| b["subType"] != "binary")
                    .and_then(|b| part(Some(b)));
                it.may(Action::Level, slider);
            }
            it
        }
        "plug" => {
            let mut it = new(Kind::Switch);
            if let Some(on) = eq.figure(&["ENERGY_STATE"], n) {
                it.device.state = on_off(on > 0.0);
            }
            put(&mut it, Action::On, eq.does("ENERGY_ON", n));
            put(&mut it, Action::Off, eq.does("ENERGY_OFF", n));
            it
        }
        "shutter" => {
            let mut it = new(Kind::Cover);
            it.device.class = Some("shutter".into());
            let state = eq.of("FLAP_STATE", n);
            let level = state
                .filter(|s| s["subType"] != "binary")
                .and_then(|s| part(Some(s)));
            it.device.level = level;
            // 0 is closed; who has it the other way round inverts it in Jeedom.
            let open = level
                .map(|l| l > 0)
                .or_else(|| state.and_then(|s| yes(&s["currentValue"])));
            if let Some(open) = open {
                it.device.state = if open { "open" } else { "closed" }.into();
            }
            put(&mut it, Action::Open, eq.does("FLAP_UP", n));
            put(&mut it, Action::Close, eq.does("FLAP_DOWN", n));
            put(&mut it, Action::Level, eq.slides("FLAP_SLIDER", n, SHARE));
            put(&mut it, Action::Stop, eq.does("FLAP_STOP", n));
            it
        }
        "garage" => {
            let mut it = new(Kind::Cover);
            let gate = eq.of("BARRIER_STATE", n).is_some();
            it.device.class = Some(if gate { "gate" } else { "garage" }.into());
            it.device.state = match eq.figure(&["GARAGE_STATE", "BARRIER_STATE"], n) {
                Some(s) if s == 0.0 => "closed",
                Some(s) if s == 252.0 => "closing",
                Some(s) if s == 254.0 => "opening",
                Some(_) => "open",
                None => "unknown",
            }
            .into();
            // One button that opens when it is closed and closes when it is open is not offered: nobody knows what it will do.
            put(&mut it, Action::Open, eq.does("GB_OPEN", n));
            put(&mut it, Action::Close, eq.does("GB_CLOSE", n));
            it
        }
        "lock" => {
            let mut it = new(Kind::Lock);
            it.device.state = match eq.figure(&["LOCK_STATE"], n) {
                Some(s) if s == 1.0 => "locked",
                Some(s) if s == 0.0 => "unlocked",
                // Some locks have codes of their own.
                _ => "unknown",
            }
            .into();
            put(&mut it, Action::Lock, eq.does("LOCK_CLOSE", n));
            put(&mut it, Action::Unlock, eq.does("LOCK_OPEN", n));
            it
        }
        "heating" => {
            let mut it = new(Kind::Climate);
            it.device.target = eq.figure(&["THERMOSTAT_SETPOINT"], n);
            it.device.current = eq.figure(&["THERMOSTAT_TEMPERATURE"], n);
            let mode = eq
                .of("THERMOSTAT_MODE", n)
                .and_then(|m| m["currentValue"].as_str());
            let off =
                mode.is_some_and(|m| ["off", "arrêt", "arret"].contains(&m.trim().to_lowercase().as_str()));
            it.device.state = if off { "off" } else { "" }.into();
            let unit = eq
                .any(&["THERMOSTAT_SETPOINT", "THERMOSTAT_TEMPERATURE"], n)
                .and_then(|c| c["unite"].as_str())
                .filter(|u| !u.trim().is_empty());
            let set = eq.of("THERMOSTAT_SET_SETPOINT", n);
            let of = |key: &str| set.and_then(|s| number(&s["configuration"][key]));
            // 0 to 100 is what a command has before anybody set it: no house is heated so.
            let most = of("maxValue").filter(|m| *m < 100.0);
            let takes = it.heats(unit, most.and(of("minValue")), most, None);
            put(
                &mut it,
                Action::Temperature,
                eq.slides("THERMOSTAT_SET_SETPOINT", n, |_, _| takes),
            );
            it
        }
        _ => {
            let mut it = new(Kind::MediaPlayer);
            let status = eq.of("MEDIA_STATUS", n).and_then(|s| s["currentValue"].as_str());
            it.device.state = match status.map(str::to_lowercase).as_deref() {
                Some("play" | "playing" | "lecture") => "playing",
                Some("pause" | "paused") => "paused",
                Some("stop" | "stopped" | "idle") => "idle",
                _ => "unknown",
            }
            .into();
            it.device.playing = eq
                .of("MEDIA_TITLE", n)
                .and_then(|t| t["currentValue"].as_str())
                .map(cut)
                .filter(|t| !t.is_empty());
            it.device.level = part(eq.of("VOLUME", n));
            put(&mut it, Action::Play, eq.does("MEDIA_RESUME", n));
            put(&mut it, Action::Pause, eq.does("MEDIA_PAUSE", n));
            put(&mut it, Action::Level, eq.slides("SET_VOLUME", n, SHARE));
            it
        }
    };
    // A state alone is shown too; with neither, there is no such thing in this equipment.
    let known = it.device.state != "unknown" || it.device.target.is_some() || it.device.current.is_some();
    (known || !it.orders.is_empty()).then(|| {
        it.device.room = None;
        it
    })
}

/// The things an equipment does, and the generic types that tell there is one.
const DOES: [(&str, &[&str]); 7] = [
    (
        "light",
        &["LIGHT_ON", "LIGHT_SLIDER", "LIGHT_STATE", "LIGHT_STATE_BOOL"],
    ),
    ("plug", &["ENERGY_ON", "ENERGY_STATE"]),
    ("shutter", &["FLAP_UP", "FLAP_SLIDER", "FLAP_STATE"]),
    (
        "garage",
        &["GB_OPEN", "GB_TOGGLE", "GARAGE_STATE", "BARRIER_STATE"],
    ),
    ("lock", &["LOCK_OPEN", "LOCK_CLOSE", "LOCK_STATE"]),
    ("heating", &["THERMOSTAT_SET_SETPOINT", "THERMOSTAT_SETPOINT"]),
    (
        "media",
        &["MEDIA_RESUME", "MEDIA_PAUSE", "MEDIA_STATUS", "SET_VOLUME"],
    ),
];

/// What a command measures: whether it is a yes or no, its class, and whether its 1 means no.
fn measure(generic: &str) -> Option<(bool, &'static str, bool)> {
    Some(match generic {
        "TEMPERATURE" => (false, "temperature", false),
        "HUMIDITY" => (false, "humidity", false),
        "CO2" => (false, "carbon_dioxide", false),
        "POWER" => (false, "power", false),
        "CONSUMPTION" => (false, "energy", false),
        "BRIGHTNESS" => (false, "illuminance", false),
        "PRESSURE" => (false, "pressure", false),
        "BATTERY" => (false, "battery", false),
        // 1 is the contact that is made: closed.
        "OPENING" => (true, "door", true),
        "OPENING_WINDOW" => (true, "window", true),
        "PRESENCE" => (true, "motion", false),
        "SMOKE" => (true, "smoke", false),
        "WATER_LEAK" | "FLOOD" => (true, "moisture", false),
        "SABOTAGE" => (true, "tamper", false),
        _ => return None,
    })
}

pub(super) fn known(answers: &[Value]) -> Vec<Known> {
    // Nothing at all is said there with the word "ok".
    let none = Vec::new();
    let list = |n: usize| {
        let answer = answers.get(n).map(|a| &a["result"]);
        answer.and_then(Value::as_array).unwrap_or(&none)
    };
    let rooms: HashMap<u64, &str> = list(2)
        .iter()
        .filter_map(|o| Some((id_of(&o["id"])?, o["name"].as_str()?)))
        .collect();
    let mut commands: HashMap<u64, Vec<&Value>> = HashMap::new();
    for command in list(1) {
        if let Some(eq) = id_of(&command["eqLogic_id"]) {
            commands.entry(eq).or_default().push(command);
        }
    }
    let mut all = Vec::new();
    for it in list(0).iter().filter(|e| yes(&e["isEnable"]) != Some(false)) {
        let Some(id) = id_of(&it["id"]) else { continue };
        let eq = Equipment {
            id,
            name: it["name"].as_str().unwrap_or_default(),
            commands: commands.remove(&id).unwrap_or_default(),
        };
        let mut here = Vec::new();
        for (what, signs) in DOES {
            let how_many = signs
                .iter()
                .map(|s| {
                    let same = |c: &&&Value| c["generic_type"].as_str() == Some(s);
                    eq.commands.iter().filter(same).count()
                })
                .max()
                .unwrap_or_default();
            here.extend((0..how_many.min(16)).filter_map(|n| one(&eq, what, n)));
        }
        let measured: Vec<_> = eq
            .commands
            .iter()
            .filter(|c| c["type"] != "action")
            .filter_map(|c| {
                Some((
                    id_of(&c["id"])?,
                    *c,
                    measure(c["generic_type"].as_str().unwrap_or_default())?,
                ))
            })
            .collect();
        let only = here.is_empty() && measured.len() == 1;
        here.extend(measured.into_iter().map(|(id, c, (sign, class, inverted))| {
            let name = match c["name"].as_str().filter(|_| !only) {
                Some(own) => format!("{} · {own}", eq.name),
                None => eq.name.to_owned(),
            };
            let value = &c["currentValue"];
            if sign {
                let on = yes(value).map(|on| on != inverted);
                Known::sign(format!("cmd:{id}"), &name, on, Some(class))
            } else {
                Known::sensor(
                    format!("cmd:{id}"),
                    &name,
                    value,
                    c["unite"].as_str(),
                    Some(class),
                )
            }
        }));
        let room = id_of(&it["object_id"])
            .and_then(|o| rooms.get(&o))
            .map(|name| cut(name).chars().take(80).collect::<String>())
            .filter(|name| !name.is_empty());
        for mut one in here {
            one.device.room.clone_from(&room);
            all.push(one);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn cmd(id: u64, eq: u64, generic: &str, value: Value) -> Value {
        let does = [
            "_ON",
            "_OFF",
            "_UP",
            "_DOWN",
            "_STOP",
            "_SLIDER",
            "_SET_SETPOINT",
            "_OPEN",
            "_CLOSE",
            "_TOGGLE",
        ];
        let action = does.iter().any(|d| generic.ends_with(d));
        json!({ "id": id, "eqLogic_id": eq.to_string(), "generic_type": generic, "name": format!("n{id}"), "unite": "",
            "type": if action { "action" } else { "info" }, "subType": if action { "other" } else { "numeric" },
            "configuration": [], "currentValue": value })
    }

    fn house() -> Vec<Known> {
        let eq = |id: u64, name: &str| json!({ "id": id, "name": name, "object_id": "1", "isEnable": 1 });
        let mut off = eq(9, "Off");
        off["isEnable"] = json!("0");
        let mut state = cmd(6, 2, "FLAP_STATE", json!(99));
        state["configuration"] = json!({ "minValue": "0", "maxValue": "99" });
        let answer = |result: Value| json!({ "jsonrpc": "2.0", "id": "1", "result": result });
        known(&[
            answer(json!([
                eq(1, "Lamp"),
                eq(2, "Shutter"),
                eq(3, "Garage"),
                eq(4, "Door"),
                eq(5, "Heating"),
                eq(6, "Two plugs"),
                eq(7, "Window"),
                off
            ])),
            answer(json!([
                cmd(1, 1, "LIGHT_STATE", json!(40)),
                cmd(2, 1, "LIGHT_ON", Value::Null),
                cmd(3, 1, "LIGHT_OFF", Value::Null),
                cmd(4, 1, "LIGHT_SLIDER", Value::Null),
                state,
                cmd(7, 2, "FLAP_UP", Value::Null),
                cmd(8, 2, "FLAP_DOWN", Value::Null),
                cmd(10, 3, "GARAGE_STATE", json!(0)),
                cmd(11, 3, "GB_TOGGLE", Value::Null),
                cmd(12, 4, "LOCK_STATE", json!("1")),
                cmd(13, 4, "LOCK_OPEN", Value::Null),
                cmd(14, 4, "LOCK_CLOSE", Value::Null),
                cmd(15, 5, "THERMOSTAT_SETPOINT", json!(20.5)),
                cmd(16, 5, "THERMOSTAT_SET_SETPOINT", Value::Null),
                cmd(17, 6, "ENERGY_STATE", json!(1)),
                cmd(18, 6, "ENERGY_STATE", json!(0)),
                cmd(19, 6, "ENERGY_ON", Value::Null),
                cmd(20, 6, "ENERGY_ON", Value::Null),
                cmd(21, 7, "OPENING_WINDOW", json!(0)),
                cmd(22, 9, "LIGHT_ON", Value::Null),
                cmd(23, 1, "TEMPERATURE", json!("")),
            ])),
            answer(json!([{ "id": 1, "name": "Living room" }])),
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
    fn an_equipment_is_what_its_commands_are_about() {
        let lamp = the("1:light").device;
        assert_eq!(
            (lamp.state.as_str(), lamp.level, lamp.name.as_str()),
            ("on", Some(40), "Lamp")
        );
        assert_eq!(lamp.room.as_deref(), Some("Living room"));
        let shutter = the("2:shutter").device;
        assert_eq!((shutter.state.as_str(), shutter.level), ("open", Some(100)));
        assert_eq!(the("4:lock").device.state, "locked");
        let (first, second) = (the("6:plug").device, the("6:plug:2").device);
        assert_eq!((first.state.as_str(), second.state.as_str()), ("on", "off"));
        assert_eq!(second.name, "Two plugs 2");
        // The contact is not made: it is open.
        let window = the("cmd:21").device;
        assert_eq!((window.name.as_str(), window.state.as_str()), ("Window", "on"));
        assert_eq!(the("cmd:23").device.state, "unknown");
        assert!(house().iter().all(|k| !k.device.name.starts_with("Off")));
    }

    #[test]
    fn a_press_runs_one_command_by_its_number() {
        let sent = told("1:light", Action::Level, Some(42.0));
        assert_eq!(sent["path"], "/jeeApi.php");
        assert_eq!(
            sent["body"]["params"],
            json!({ "id": 4, "options": { "slider": 42 } })
        );
        assert_eq!(told("6:plug:2", Action::On, None)["body"]["params"]["id"], 20);
        assert_eq!(told("4:lock", Action::Unlock, None)["body"]["params"]["id"], 13);
        let heating = the("5:heating");
        assert_eq!(
            (heating.device.least, heating.device.most),
            (Some(4.0), Some(35.0))
        );
        let order = &heating.orders[0].1;
        assert!(order.told(Some(21.0)).is_ok() && order.told(Some(80.0)).is_err());
        assert_eq!(order.shown(), "cmd::execCmd 16");
    }

    #[test]
    fn a_button_that_opens_or_closes_is_only_shown() {
        let garage = the("3:garage");
        assert!(garage.orders.is_empty() && garage.device.lets_in());
        assert_eq!(garage.device.state, "closed");
    }

    #[test]
    fn an_empty_house_says_ok() {
        let ok = json!({ "result": "ok" });
        assert!(known(&[ok.clone(), ok.clone(), ok]).is_empty());
    }
}
