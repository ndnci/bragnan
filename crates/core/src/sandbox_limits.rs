//! The limits of the code sandbox an administrator can set (ADR-0133): their names, their variables and what
//! each accepts. The controller, the settings of the instance and the worker that brings them all read this list.

use std::collections::BTreeMap;

/// One limit: its name in the API and in the settings of the instance, its variable, and what it accepts.
#[derive(Debug, Clone, Copy)]
pub struct Limit {
    pub key: &'static str,
    pub variable: &'static str,
    pub min: f64,
    pub max: f64,
    /// Processors are the only ones that take a part of one.
    pub whole: bool,
}

/// Values by their key.
pub type Values = BTreeMap<String, f64>;

const fn whole(key: &'static str, variable: &'static str, min: u32, max: u32) -> Limit {
    Limit {
        key,
        variable,
        min: min as f64,
        max: max as f64,
        whole: true,
    }
}

const fn processors(key: &'static str, variable: &'static str, min: f64, max: f64) -> Limit {
    Limit {
        key,
        variable,
        min,
        max,
        whole: false,
    }
}

pub const LIMITS: [Limit; 14] = [
    whole("runs", "BRAGNAN_SANDBOX_MAX_RUNS", 1, 64),
    whole("run_memory_mb", "BRAGNAN_SANDBOX_MEMORY_MB", 64, 16_384),
    processors("run_cpus", "BRAGNAN_SANDBOX_CPUS", 0.1, 16.0),
    whole("run_pids", "BRAGNAN_SANDBOX_PIDS", 16, 4096),
    whole("run_work_mb", "BRAGNAN_SANDBOX_WORK_MB", 16, 4096),
    whole(
        "browser_memory_mb",
        "BRAGNAN_SANDBOX_BROWSER_MEMORY_MB",
        512,
        16_384,
    ),
    whole("build_memory_mb", "BRAGNAN_SANDBOX_BUILD_MEMORY_MB", 768, 16_384),
    processors("build_cpus", "BRAGNAN_SANDBOX_BUILD_CPUS", 0.5, 16.0),
    whole("build_work_mb", "BRAGNAN_SANDBOX_BUILD_WORK_MB", 512, 8192),
    whole("workshops", "BRAGNAN_SANDBOX_WORKSHOP_MAX", 1, 64),
    whole(
        "workshop_memory_mb",
        "BRAGNAN_SANDBOX_WORKSHOP_MEMORY_MB",
        512,
        65_536,
    ),
    processors("workshop_cpus", "BRAGNAN_SANDBOX_WORKSHOP_CPUS", 0.5, 64.0),
    whole(
        "workshop_disk_mb",
        "BRAGNAN_SANDBOX_WORKSHOP_DISK_MB",
        256,
        1_048_576,
    ),
    whole(
        "workshop_keep_free_mb",
        "BRAGNAN_SANDBOX_WORKSHOP_KEEP_FREE_MB",
        512,
        1_048_576,
    ),
];

impl Limit {
    pub fn named(key: &str) -> Option<&'static Self> {
        LIMITS.iter().find(|l| l.key == key)
    }

    pub fn accepts(&self, value: f64) -> bool {
        value.is_finite() && value >= self.min && value <= self.max && (!self.whole || value.fract() == 0.0)
    }
}

/// The limits `var` sets, by their key; the variable of the first one that is out of range.
pub fn read(var: impl Fn(&str) -> Option<String>) -> Result<Values, &'static str> {
    let mut values = Values::new();
    for l in &LIMITS {
        let Some(said) = var(l.variable).filter(|v| !v.trim().is_empty()) else {
            continue;
        };
        let value = said.trim().parse::<f64>().ok().filter(|v| l.accepts(*v));
        values.insert(l.key.into(), value.ok_or(l.variable)?);
    }
    Ok(values)
}
