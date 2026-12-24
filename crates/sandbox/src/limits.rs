//! The limits of the sandbox: what each is worth, who decided it, and what this server recommends (ADR-0133).
//!
//! A limit is, in this order: what the environment of the controller sets, for whoever runs the server; what an
//! administrator chose in the app, which the worker brings; what follows the server ([`crate::fit`]). One that
//! changes applies to what starts next: nothing that is open is stopped.

use std::sync::{Arc, Mutex, PoisonError};

pub use bragnan_core::sandbox_limits::{LIMITS, Limit, Values};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

use crate::fit::{self, Machine};
use crate::runner::Settings;

/// What this server is given when nobody chose.
fn recommended(l: &Limit, m: Machine) -> f64 {
    let fit = fit::limits(m);
    match l.key {
        "runs" => fit.runs as f64,
        "run_memory_mb" => 512.0,
        "run_cpus" => 1.0,
        "run_pids" => 128.0,
        "run_work_mb" => 256.0,
        "browser_memory_mb" => fit.browser_memory_mb as f64,
        "build_memory_mb" => fit.build_memory_mb as f64,
        "build_cpus" => fit.build_cpus,
        "build_work_mb" => 1024.0,
        "workshops" => fit.workshops as f64,
        "workshop_memory_mb" => fit.workshop_memory_mb as f64,
        "workshop_cpus" => fit.workshop_cpus,
        "workshop_disk_mb" => 4096.0,
        _ => 5120.0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// It follows the server.
    Auto,
    /// An administrator chose it in the app.
    App,
    /// The environment of the controller sets it: the app cannot change it.
    Environment,
}

/// A limit as administrators see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub key: String,
    pub value: f64,
    pub source: Source,
    pub recommended: f64,
    pub min: f64,
    pub max: f64,
}

/// The server and its limits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub memory_mb: i64,
    pub cpus: f64,
    pub limits: Vec<State>,
}

/// Who decided what.
#[derive(Debug, Clone, Default)]
pub struct Decided {
    machine: Option<Machine>,
    fixed: Values,
    chosen: Values,
}

impl Decided {
    /// Reads what the environment sets, through `var`; refused when out of range.
    pub fn read(machine: Machine, var: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let mut fixed = bragnan_core::sandbox_limits::read(var)
            .map_err(|variable| format!("{variable} is out of range"))?;
        // Older Compose files passed a number for each: one that changes nothing is not a choice.
        let m = machine.or_unknown();
        fixed.retain(|key, value| Limit::named(key).is_some_and(|l| recommended(l, m) != *value));
        Ok(Self {
            machine: Some(machine),
            fixed,
            chosen: Values::new(),
        })
    }

    fn machine(&self) -> Machine {
        self.machine
            .unwrap_or(Machine {
                memory_mb: 0,
                cpus: 0.0,
            })
            .or_unknown()
    }

    /// What an administrator chose, all of it: what is not there follows the server again. Nothing changes when
    /// one of them is refused; its key is returned.
    pub fn choose(&mut self, chosen: Values) -> Result<(), String> {
        for (key, value) in &chosen {
            // A newer Bragnan may know a limit this controller does not have: it is left out.
            if Limit::named(key).is_some_and(|l| !l.accepts(*value)) {
                return Err(key.clone());
            }
        }
        self.chosen = chosen
            .into_iter()
            .filter(|(k, _)| Limit::named(k).is_some())
            .collect();
        Ok(())
    }

    fn of(&self, l: &Limit) -> (f64, Source) {
        let (value, source) = match (self.fixed.get(l.key), self.chosen.get(l.key)) {
            (Some(v), _) => (*v, Source::Environment),
            (None, Some(v)) => (*v, Source::App),
            (None, None) => (recommended(l, self.machine()), Source::Auto),
        };
        // The engine refuses a container more processors than the server has.
        let value = if l.whole {
            value
        } else {
            fit::cpus(value, self.machine())
        };
        (value, source)
    }

    pub fn value(&self, key: &str) -> f64 {
        Limit::named(key).map_or(0.0, |l| self.of(l).0)
    }

    /// What this server could take of a limit counted in whole things.
    pub fn recommended(&self, key: &str) -> u32 {
        Limit::named(key).map_or(0, |l| recommended(l, self.machine()) as u32)
    }

    /// A number of things, or of megabytes.
    pub fn whole(&self, key: &str) -> i64 {
        self.value(key) as i64
    }

    pub fn report(&self) -> Report {
        let m = self.machine();
        Report {
            memory_mb: m.memory_mb,
            cpus: m.cpus,
            limits: LIMITS
                .iter()
                .map(|l| {
                    let (value, source) = self.of(l);
                    State {
                        key: l.key.into(),
                        value,
                        source,
                        recommended: recommended(l, m),
                        min: l.min,
                        max: if l.whole { l.max } else { l.max.min(m.cpus) },
                    }
                })
                .collect(),
        }
    }

    /// The settings of what starts next.
    pub fn applied(&self, to: &Settings) -> Settings {
        let nano = |key| (self.value(key) * 1e9) as i64;
        let mut s = to.clone();
        s.memory_bytes = self.whole("run_memory_mb") << 20;
        s.nano_cpus = nano("run_cpus");
        s.pids = self.whole("run_pids");
        s.work_bytes = self.whole("run_work_mb") << 20;
        if let Some(b) = &mut s.browser {
            b.memory_bytes = self.whole("browser_memory_mb") << 20;
        }
        if let Some(b) = &mut s.builds {
            b.memory_bytes = self.whole("build_memory_mb") << 20;
            b.nano_cpus = nano("build_cpus");
            b.work_bytes = self.whole("build_work_mb") << 20;
        }
        if let Some(w) = &mut s.workshop {
            w.memory_bytes = self.whole("workshop_memory_mb") << 20;
            w.nano_cpus = nano("workshop_cpus");
            w.home_bytes = self.value("workshop_disk_mb") as u64 * (1 << 20);
            w.keep_free_bytes = self.value("workshop_keep_free_mb") as u64 * (1 << 20);
        }
        s
    }
}

/// Places for what may be open at the same time, whose number can change.
#[derive(Debug)]
pub struct Places {
    free: Arc<Semaphore>,
    count: Mutex<usize>,
}

impl Places {
    pub fn new(count: usize) -> Self {
        Self {
            free: Arc::new(Semaphore::new(count)),
            count: Mutex::new(count),
        }
    }

    pub fn semaphore(&self) -> &Arc<Semaphore> {
        &self.free
    }

    pub fn count(&self) -> usize {
        *self.count.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn available(&self) -> usize {
        self.free.available_permits()
    }

    /// More places are there at once. With fewer, those taken are given up as they come back: nothing is
    /// stopped, and nothing starts before their number is right.
    pub fn resize(&self, to: usize) {
        let mut count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        if to > *count {
            self.free.add_permits(to - *count);
        } else {
            let over = *count - to;
            let taken = over - self.free.forget_permits(over);
            if let Ok(taken @ 1..) = u32::try_from(taken) {
                let free = self.free.clone();
                tokio::spawn(async move {
                    if let Ok(back) = free.acquire_many(taken).await {
                        back.forget();
                    }
                });
            }
        }
        *count = to;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const USUAL: Machine = Machine {
        memory_mb: 7864,
        cpus: 4.0,
    };

    fn decided(env: &[(&str, &str)]) -> Decided {
        Decided::read(USUAL, |name| {
            env.iter().find(|(k, _)| *k == name).map(|(_, v)| (*v).to_owned())
        })
        .unwrap_or_default()
    }

    fn state(d: &Decided, key: &str) -> State {
        d.report().limits.into_iter().find(|l| l.key == key).unwrap()
    }

    #[test]
    fn the_environment_wins_then_the_app_then_the_server() {
        let mut d = decided(&[("BRAGNAN_SANDBOX_MAX_RUNS", "3")]);
        d.choose([("runs".to_owned(), 6.0), ("workshops".to_owned(), 5.0)].into())
            .unwrap();
        assert_eq!(
            (state(&d, "runs").value, state(&d, "runs").source),
            (3.0, Source::Environment)
        );
        let workshops = state(&d, "workshops");
        assert_eq!((workshops.value, workshops.source), (5.0, Source::App));
        assert_eq!(workshops.recommended, 2.0);
        // What is no longer chosen follows the server again.
        d.choose(Values::new()).unwrap();
        assert_eq!(state(&d, "workshops").source, Source::Auto);
        assert_eq!(d.whole("workshops"), 2);
    }

    #[test]
    fn the_numbers_older_compose_files_passed_are_no_choice() {
        let mut d = decided(&[
            ("BRAGNAN_SANDBOX_MEMORY_MB", "512"),
            ("BRAGNAN_SANDBOX_CPUS", "1"),
            ("BRAGNAN_SANDBOX_WORKSHOP_DISK_MB", "4096"),
        ]);
        assert!(d.report().limits.iter().all(|l| l.source == Source::Auto));
        d.choose([("run_memory_mb".to_owned(), 1024.0)].into()).unwrap();
        assert_eq!(d.whole("run_memory_mb"), 1024);
    }

    #[test]
    fn what_is_out_of_range_changes_nothing() {
        let mut d = decided(&[]);
        d.choose([("runs".to_owned(), 4.0)].into()).unwrap();
        for (key, value) in [("runs", 0.0), ("runs", 2.5), ("run_memory_mb", f64::NAN)] {
            assert_eq!(d.choose([(key.to_owned(), value)].into()), Err(key.to_owned()));
        }
        assert_eq!(d.whole("runs"), 4);
        // One this controller does not know is left out, never refused.
        d.choose([("of_tomorrow".to_owned(), 1.0)].into()).unwrap();
        let bad = |name: &str| (name == "BRAGNAN_SANDBOX_CPUS").then(|| "many".to_owned());
        assert!(Decided::read(USUAL, bad).is_err());
    }

    #[test]
    fn processors_are_never_more_than_the_server_has() {
        let mut d = decided(&[]);
        d.choose([("workshop_cpus".to_owned(), 16.0)].into()).unwrap();
        assert_eq!(d.value("workshop_cpus"), 4.0);
        assert_eq!(state(&d, "workshop_cpus").max, 4.0);
    }

    #[test]
    fn what_is_recommended_is_always_accepted() {
        for (memory_mb, cpus) in [(0, 0.0), (1900, 1.0), (7864, 4.0), (128_000, 32.0)] {
            let d = Decided::read(Machine { memory_mb, cpus }, |_| None).unwrap();
            for l in d.report().limits {
                assert!(Limit::named(&l.key).unwrap().accepts(l.recommended), "{}", l.key);
            }
        }
    }

    #[tokio::test]
    async fn fewer_places_wait_for_those_that_are_taken() {
        let places = Places::new(3);
        let take = || places.semaphore().clone().try_acquire_owned();
        let (a, b) = (take().unwrap(), take().unwrap());
        places.resize(1);
        tokio::task::yield_now().await;
        assert!(take().is_err(), "two are still open, for one place");
        drop(a);
        tokio::task::yield_now().await;
        assert!(take().is_err());
        drop(b);
        tokio::task::yield_now().await;
        let one = take().unwrap();
        assert!(take().is_err());
        places.resize(2);
        assert!(take().is_ok());
        drop(one);
        assert_eq!((places.count(), places.available()), (2, 2));
    }
}
