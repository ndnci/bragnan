//! The devices of a home (ADR-0306, ADR-0309): their lights, their shutters, their heating, as the systems of that home know
//! them.
//!
//! - It is read and commanded through the connection that a person made in their APIs, with their key, which never leaves the
//!   server. Somebody else sees or commands a home only once they were let in (`bragnan_homes`).
//! - A device is commanded when a person presses, or by the assistant when they ask it to, through its tools, which ask
//!   (`crate::tools::homes`, ADR-0310); never by itself. A connection that only reads commands nothing.
//! - What can be asked is a short list, for the kinds of devices that are known: never any other service of Home Assistant.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bragnan_apis::store::{self, Connection};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{AuditEntry, db_err};
use bragnan_homes::{self as homes, Arranged, Hub, Role};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::live::Live;
use crate::policy::{self, Decision};
use crate::tools::apis;

mod homey;
mod hubitat;
mod jeedom;
mod openhab;
mod systems;

pub use systems::System;

/// A home of thousands of entities says more than what is read of another API.
const MOST_BYTES: usize = 8 * 1024 * 1024;
/// A system that does not answer does not keep the others of its home waiting.
const PATIENCE: Duration = Duration::from_secs(12);

/// The rooms of Home Assistant, which its states do not tell: `[["Kitchen", ["light.kitchen"]]]`.
const ROOMS: &str = "[{% for a in areas() %}{{ [area_name(a), area_entities(a)] | tojson }}{{ ',' if not loop.last }}{% endfor %}]";
/// A device seldom changes room, and the question is a heavy one for a small computer.
const ROOMS_KEPT: Duration = Duration::from_secs(600);
/// Systems whose rooms are remembered.
const MOST_ROOMS: usize = 500;

/// The room of each device of a system.
type Rooms = Arc<HashMap<String, String>>;
static KNOWN_ROOMS: LazyLock<Mutex<HashMap<Uuid, (Instant, Rooms)>>> = LazyLock::new(Mutex::default);

/// What a device is: the domain of its entity. What is not here is not shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = HomeDeviceKind)]
pub enum Kind {
    Light,
    Switch,
    Fan,
    Humidifier,
    Cover,
    Valve,
    Lock,
    Climate,
    MediaPlayer,
    Scene,
    Script,
    Button,
    Sensor,
    BinarySensor,
    Person,
}

impl Kind {
    fn of(id: &str) -> Option<(Self, &str)> {
        let (domain, rest) = id.split_once('.')?;
        let kind = match domain {
            "light" => Self::Light,
            "switch" | "input_boolean" => Self::Switch,
            "fan" => Self::Fan,
            "humidifier" => Self::Humidifier,
            "cover" => Self::Cover,
            "valve" => Self::Valve,
            "lock" => Self::Lock,
            "climate" => Self::Climate,
            "media_player" => Self::MediaPlayer,
            "scene" => Self::Scene,
            "script" => Self::Script,
            "button" | "input_button" => Self::Button,
            "sensor" | "number" | "input_number" => Self::Sensor,
            "binary_sensor" => Self::BinarySensor,
            "person" => Self::Person,
            _ => return None,
        };
        let named = (1..=200).contains(&rest.len())
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        named.then_some((kind, domain))
    }
}

/// What a person can ask of a device. `level` and `temperature` come with a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = HomeAction)]
pub enum Action {
    On,
    Off,
    /// How bright, how open, how fast or how loud, in percent.
    Level,
    Open,
    Close,
    Stop,
    Lock,
    Unlock,
    Temperature,
    /// A scene, a script or a button.
    Run,
    Play,
    Pause,
}

impl Action {
    pub const ALL: [Self; 12] = [
        Self::On,
        Self::Off,
        Self::Level,
        Self::Open,
        Self::Close,
        Self::Stop,
        Self::Lock,
        Self::Unlock,
        Self::Temperature,
        Self::Run,
        Self::Play,
        Self::Pause,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
            Self::Level => "level",
            Self::Open => "open",
            Self::Close => "close",
            Self::Stop => "stop",
            Self::Lock => "lock",
            Self::Unlock => "unlock",
            Self::Temperature => "temperature",
            Self::Run => "run",
            Self::Play => "play",
            Self::Pause => "pause",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.as_str() == word)
    }
}

/// Who commands a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// The person, who pressed.
    Person,
    /// The assistant, for this request of theirs.
    Assistant(Uuid),
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
#[schema(as = HomeDevice)]
pub struct Device {
    /// `light.kitchen`
    pub id: String,
    pub kind: Kind,
    /// The name it has in its system, or the one it was given in its home.
    pub name: String,
    /// Where it is, for a device of a home that says it.
    pub room: Option<String>,
    /// How its system calls it, when its home gave it another name.
    pub own_name: Option<String>,
    /// Where its system says it is, when its home says where: empty when its system says nothing of it.
    pub own_room: Option<String>,
    /// Only who arranges the home sees it.
    pub hidden: bool,
    /// As Home Assistant says it: `on`, `closing`, `21.4`, `unavailable`.
    pub state: String,
    pub unit: Option<String>,
    /// What it measures or opens: `temperature`, `garage`, `motion`.
    pub class: Option<String>,
    /// In percent, when it has one.
    pub level: Option<u8>,
    /// Of a heating: what it is now, what was asked, and between what it can be set.
    pub current: Option<f64>,
    pub target: Option<f64>,
    pub least: Option<f64>,
    pub most: Option<f64>,
    pub step: Option<f64>,
    /// What is played.
    pub playing: Option<String>,
    /// It wants a code: it is commanded in Home Assistant.
    pub code: bool,
    /// What can be asked of it now.
    pub can: Vec<Action>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, ToSchema)]
pub struct Home {
    /// Nothing: nobody asked, or it could not be read.
    pub devices: Option<Vec<Device>>,
    /// This connection may command, and not only read.
    pub commands: bool,
    /// Why there is nothing: the codes of `LiveView`, or `not_a_home`.
    pub problem: Option<String>,
}

/// A system of a home, as it answered now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct HubState {
    /// Its number in the home.
    pub number: i16,
    pub name: String,
    /// Why nothing of it is shown: the codes of `LiveView`, or `not_a_home`.
    pub problem: Option<String>,
}

/// What a home has now, all its systems together.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct HomeDevices {
    /// Their ids start with the number of their system: `1/light.kitchen`. What the caller can ask of each is in `can`.
    pub devices: Vec<Device>,
    pub hubs: Vec<HubState>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, ToSchema)]
pub struct Commanded {
    /// Why it was not done: the codes of `LiveView`, or `read_only`.
    pub problem: Option<String>,
    /// What Home Assistant said of it.
    pub said: Option<String>,
}

// The `supported_features` of Home Assistant that matter here (`homeassistant/components/*/const.py`).
const FAN_SPEED: u64 = 1;
const COVER: [(u64, Action); 4] = [
    (1, Action::Open),
    (2, Action::Close),
    (4, Action::Level),
    (8, Action::Stop),
];
const CLIMATE_TARGET: u64 = 1;
const CLIMATE_OFF: u64 = 128;
const CLIMATE_ON: u64 = 256;
const MEDIA_PAUSE: u64 = 1;
const MEDIA_VOLUME: u64 = 4;
const MEDIA_ON: u64 = 128;
const MEDIA_OFF: u64 = 256;
const MEDIA_PLAY: u64 = 16_384;

/// A part of a whole, in percent.
fn percent(part: f64, whole: f64) -> Option<u8> {
    let of = (part / whole * 100.0).round();
    // Between 0 and 100: nothing is lost.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    (part.is_finite()).then(|| of.clamp(0.0, 100.0) as u8)
}

/// What covers a window or moves air: the other covers let somebody in.
const ONLY_COVERS: [&str; 7] = [
    "awning", "blind", "curtain", "damper", "shade", "shutter", "window",
];

impl Device {
    /// Whether opening it lets somebody in: a garage, a door, a gate, and what opens without saying what it is.
    pub fn lets_in(&self) -> bool {
        self.kind == Kind::Cover && !self.class.as_deref().is_some_and(|c| ONLY_COVERS.contains(&c))
    }

    /// A state of Home Assistant; nothing for what is not shown on a page.
    fn read(state: &Value) -> Option<Self> {
        let id = state["entity_id"].as_str()?;
        let (kind, _) = Kind::of(id)?;
        let has = &state["attributes"];
        let word = |key: &str| {
            has[key]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(200).collect::<String>())
        };
        let number = |key: &str| has[key].as_f64().filter(|n| n.is_finite());
        let features = has["supported_features"].as_u64().unwrap_or_default();
        let is = |bit: u64| features & bit != 0;
        let now: String = state["state"].as_str()?.chars().take(200).collect();
        let level = match kind {
            Kind::Light => number("brightness").and_then(|b| percent(b, 255.0)),
            Kind::Fan => number("percentage").and_then(|p| percent(p, 100.0)),
            Kind::Cover | Kind::Valve => number("current_position").and_then(|p| percent(p, 100.0)),
            Kind::MediaPlayer => number("volume_level").and_then(|v| percent(v, 1.0)),
            _ => None,
        };
        let code = kind == Kind::Lock && word("code_format").is_some();
        let mut can = Vec::new();
        let mut may = |action: Action, if_so: bool| {
            if if_so {
                can.push(action);
            }
        };
        match kind {
            Kind::Light => {
                may(Action::On, true);
                may(Action::Off, true);
                let dims = has["supported_color_modes"].as_array().is_some_and(|modes| {
                    modes
                        .iter()
                        .filter_map(Value::as_str)
                        .any(|m| m != "onoff" && m != "unknown")
                });
                may(Action::Level, dims);
            }
            Kind::Switch | Kind::Humidifier => {
                may(Action::On, true);
                may(Action::Off, true);
            }
            Kind::Fan => {
                may(Action::On, true);
                may(Action::Off, true);
                may(Action::Level, is(FAN_SPEED));
            }
            Kind::Cover | Kind::Valve => {
                for (bit, action) in COVER {
                    may(action, is(bit));
                }
            }
            Kind::Lock => {
                may(Action::Lock, !code);
                may(Action::Unlock, !code);
            }
            Kind::Climate => {
                may(Action::On, is(CLIMATE_ON));
                may(Action::Off, is(CLIMATE_OFF));
                may(
                    Action::Temperature,
                    is(CLIMATE_TARGET) && number("temperature").is_some(),
                );
            }
            Kind::MediaPlayer => {
                may(Action::Play, is(MEDIA_PLAY));
                may(Action::Pause, is(MEDIA_PAUSE));
                may(Action::Level, is(MEDIA_VOLUME));
                may(Action::On, is(MEDIA_ON));
                may(Action::Off, is(MEDIA_OFF));
            }
            Kind::Scene | Kind::Script | Kind::Button => may(Action::Run, true),
            Kind::Sensor | Kind::BinarySensor | Kind::Person => {}
        }
        if now == "unavailable" {
            can.clear();
        }
        let warms = kind == Kind::Climate;
        let of_heating = |key: &str| warms.then(|| number(key)).flatten();
        Some(Self {
            name: word("friendly_name").unwrap_or_else(|| id.to_owned()),
            room: None,
            own_name: None,
            own_room: None,
            hidden: false,
            unit: word(if warms {
                "temperature_unit"
            } else {
                "unit_of_measurement"
            }),
            class: word("device_class"),
            level,
            current: of_heating("current_temperature"),
            target: of_heating("temperature"),
            least: of_heating("min_temp"),
            most: of_heating("max_temp"),
            step: of_heating("target_temp_step"),
            playing: (kind == Kind::MediaPlayer).then(|| word("media_title")).flatten(),
            code,
            can,
            id: id.to_owned(),
            kind,
            state: now,
        })
    }

    /// As a home shows it: with its room, and what was said of it there.
    fn placed(mut self, hub: i16, rooms: &Rooms, said: &HashMap<&str, &Arranged>, commands: bool) -> Self {
        self.room = rooms.get(&self.id).cloned().or(self.room);
        self.id = format!("{hub}/{}", self.id);
        if let Some(said) = said.get(self.id.as_str()) {
            if let Some(name) = &said.name {
                self.own_name = Some(std::mem::replace(&mut self.name, name.clone()));
            }
            if let Some(room) = &said.room {
                self.own_room = Some(self.room.replace(room.clone()).unwrap_or_default());
            }
            self.hidden = said.hidden;
        }
        if !commands {
            self.can.clear();
        }
        self
    }
}

/// The room of each device, from what Home Assistant says of its areas.
fn rooms_in(areas: &Value) -> HashMap<String, String> {
    let mut all = HashMap::new();
    for area in areas.as_array().into_iter().flatten() {
        let Some(name) = area[0].as_str().map(str::trim).filter(|n| !n.is_empty()) else {
            continue;
        };
        let name: String = name.chars().take(80).collect();
        for id in area[1].as_array().into_iter().flatten().filter_map(Value::as_str) {
            all.insert(id.to_owned(), name.clone());
        }
    }
    all
}

/// The service of Home Assistant that does it, and what it is given. Nothing when such a device does not do that.
fn call(id: &str, action: Action, value: Option<f64>) -> Result<(String, Value), Error> {
    let wrong = || Error::field("action", "invalid");
    let (kind, domain) = Kind::of(id).ok_or_else(|| Error::field("device", "invalid"))?;
    let (service, more) = match (kind, action) {
        (
            Kind::Light | Kind::Switch | Kind::Fan | Kind::Humidifier | Kind::Climate | Kind::MediaPlayer,
            Action::On,
        ) => ("turn_on", None),
        (
            Kind::Light | Kind::Switch | Kind::Fan | Kind::Humidifier | Kind::Climate | Kind::MediaPlayer,
            Action::Off,
        ) => ("turn_off", None),
        (Kind::Light, Action::Level) => ("turn_on", Some("brightness_pct")),
        (Kind::Fan, Action::Level) => ("set_percentage", Some("percentage")),
        (Kind::Cover, Action::Level) => ("set_cover_position", Some("position")),
        (Kind::Valve, Action::Level) => ("set_valve_position", Some("position")),
        (Kind::MediaPlayer, Action::Level) => ("volume_set", Some("volume_level")),
        (Kind::Cover, Action::Open) => ("open_cover", None),
        (Kind::Cover, Action::Close) => ("close_cover", None),
        (Kind::Cover, Action::Stop) => ("stop_cover", None),
        (Kind::Valve, Action::Open) => ("open_valve", None),
        (Kind::Valve, Action::Close) => ("close_valve", None),
        (Kind::Valve, Action::Stop) => ("stop_valve", None),
        (Kind::Lock, Action::Lock) => ("lock", None),
        (Kind::Lock, Action::Unlock) => ("unlock", None),
        (Kind::Climate, Action::Temperature) => ("set_temperature", Some("temperature")),
        (Kind::Scene | Kind::Script, Action::Run) => ("turn_on", None),
        (Kind::Button, Action::Run) => ("press", None),
        (Kind::MediaPlayer, Action::Play) => ("media_play", None),
        (Kind::MediaPlayer, Action::Pause) => ("media_pause", None),
        _ => return Err(wrong()),
    };
    let mut body = json!({ "entity_id": id });
    if let Some(key) = more {
        let value = value.ok_or_else(|| Error::field("value", "required"))?;
        let within = if action == Action::Level {
            0.0..=100.0
        } else {
            -100.0..=500.0
        };
        if !within.contains(&value) {
            return Err(Error::field("value", "invalid"));
        }
        body[key] = match (key, action) {
            ("volume_level", _) => json!(value / 100.0),
            (_, Action::Level) => json!(percent(value, 100.0)),
            _ => json!(value),
        };
    }
    Ok((format!("/services/{domain}/{service}"), body))
}

/// A connection to a system whose devices are known.
pub fn is_home(c: &Connection) -> bool {
    System::of(c).is_some()
}

impl Live<'_> {
    /// The connection of the caller, and why it gives nothing.
    async fn home_of(
        &self,
        id: Uuid,
        tool: &'static crate::tools::ToolDef,
    ) -> Result<Result<Connection, String>, Error> {
        let mut tx = self.db.scoped(self.scope).await?;
        let denied = matches!(
            policy::decide(&mut tx, self.scope, tool).await?,
            Decision::Deny(_)
        );
        let connection = match store::get(&mut tx, id).await {
            Ok(c) => Some(c),
            Err(e) if e.kind == ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        tx.commit().await.map_err(db_err)?;
        Ok(match connection {
            _ if denied => Err("not_allowed".into()),
            None => Err("no_connection".into()),
            Some(c) if !is_home(&c) => Err("not_a_home".into()),
            Some(c) => Ok(c),
        })
    }

    /// The devices of a home; with `only`, these ones, in this order.
    pub async fn home(&self, connection: Uuid, only: Option<&[String]>) -> Result<Home, Error> {
        let c = match self.home_of(connection, &apis::READ_DEF).await? {
            Ok(c) => c,
            Err(problem) => {
                return Ok(Home {
                    problem: Some(problem),
                    ..Home::default()
                });
            }
        };
        let commands = c.allow_changes;
        if let Some(system) = System::of(&c).filter(|s| *s != System::HomeAssistant) {
            return Ok(match self.of_system(&c, system).await? {
                Err(problem) => Home {
                    commands,
                    problem: Some(problem),
                    devices: None,
                },
                Ok(all) => Home {
                    commands,
                    problem: None,
                    devices: Some(among(all, only)),
                },
            });
        }
        let told = json!({ "method": "GET", "path": "/states" });
        let read = self.asked_up_to(&c, &told, "GET /states", MOST_BYTES).await?;
        Ok(match read {
            Err((problem, _)) => Home {
                commands,
                problem: Some(problem),
                devices: None,
            },
            Ok(answer) => Home {
                commands,
                problem: None,
                devices: Some(chosen(&answer, only)),
            },
        })
    }

    /// Asks a device for something: what the person presses is their agreement.
    pub async fn command(
        &self,
        connection: Uuid,
        device: &str,
        action: Action,
        value: Option<f64>,
    ) -> Result<Commanded, Error> {
        self.asked_of(*self, connection, device, action, value, By::Person)
            .await
    }

    /// The same, through the connection of `owner`: who let the caller in, or the caller.
    async fn asked_of(
        &self,
        owner: Live<'_>,
        connection: Uuid,
        device: &str,
        action: Action,
        value: Option<f64>,
        by: By,
    ) -> Result<Commanded, Error> {
        let not = |problem: String, said: Option<String>| Commanded {
            problem: Some(problem),
            said,
        };
        let c = match owner.home_of(connection, &apis::WRITE_DEF).await? {
            Ok(c) => c,
            Err(problem) => return Ok(not(problem, None)),
        };
        let (asks, told) = match System::of(&c) {
            Some(system) if system != System::HomeAssistant => {
                match owner.order_of(&c, system, device, action).await? {
                    Ok(order) => (order.shown(), order.told(value)?),
                    Err(problem) => return Ok(not(problem, None)),
                }
            }
            _ => {
                let (path, body) = call(device, action, value)?;
                let told = json!({ "method": "POST", "path": path, "body": body });
                (path, told)
            }
        };
        let sent = owner.sent(&c, &told).await?;
        let mut tx = self.db.scoped(self.scope).await?;
        let entry = AuditEntry {
            tenant_id: Some(self.scope.tenant_id),
            actor_type: match by {
                By::Person => "user",
                By::Assistant(_) => "agent",
            },
            actor_id: Some(self.scope.user_id),
            action: "home.commanded",
            target_type: Some("api"),
            target_id: Some(c.id.to_string()),
            outcome: if sent.is_ok() { "success" } else { "failure" },
            ip: None,
            request_id: None,
            metadata: match by {
                By::Person => json!({ "api": c.slug, "device": device, "asks": asks }),
                By::Assistant(run) => {
                    json!({ "api": c.slug, "device": device, "asks": asks, "run_id": run })
                }
            },
        };
        bragnan_db::audit(&mut tx, entry).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(match sent {
            Ok(()) => Commanded::default(),
            Err((problem, said)) => not(problem, said),
        })
    }

    /// What every system of a home says of its devices, for who may open it. With `only`, these ones, in this order; without
    /// it, all of them by their names, and with `all` also those that are hidden, for who arranges them.
    pub async fn devices(
        &self,
        home: Uuid,
        only: Option<&[String]>,
        all: bool,
    ) -> Result<HomeDevices, Error> {
        let mut tx = self.db.scoped(self.scope).await?;
        let role = homes::role(&mut tx, home).await?;
        let hubs = homes::hubs(&mut tx, home).await?;
        let arranged = homes::arranged(&mut tx, home).await?;
        tx.commit().await.map_err(db_err)?;
        let said: HashMap<&str, &Arranged> = arranged.iter().map(|a| (a.device.as_str(), a)).collect();
        // The systems that have none of them are not asked.
        let wanted = |hub: &Hub| {
            only.is_none_or(|ids| {
                ids.iter()
                    .any(|id| homes::device_of(id).is_some_and(|(n, _)| n == hub.number))
            })
        };
        let asked = hubs.iter().filter(|h| wanted(h)).map(|hub| async move {
            let owner = Live {
                scope: hub.owner(self.scope.tenant_id),
                ..*self
            };
            let read = async {
                let read = owner.home(hub.connection_id, None).await?;
                let rooms = match &read.devices {
                    Some(_) => owner.rooms(hub.connection_id).await?,
                    None => Rooms::default(),
                };
                Ok::<_, Error>((read, rooms))
            };
            match tokio::time::timeout(PATIENCE, read).await {
                Ok(read) => read.map(|read| (hub, read)),
                Err(_) => {
                    let read = Home {
                        problem: Some("unreachable".into()),
                        ..Home::default()
                    };
                    Ok((hub, (read, Rooms::default())))
                }
            }
        });
        let mut devices = Vec::new();
        let mut states = Vec::new();
        for answer in futures_util::future::join_all(asked).await {
            let (hub, (read, rooms)) = answer?;
            let commands = read.commands && role >= Role::Command;
            states.push(HubState {
                number: hub.number,
                name: hub.name.clone(),
                problem: read.problem,
            });
            let placed = read.devices.unwrap_or_default().into_iter();
            devices.extend(placed.map(|d| d.placed(hub.number, &rooms, &said, commands)));
        }
        let devices = match only {
            Some(only) => {
                let mut by_id: HashMap<String, Device> =
                    devices.into_iter().map(|d| (d.id.clone(), d)).collect();
                only.iter().filter_map(|id| by_id.remove(id)).collect()
            }
            None => {
                devices.retain(|d| !d.hidden || (all && role >= Role::Manage));
                devices.sort_by_cached_key(|d| d.name.to_lowercase());
                devices
            }
        };
        Ok(HomeDevices {
            devices,
            hubs: states,
        })
    }

    /// Asks a device of a home for something, for who may command it. What they press is their agreement; the assistant asked
    /// for it before, when it has to.
    pub async fn command_device(
        &self,
        home: Uuid,
        device: &str,
        action: Action,
        value: Option<f64>,
        by: By,
    ) -> Result<Commanded, Error> {
        let (number, own) = homes::device_of(device).ok_or_else(|| Error::field("device", "invalid"))?;
        let mut tx = self.db.scoped(self.scope).await?;
        homes::at_least(&mut tx, home, Role::Command).await?;
        let hubs = homes::hubs(&mut tx, home).await?;
        tx.commit().await.map_err(db_err)?;
        let hub = hubs
            .iter()
            .find(|h| h.number == number)
            .ok_or_else(|| Error::field("device", "invalid"))?;
        let owner = Live {
            scope: hub.owner(self.scope.tenant_id),
            ..*self
        };
        self.asked_of(owner, hub.connection_id, own, action, value, by)
            .await
    }

    /// The rooms of a system; none when it does not tell them, which only a key of an administrator of Home Assistant reads.
    async fn rooms(&self, connection: Uuid) -> Result<Rooms, Error> {
        let fresh = |kept: &(Instant, Rooms)| kept.0.elapsed() < ROOMS_KEPT;
        {
            let known = KNOWN_ROOMS.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(kept) = known.get(&connection).filter(|k| fresh(k)) {
                return Ok(kept.1.clone());
            }
        }
        let Ok(c) = self.home_of(connection, &apis::READ_DEF).await? else {
            return Ok(Rooms::default());
        };
        // The others say the room of each device with it.
        if System::of(&c) != Some(System::HomeAssistant) {
            return Ok(Rooms::default());
        }
        let told = json!({ "method": "POST", "path": "/template", "body": { "template": ROOMS } });
        let read = self.asked_up_to(&c, &told, "POST /template", MOST_BYTES).await?;
        let rooms = Arc::new(read.map(|areas| rooms_in(&areas)).unwrap_or_default());
        let mut known = KNOWN_ROOMS.lock().unwrap_or_else(PoisonError::into_inner);
        if known.len() >= MOST_ROOMS {
            known.retain(|_, k| fresh(k));
            if known.len() >= MOST_ROOMS {
                known.clear();
            }
        }
        known.insert(connection, (Instant::now(), rooms.clone()));
        Ok(rooms)
    }
}

/// All of them by their names, or these ones, in this order.
fn among(mut all: Vec<Device>, only: Option<&[String]>) -> Vec<Device> {
    let Some(only) = only else {
        all.sort_by_cached_key(|d| d.name.to_lowercase());
        return all;
    };
    let mut by_id: HashMap<String, Device> = all.into_iter().map(|d| (d.id.clone(), d)).collect();
    only.iter().filter_map(|id| by_id.remove(id)).collect()
}

/// What is shown of every state of a home.
fn chosen(states: &Value, only: Option<&[String]>) -> Vec<Device> {
    let all = states.as_array().map(Vec::as_slice).unwrap_or_default();
    match only {
        Some(only) => only
            .iter()
            .filter_map(|id| all.iter().find(|s| s["entity_id"].as_str() == Some(id)))
            .filter_map(Device::read)
            .collect(),
        None => {
            let mut all: Vec<Device> = all.iter().filter_map(Device::read).collect();
            all.sort_by_cached_key(|d| d.name.to_lowercase());
            all
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn states() -> Value {
        json!([
            { "entity_id": "light.kitchen", "state": "on", "attributes": {
                "friendly_name": "Kitchen", "brightness": 128, "supported_color_modes": ["color_temp"] } },
            { "entity_id": "light.cellar", "state": "off", "attributes": {
                "friendly_name": "Cellar", "supported_color_modes": ["onoff"] } },
            { "entity_id": "cover.shutter", "state": "open", "attributes": {
                "friendly_name": "Shutter", "current_position": 40, "supported_features": 15, "device_class": "shutter" } },
            { "entity_id": "cover.garage", "state": "closed", "attributes": {
                "friendly_name": "Garage", "supported_features": 3, "device_class": "garage" } },
            { "entity_id": "climate.living", "state": "heat", "attributes": {
                "friendly_name": "Heating", "temperature": 20.5, "current_temperature": 19, "min_temp": 7, "max_temp": 30,
                "target_temp_step": 0.5, "supported_features": 385 } },
            { "entity_id": "lock.front", "state": "locked", "attributes": { "friendly_name": "Front door", "code_format": null } },
            { "entity_id": "lock.shed", "state": "locked", "attributes": { "friendly_name": "Shed", "code_format": "^\\d{4}$" } },
            { "entity_id": "media_player.radio", "state": "playing", "attributes": {
                "friendly_name": "Radio", "media_title": "The news", "volume_level": 0.3, "supported_features": 16389 } },
            { "entity_id": "switch.pump", "state": "unavailable", "attributes": { "friendly_name": "Pump" } },
            { "entity_id": "sensor.outside", "state": "4.2", "attributes": {
                "friendly_name": "Outside", "unit_of_measurement": "°C", "device_class": "temperature" } },
            { "entity_id": "update.core", "state": "off", "attributes": {} },
            { "entity_id": "automation.night", "state": "on", "attributes": {} },
            { "entity_id": "scene.evening", "state": "unknown", "attributes": {} },
        ])
    }

    fn one(id: &str) -> Device {
        chosen(&states(), Some(&[id.to_owned()])).pop().unwrap()
    }

    #[test]
    fn a_device_says_what_it_is_and_what_can_be_asked_of_it() {
        let kitchen = one("light.kitchen");
        assert_eq!((kitchen.level, kitchen.name.as_str()), (Some(50), "Kitchen"));
        assert_eq!(kitchen.can, [Action::On, Action::Off, Action::Level]);
        assert_eq!(one("light.cellar").can, [Action::On, Action::Off]);
        assert_eq!(one("cover.garage").can, [Action::Open, Action::Close]);
        assert_eq!(one("cover.shutter").level, Some(40));
        let heating = one("climate.living");
        assert_eq!((heating.target, heating.current), (Some(20.5), Some(19.0)));
        assert_eq!(heating.can, [Action::On, Action::Off, Action::Temperature]);
        let radio = one("media_player.radio");
        assert_eq!(radio.can, [Action::Play, Action::Pause, Action::Level]);
        assert_eq!(
            (radio.playing.as_deref(), radio.level),
            (Some("The news"), Some(30))
        );
        // Without a name, its own; never pressed yet, it still can be.
        let evening = one("scene.evening");
        assert_eq!((evening.name.as_str(), evening.can.len()), ("scene.evening", 1));
    }

    #[test]
    fn what_does_not_answer_or_wants_a_code_is_not_commanded() {
        assert!(one("switch.pump").can.is_empty());
        let shed = one("lock.shed");
        assert!(shed.code && shed.can.is_empty());
        assert_eq!(one("lock.front").can, [Action::Lock, Action::Unlock]);
        assert!(one("sensor.outside").can.is_empty());
    }

    #[test]
    fn only_the_devices_that_are_known_are_offered_by_their_names() {
        let all = chosen(&states(), None);
        assert_eq!(all.len(), 11);
        assert!(
            all.iter()
                .all(|d| !d.id.starts_with("update.") && !d.id.starts_with("automation."))
        );
        assert_eq!(all[0].name, "Cellar");
        let two = [
            "scene.evening".to_owned(),
            "light.gone".to_owned(),
            "light.cellar".to_owned(),
        ];
        let two: Vec<String> = chosen(&states(), Some(&two)).into_iter().map(|d| d.id).collect();
        assert_eq!(two, ["scene.evening", "light.cellar"]);
    }

    #[test]
    fn a_home_says_where_a_device_is_and_how_it_is_called_there() {
        let rooms: Rooms = Arc::new(rooms_in(&json!([
            ["Kitchen", ["light.kitchen", "sensor.outside"]],
            [" ", ["light.cellar"]],
            [null, ["lock.front"]],
            "nonsense"
        ])));
        assert_eq!(rooms.len(), 2);
        let arranged = [
            Arranged {
                device: "2/light.kitchen".into(),
                name: Some("Worktop".into()),
                room: Some("Downstairs".into()),
                hidden: true,
            },
            // The same id in another system.
            Arranged {
                device: "1/light.kitchen".into(),
                name: Some("Another".into()),
                ..Arranged::default()
            },
        ];
        let said: HashMap<&str, &Arranged> = arranged.iter().map(|a| (a.device.as_str(), a)).collect();
        let worktop = one("light.kitchen").placed(2, &rooms, &said, true);
        assert_eq!(
            (worktop.id.as_str(), worktop.name.as_str()),
            ("2/light.kitchen", "Worktop")
        );
        assert_eq!(worktop.own_name.as_deref(), Some("Kitchen"));
        assert_eq!(
            (worktop.room.as_deref(), worktop.own_room.as_deref()),
            (Some("Downstairs"), Some("Kitchen"))
        );
        assert!(worktop.hidden && !worktop.can.is_empty());
        // Somebody who may only look is offered nothing to press.
        let cellar = one("light.cellar").placed(2, &rooms, &said, false);
        assert_eq!((cellar.room, cellar.own_name, cellar.can.len()), (None, None, 0));
    }

    #[test]
    fn a_press_is_one_service_of_home_assistant() {
        let asked = |id: &str, action, value| call(id, action, value).unwrap();
        assert_eq!(
            asked("light.kitchen", Action::Level, Some(35.0)),
            (
                "/services/light/turn_on".into(),
                json!({ "entity_id": "light.kitchen", "brightness_pct": 35 })
            )
        );
        assert_eq!(
            asked("input_boolean.guests", Action::Off, None).0,
            "/services/input_boolean/turn_off"
        );
        assert_eq!(
            asked("media_player.radio", Action::Level, Some(30.0)).1["volume_level"],
            0.3
        );
        assert_eq!(
            asked("climate.living", Action::Temperature, Some(20.5)).1["temperature"],
            20.5
        );
        assert_eq!(
            asked("button.bell", Action::Run, None).0,
            "/services/button/press"
        );
    }

    #[test]
    fn nothing_else_can_be_asked() {
        for (id, action, value) in [
            ("homeassistant.restart", Action::Run, None),
            ("light.kitchen/../../homeassistant/restart", Action::On, None),
            ("light.Kitchen", Action::On, None),
            ("light", Action::On, None),
            ("light.", Action::On, None),
            ("light.kitchen", Action::Unlock, None),
            ("sensor.outside", Action::On, None),
            ("light.kitchen", Action::Level, None),
            ("light.kitchen", Action::Level, Some(101.0)),
            ("light.kitchen", Action::Level, Some(f64::NAN)),
        ] {
            assert!(call(id, action, value).is_err(), "{id} {action:?} {value:?}");
        }
    }
}
