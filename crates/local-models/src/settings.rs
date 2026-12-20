//! The advanced settings, bounded: those of one model and those of the whole service. Nothing set
//! means what LocalAI works out for this machine, which is the recommended value.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use utoipa::ToSchema;

pub const CONTEXT: std::ops::RangeInclusive<u32> = 512..=1_048_576;
pub const GPU_LAYERS: std::ops::RangeInclusive<u32> = 0..=999;
pub const THREADS: std::ops::RangeInclusive<u32> = 1..=256;
pub const PARALLEL: std::ops::RangeInclusive<u32> = 1..=16;
pub const LOADED: std::ops::RangeInclusive<u32> = 1..=20;
pub const IDLE_MINUTES: std::ops::RangeInclusive<u32> = 1..=1440;
pub const MEMORY_PERCENT: std::ops::RangeInclusive<u32> = 50..=99;

/// What the service starts with (deploy/compose/compose.yml).
pub const DEFAULT_LOADED: u32 = 1;
pub const DEFAULT_IDLE_MINUTES: u32 = 15;
pub const DEFAULT_MEMORY_PERCENT: u32 = 90;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = LocalModelSettings)]
pub struct ModelSettings {
    /// How much of a conversation it reads at once, in tokens (512 to 1,048,576).
    pub context: Option<u32>,
    /// Layers of the model on the graphics card (0 to 999); the rest is on the processor.
    pub gpu_layers: Option<u32>,
    /// Processor threads it works with (1 to 256).
    pub threads: Option<u32>,
    /// Requests it answers at the same time (1 to 16).
    pub parallel: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = LocalModelsServiceSettings)]
pub struct ServiceSettings {
    /// Models kept in memory at the same time (1 to 20).
    pub loaded: u32,
    /// Minutes a model stays in memory once nobody uses it (1 to 1440).
    pub idle_minutes: u32,
    /// Share of the memory it may fill before it unloads a model (50 to 99 percent).
    pub memory_percent: u32,
}

impl Default for ServiceSettings {
    fn default() -> Self {
        Self {
            loaded: DEFAULT_LOADED,
            idle_minutes: DEFAULT_IDLE_MINUTES,
            memory_percent: DEFAULT_MEMORY_PERCENT,
        }
    }
}

const PARALLEL_OPTIONS: [&str; 2] = ["parallel:", "n_parallel:"];

fn number(v: &Value) -> Option<u32> {
    v.as_u64().and_then(|n| u32::try_from(n).ok())
}

impl ModelSettings {
    /// The first value out of its bounds.
    pub fn check(&self) -> Result<(), &'static str> {
        for (field, value, bounds) in [
            ("context", self.context, CONTEXT),
            ("gpu_layers", self.gpu_layers, GPU_LAYERS),
            ("threads", self.threads, THREADS),
            ("parallel", self.parallel, PARALLEL),
        ] {
            if value.is_some_and(|v| !bounds.contains(&v)) {
                return Err(field);
            }
        }
        Ok(())
    }

    pub(crate) fn read(config: &Value) -> Self {
        let parallel = config["options"].as_array().into_iter().flatten().find_map(|o| {
            let o = o.as_str()?;
            PARALLEL_OPTIONS
                .iter()
                .find_map(|p| o.strip_prefix(p))?
                .parse()
                .ok()
        });
        Self {
            context: number(&config["context_size"]).filter(|c| *c > 0),
            gpu_layers: number(&config["gpu_layers"]),
            threads: number(&config["threads"]),
            parallel,
        }
    }

    /// What changes in the model's configuration. `null` goes back to what LocalAI works out; its
    /// other options stay.
    pub(crate) fn patch(&self, now: &Value) -> Value {
        let mut options: Vec<Value> = now["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|o| {
                !o.as_str()
                    .is_some_and(|o| PARALLEL_OPTIONS.iter().any(|p| o.starts_with(p)))
            })
            .cloned()
            .collect();
        if let Some(n) = self.parallel {
            options.push(json!(format!("parallel:{n}")));
        }
        let mut out = Map::new();
        out.insert("context_size".into(), json!(self.context));
        out.insert("gpu_layers".into(), json!(self.gpu_layers));
        out.insert("threads".into(), json!(self.threads));
        if !options.is_empty() || now["options"].is_array() {
            out.insert("options".into(), Value::Array(options));
        }
        Value::Object(out)
    }
}

impl ServiceSettings {
    pub fn check(&self) -> Result<(), &'static str> {
        for (field, value, bounds) in [
            ("loaded", self.loaded, LOADED),
            ("idle_minutes", self.idle_minutes, IDLE_MINUTES),
            ("memory_percent", self.memory_percent, MEMORY_PERCENT),
        ] {
            if !bounds.contains(&value) {
                return Err(field);
            }
        }
        Ok(())
    }

    pub(crate) fn read(v: &Value) -> Self {
        let d = Self::default();
        Self {
            loaded: number(&v["max_active_backends"])
                .filter(|n| *n > 0)
                .unwrap_or(d.loaded),
            idle_minutes: v["watchdog_idle_timeout"]
                .as_str()
                .and_then(minutes)
                .unwrap_or(d.idle_minutes),
            memory_percent: v["memory_reclaimer_threshold"]
                .as_f64()
                .map_or(d.memory_percent, |t| (t * 100.0).round().clamp(0.0, 100.0) as u32),
        }
    }

    pub(crate) fn body(&self) -> Value {
        json!({
            "max_active_backends": self.loaded,
            "watchdog_enabled": true,
            "watchdog_idle_enabled": true,
            "watchdog_idle_timeout": format!("{}m", self.idle_minutes),
            "memory_reclaimer_enabled": true,
            "memory_reclaimer_threshold": f64::from(self.memory_percent) / 100.0,
        })
    }
}

/// Whole minutes of a Go duration (`1h30m0s`).
fn minutes(text: &str) -> Option<u32> {
    let (mut total, mut digits) = (0.0, String::new());
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        if c.is_ascii_digit() || c == '.' {
            digits.push(c);
            continue;
        }
        let n: f64 = std::mem::take(&mut digits).parse().ok()?;
        total += match c {
            'h' => n * 60.0,
            'm' if rest.peek() == Some(&'s') => {
                rest.next();
                0.0
            }
            'm' => n,
            's' => n / 60.0,
            _ => return None,
        };
    }
    (digits.is_empty() && total >= 1.0).then_some(total as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_set_comes_back_and_the_other_options_stay() {
        let now = json!({ "name": "m", "options": ["use_jinja:true", "parallel:2"], "threads": 8 });
        let mut s = ModelSettings::read(&now);
        assert_eq!((s.threads, s.parallel, s.context), (Some(8), Some(2), None));
        s.parallel = Some(4);
        s.context = Some(8192);
        s.threads = None;
        assert_eq!(
            s.patch(&now),
            json!({ "context_size": 8192, "gpu_layers": null, "threads": null,
                    "options": ["use_jinja:true", "parallel:4"] })
        );
        s.parallel = None;
        assert_eq!(s.patch(&now)["options"], json!(["use_jinja:true"]));
        assert!(s.patch(&json!({})).get("options").is_none());
    }

    #[test]
    fn values_stay_in_their_bounds() {
        assert!(ModelSettings::default().check().is_ok());
        let s = ModelSettings {
            context: Some(100),
            ..ModelSettings::default()
        };
        assert_eq!(s.check(), Err("context"));
        assert!(ServiceSettings::default().check().is_ok());
        let s = ServiceSettings {
            idle_minutes: 0,
            ..ServiceSettings::default()
        };
        assert_eq!(s.check(), Err("idle_minutes"));
    }

    #[test]
    fn the_service_settings_survive_the_way_there_and_back() {
        let s = ServiceSettings {
            loaded: 3,
            idle_minutes: 90,
            memory_percent: 80,
        };
        assert_eq!(ServiceSettings::read(&s.body()), s);
        for (text, want) in [
            ("15m", Some(15)),
            ("1h30m0s", Some(90)),
            ("90s", Some(1)),
            ("500ms", None),
            ("x", None),
        ] {
            assert_eq!(minutes(text), want, "{text}");
        }
        assert_eq!(ServiceSettings::read(&json!({})), ServiceSettings::default());
    }
}
