//! The homes of a person from a terminal (ADR-0309): how their devices are, and what a press does; the systems each gathers,
//! how its devices are arranged, and who opens it. The devices of a widget are read and commanded here too.

use anyhow::{Context as _, Result, bail, ensure};
use reqwest::Method;
use serde_json::{Value, json};

use crate::ask;
use crate::pages::who;
use crate::show::{clean, short};
use crate::things::{Out, pick, rows, tail, text};
use bragnan_paired::http::{Client, part};

const HOMES: &str = "/api/v1/homes";
/// The devices of one connection, for widgets made before there were homes (ADR-0306).
const CONNECTION: &str = "/api/v1/home";
/// The ready-made APIs that are a system of a home (`System` of `crates/agent/src/home/systems.rs`).
const SYSTEMS: [&str; 5] = ["homeassistant", "openhab", "jeedom", "homey", "hubitat"];
const APIS: &str = "/api/v1/apis";

fn at(id: &str) -> String {
    format!("{HOMES}/{}", part(id))
}

/// A home, by its name, its id or the end of it; without one, the first.
async fn one(client: &mut Client, said: Option<&str>) -> Result<Value> {
    let all = client.get(HOMES).await?;
    match said {
        Some(said) => pick(rows(&all), said, "id", "name").cloned(),
        None => rows(&all)
            .first()
            .cloned()
            .context("no home here: make one with bragnan home add <name>, or on the web, in Home"),
    }
}

pub async fn list(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get(HOMES).await?;
    let table = rows(&all)
        .iter()
        .map(|h| {
            let systems = rows(&h["hubs"]).iter().map(|s| text(s, "name"));
            vec![
                tail(text(h, "id")),
                match text(h, "owner") {
                    "" => "you".into(),
                    owner => short(owner, 24),
                },
                text(h, "role").to_owned(),
                short(&systems.collect::<Vec<_>>().join(", "), 40),
                short(text(h, "name"), 60),
            ]
        })
        .collect();
    out.list(
        &all,
        &["ID", "OF", "YOU MAY", "SYSTEMS", "NAME"],
        table,
        "No home here. Make one: bragnan home add <name>, then bragnan home connect <api>",
    );
    Ok(())
}

/// How its devices are, by room. `all`: those that are hidden too, for who arranges them.
pub async fn show(
    client: &mut Client,
    said: Option<&str>,
    search: Option<&str>,
    all: bool,
    out: Out,
) -> Result<()> {
    let home = one(client, said).await?;
    let more = if all { "?all=true" } else { "" };
    let mut read = client
        .get(&format!("{}/devices{more}", at(text(&home, "id"))))
        .await?;
    let words = search.unwrap_or_default().to_lowercase();
    if let Some(devices) = read["devices"].as_array_mut() {
        devices.retain(|d| {
            let said = format!("{} {}", text(d, "name"), text(d, "room")).to_lowercase();
            words.split_whitespace().all(|w| said.contains(w))
        });
        devices.sort_by_cached_key(|d| {
            let room = text(d, "room").to_lowercase();
            (room.is_empty(), room, text(d, "name").to_lowercase())
        });
    }
    let table = rows(&read["devices"])
        .iter()
        .map(|d| {
            vec![
                short(text(d, "room"), 24),
                short(text(d, "name"), 40),
                short(&device_says(d), 40),
                clean(text(d, "id")),
            ]
        })
        .collect();
    out.list(
        &read,
        &["ROOM", "NAME", "NOW", "ID"],
        table,
        "No device here. Connect a system: bragnan home connect <api>",
    );
    for hub in rows(&read["hubs"]) {
        let problem = text(hub, "problem");
        if !problem.is_empty() {
            eprintln!("{}: {}", clean(text(hub, "name")), home_problem(problem));
        }
    }
    Ok(())
}

pub async fn add(client: &mut Client, name: &str, out: Out) -> Result<()> {
    let home = client.post(HOMES, &json!({ "name": name })).await?;
    out.done(
        &home,
        &format!(
            "Made “{}”. Connect its system: bragnan home connect <api>",
            clean(text(&home, "name"))
        ),
    );
    Ok(())
}

pub async fn rename(client: &mut Client, said: &str, name: &str, out: Out) -> Result<()> {
    let home = one(client, Some(said)).await?;
    let now = client
        .call(
            Method::PATCH,
            &at(text(&home, "id")),
            Some(&json!({ "name": name })),
        )
        .await?;
    out.done(&now, &format!("It is called “{}”.", clean(text(&now, "name"))));
    Ok(())
}

/// Deletes one of theirs, or leaves one that somebody opened to them.
pub async fn remove(client: &mut Client, said: &str, leave: bool, yes: bool, out: Out) -> Result<()> {
    let home = one(client, Some(said)).await?;
    let name = clean(text(&home, "name"));
    let own = text(&home, "role") == "own";
    ensure!(
        own != leave,
        "{}",
        if own {
            "this home is yours: bragnan home remove deletes it"
        } else {
            "this home is somebody else's: bragnan home leave takes it off your list"
        }
    );
    let what = if leave {
        format!("Leave “{name}”? The systems you connected to it leave with you.")
    } else {
        format!(
            "Delete “{name}”, with its names, its rooms and the people let in? Nothing changes in the real home."
        )
    };
    ensure!(yes || ask::sure(&what)?, "nothing was done");
    let path = at(text(&home, "id"));
    client
        .delete(&if leave { format!("{path}/mine") } else { path })
        .await?;
    let done = if leave { "left" } else { "deleted" };
    out.done(&json!({ done: home["id"] }), &format!("“{name}” is {done}."));
    Ok(())
}

/// Adds a system to a home, with a connection of theirs; without one, those that can be added.
pub async fn connect(client: &mut Client, api: Option<&str>, to: Option<&str>, out: Out) -> Result<()> {
    let apis = client.get(APIS).await?;
    let systems = rows(&apis)
        .iter()
        .filter(|a| SYSTEMS.contains(&text(&a["setup"], "service")))
        .cloned()
        .collect::<Vec<_>>();
    let none = "No system of a home is connected to your account. Connect one on the web, in Home: Home Assistant, openHAB, Jeedom, Homey or Hubitat.";
    let Some(api) = api else {
        let table = systems
            .iter()
            .map(|a| vec![tail(text(a, "id")), short(text(a, "name"), 60)])
            .collect();
        out.list(&json!(systems), &["ID", "NAME"], table, none);
        return Ok(());
    };
    ensure!(!systems.is_empty(), "{none}");
    let system = pick(&systems, api, "id", "name")?;
    let home = one(client, to).await?;
    let now = client
        .post(
            &format!("{}/hubs", at(text(&home, "id"))),
            &json!({ "connection_id": system["id"] }),
        )
        .await?;
    out.done(
        &now,
        &format!(
            "{} is in “{}”: whoever opens this home sees its devices.",
            clean(text(system, "name")),
            clean(text(&now, "name"))
        ),
    );
    Ok(())
}

pub async fn disconnect(
    client: &mut Client,
    system: &str,
    from: Option<&str>,
    yes: bool,
    out: Out,
) -> Result<()> {
    let home = one(client, from).await?;
    let hub = pick(rows(&home["hubs"]), system, "connection_id", "name")?;
    let name = clean(text(hub, "name"));
    ensure!(
        yes || ask::sure(&format!(
            "Take {name} off “{}”? Its devices leave this home, with the names and rooms they have there.",
            clean(text(&home, "name"))
        ))?,
        "nothing was done"
    );
    client
        .delete(&format!("{}/hubs/{}", at(text(&home, "id")), hub["number"]))
        .await?;
    out.done(hub, &format!("{name} is off this home."));
    Ok(())
}

/// How a device is shown in its home: what is not said stays as it is.
#[derive(Default)]
pub struct Shown {
    /// Empty: its own name again.
    pub name: Option<String>,
    /// Empty: the room its system says.
    pub room: Option<String>,
    pub hidden: Option<bool>,
}

pub async fn arrange(
    client: &mut Client,
    device: &str,
    of: Option<&str>,
    shown: Shown,
    out: Out,
) -> Result<()> {
    let home = one(client, of).await?;
    let path = format!("{}/devices", at(text(&home, "id")));
    let read = client.get(&format!("{path}?all=true")).await?;
    let device = pick(rows(&read["devices"]), device, "id", "name")?;
    // What this home says now: nothing when it is as the system says.
    let kept = |name: &str, own: &str| {
        (!device[own].is_null())
            .then(|| text(device, name).to_owned())
            .filter(|v| !v.is_empty())
    };
    let said = |new: Option<String>, was: Option<String>| match new {
        Some(new) => Some(new.trim().to_owned()).filter(|n| !n.is_empty()),
        None => was,
    };
    let body = json!({
        "device": device["id"],
        "name": said(shown.name, kept("name", "own_name")),
        "room": said(shown.room, kept("room", "own_room")),
        "hidden": shown.hidden.unwrap_or(device["hidden"] == true),
    });
    client.put(&path, &body).await?;
    out.done(&body, &format!("“{}” is arranged.", clean(text(device, "name"))));
    Ok(())
}

/// Who opens it, and who it can be opened to.
pub async fn shares(client: &mut Client, said: Option<&str>, out: Out) -> Result<()> {
    let home = one(client, said).await?;
    let all = client.get(&format!("{}/shares", at(text(&home, "id")))).await?;
    let line = |one: &Value| {
        let kind = if text(one, "workspace_id").is_empty() {
            "person"
        } else {
            "space"
        };
        let may = match text(one, "role") {
            "" => "-",
            role => role,
        };
        vec![
            tail(text(one, "who")),
            kind.to_owned(),
            may.to_owned(),
            short(text(one, "name"), 60),
        ]
    };
    let table = who(&all["shares"])
        .iter()
        .chain(&who(&all["candidates"]))
        .map(line)
        .collect();
    out.list(
        &all,
        &["ID", "KIND", "MAY", "NAME"],
        table,
        "Nobody to let in yet: a home is opened to the people of your shared spaces.",
    );
    Ok(())
}

/// Lets somebody in, changes what they may do, or closes it to them (`role` is `none`).
pub async fn share(client: &mut Client, with: &str, said: Option<&str>, role: &str, out: Out) -> Result<()> {
    let home = one(client, said).await?;
    let path = format!("{}/shares", at(text(&home, "id")));
    let all = client.get(&path).await?;
    let mut known = who(&all["shares"]);
    if role != "none" {
        known.extend(who(&all["candidates"]));
    }
    let them = pick(&known, with, "who", "name")?;
    let (name, home) = (short(text(them, "name"), 60), clean(text(&home, "name")));
    if role == "none" {
        client
            .delete(&format!("{path}/{}", part(text(them, "id"))))
            .await?;
        out.done(them, &format!("“{home}” is closed to {name}."));
        return Ok(());
    }
    let asked = json!({
        "user_id": them["user_id"],
        "workspace_id": them["workspace_id"],
        "role": role,
    });
    let now = client.put(&path, &asked).await?;
    out.done(&now, &format!("{name} can {role} “{home}”."));
    Ok(())
}

/// Where the devices of a widget are read.
pub struct Place {
    devices: String,
    command: String,
}

impl Place {
    fn home(id: &str) -> Self {
        let at = at(id);
        Self {
            devices: format!("{at}/devices"),
            command: format!("{at}/command"),
        }
    }

    /// Of a widget: a home, or a Home Assistant connected before there were homes.
    pub fn of(config: &Value) -> Self {
        match text(config, "home_id") {
            "" => {
                let at = format!("{CONNECTION}/{}", part(text(config, "connection_id")));
                Self {
                    command: format!("{at}/command"),
                    devices: at,
                }
            }
            id => Self::home(id),
        }
    }

    /// The devices a widget shows, as they are now.
    pub async fn read(&self, client: &mut Client, config: &Value) -> Result<Value> {
        let ids = rows(&config["devices"])
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(",");
        client
            .get(&format!("{}?devices={}", self.devices, part(&ids)))
            .await
    }
}

/// Commands a device of a home.
pub async fn press(
    client: &mut Client,
    device: &str,
    act: &str,
    of: Option<&str>,
    yes: bool,
    out: Out,
) -> Result<()> {
    command(act)?;
    let home = one(client, of).await?;
    ensure!(
        text(&home, "role") != "see",
        "you see this home, and do not command it: whoever manages it can change that"
    );
    let place = Place::home(text(&home, "id"));
    let read = client.get(&place.devices).await?;
    act_on(client, &place, &read, device, act, yes, out).await
}

/// Does what is typed to one of the devices that were read.
pub async fn act_on(
    client: &mut Client,
    place: &Place,
    read: &Value,
    device: &str,
    act: &str,
    yes: bool,
    out: Out,
) -> Result<()> {
    let mut body = command(act)?;
    let problem = text(read, "problem");
    ensure!(problem.is_empty(), "{}", home_problem(problem));
    ensure!(
        read["commands"] != false,
        "your connection to this home only reads: let it change things on the web, in My Bragnan, APIs"
    );
    let device = match pick(rows(&read["devices"]), device, "id", "name") {
        Ok(device) => device,
        // It may be of a system that does not answer now.
        Err(e) => match rows(&read["hubs"])
            .iter()
            .find(|h| !text(h, "problem").is_empty())
        {
            Some(hub) => bail!(
                "{e}. {}: {}",
                clean(text(hub, "name")),
                home_problem(text(hub, "problem"))
            ),
            None => return Err(e),
        },
    };
    let name = clean(text(device, "name"));
    if !yes && lets_in(device, text(&body, "action")) {
        ensure!(
            ask::sure(&format!("“{name}”: {act}? Whoever is there can come in."))?,
            "nothing was done"
        );
    }
    body["device"] = device["id"].clone();
    let did = client.post(&place.command, &body).await?;
    let problem = text(&did, "problem");
    ensure!(
        problem.is_empty(),
        "“{name}” did not do it: {}",
        match text(&did, "said") {
            "" => home_problem(problem),
            why => clean(why),
        }
    );
    out.done(&did, &format!("“{name}”: {}.", clean(act.trim())));
    Ok(())
}

/// The devices that can be put on a page, with what its widget says of where they are: those of their first home, or of the
/// Home Assistant they connected.
pub async fn to_choose(client: &mut Client) -> Result<(&'static str, String, Value)> {
    // An older server has no homes, and an administrator can turn them off.
    let homes = client.get(HOMES).await.unwrap_or_default();
    if let Some(home) = rows(&homes).iter().find(|h| !rows(&h["hubs"]).is_empty()) {
        let id = text(home, "id").to_owned();
        let read = client.get(&Place::home(&id).devices).await?;
        return Ok(("home_id", id, read));
    }
    let apis = client.get(APIS).await?;
    let id = rows(&apis)
        .iter()
        .find(|a| text(&a["setup"], "service") == "homeassistant")
        .map(|a| text(a, "id").to_owned())
        .context("no home is connected: connect it on the web, in Home")?;
    let read = client.get(&format!("{CONNECTION}/{}", part(&id))).await?;
    let problem = text(&read, "problem");
    ensure!(problem.is_empty(), "{}", home_problem(problem));
    Ok(("connection_id", id, read))
}

/// What a device of a home is at: `on, 60 %`, `heat, 19.5 °C, set to 20 °C`.
pub fn device_says(device: &Value) -> String {
    let unit = text(device, "unit");
    let with = |n: &Value| format!("{n} {unit}").trim_end().to_owned();
    let state = text(device, "state").replace('_', " ");
    let mut says = match text(device, "kind") {
        // When it was last pressed says nothing of it.
        "scene" | "button" if state != "unavailable" => vec!["ready".to_owned()],
        "sensor" => vec![format!("{state} {unit}").trim_end().to_owned()],
        _ => vec![state],
    };
    if device["level"].as_u64().is_some_and(|n| n > 0) {
        says.push(format!("{} %", device["level"]));
    }
    if device["current"].is_number() {
        says.push(with(&device["current"]));
    }
    if device["target"].is_number() {
        says.push(format!("set to {}", with(&device["target"])));
    }
    says.join(", ")
}

/// Why a home says nothing.
pub fn home_problem(code: &str) -> String {
    match code {
        "no_connection" => "the devices of somebody else's home".into(),
        "unreachable" | "timeout" => "its system does not answer".into(),
        other => format!("not read: {}", other.replace('_', " ")),
    }
}

/// What is asked of a device, as it is typed: `off`, `40%`, `20.5` degrees.
fn command(said: &str) -> Result<Value> {
    let said = said.trim();
    if let Some(level) = said.strip_suffix('%') {
        let level: u8 = level
            .trim()
            .parse()
            .ok()
            .filter(|n| *n <= 100)
            .context("a level goes from 0% to 100%")?;
        return Ok(json!({ "action": "level", "value": level }));
    }
    if let Ok(degrees) = said.parse::<f64>() {
        ensure!(
            degrees.is_finite(),
            "a temperature is a number of degrees, such as 20.5"
        );
        return Ok(json!({ "action": "temperature", "value": degrees }));
    }
    ensure!(
        [
            "on", "off", "open", "close", "stop", "lock", "unlock", "run", "play", "pause"
        ]
        .contains(&said),
        "“{}” is not something a device does: on, off, open, close, stop, lock, unlock, run, play, pause, a level \
         such as 40% or degrees such as 20.5",
        clean(said)
    );
    Ok(json!({ "action": said }))
}

/// What lets somebody in, which is asked first as on a page.
fn lets_in(device: &Value, action: &str) -> bool {
    action == "unlock"
        || (text(device, "kind") == "cover"
            && ["garage", "door", "gate"].contains(&text(device, "class"))
            && matches!(action, "open" | "level"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_asked_of_a_device_is_read_as_it_is_typed() {
        for (typed, read) in [
            ("off", json!({ "action": "off" })),
            (" 40% ", json!({ "action": "level", "value": 40 })),
            ("20.5", json!({ "action": "temperature", "value": 20.5 })),
        ] {
            assert_eq!(command(typed).ok(), Some(read), "{typed}");
        }
        for wrong in ["140%", "-1%", "explode", "", "inf"] {
            assert!(command(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn what_lets_somebody_in_is_asked_first() {
        let cover = |class: &str| json!({ "kind": "cover", "class": class });
        assert!(lets_in(&json!({ "kind": "lock" }), "unlock"));
        assert!(lets_in(&cover("garage"), "open") && lets_in(&cover("gate"), "level"));
        assert!(!lets_in(&json!({ "kind": "lock" }), "lock"));
        assert!(!lets_in(&cover("shutter"), "open") && !lets_in(&cover("garage"), "close"));
    }

    #[test]
    fn a_widget_says_where_its_devices_are() {
        let of_home = Place::of(&json!({ "home_id": "h1" }));
        assert_eq!(of_home.devices, "/api/v1/homes/h1/devices");
        assert_eq!(of_home.command, "/api/v1/homes/h1/command");
        let before = Place::of(&json!({ "connection_id": "c1" }));
        assert_eq!(before.devices, "/api/v1/home/c1");
        assert_eq!(before.command, "/api/v1/home/c1/command");
    }
}
