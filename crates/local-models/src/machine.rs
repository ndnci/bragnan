//! Whether this server can run a model: what it needs against what the machine has.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Space that stays free on the disk after a download (the database may share it).
const SPARE_DISK_MB: u64 = 2 * 1024;
/// Memory left to the rest of the machine.
const SPARE_MEMORY_MB: u64 = 512;

/// What a model needs, estimated from the size of its files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Needs {
    pub memory_mb: u64,
    /// Its files, and room for its engine.
    pub disk_mb: u64,
    /// A graphics card, whatever the memory.
    pub gpu: bool,
    /// Minutes instead of seconds without one.
    pub slow_without_gpu: bool,
}

/// What the machine offers the models service.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
#[schema(as = LocalModelsMachine)]
pub struct Machine {
    pub cores: u32,
    /// Memory the service may use.
    pub memory_mb: u64,
    /// The graphics card, when the service can use one.
    pub gpu: Option<String>,
    /// Its memory, all cards together.
    pub gpu_memory_mb: u64,
    /// Free space where the models go, when it can be read.
    pub disk_free_mb: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = LocalModelRating)]
pub enum Rating {
    /// Runs well.
    Suited,
    /// Runs, slowly or with little memory left.
    Limited,
    /// Cannot run here: not downloaded.
    CannotRun,
}

/// Why, with the figures the sentence needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = LocalModelReason)]
pub struct Reason {
    /// `gpu_fits`, `memory_fits`, `gpu_shared` (part of it on the graphics card), `memory_tight`,
    /// `memory_low`, `cpu_slow`, `cpu_few`, `gpu_needed` or `disk_low`.
    pub code: String,
    pub needed_mb: Option<u64>,
    pub available_mb: Option<u64>,
}

impl Reason {
    fn figures(code: &str, needed: u64, available: u64) -> Self {
        Self {
            code: code.into(),
            needed_mb: Some(needed),
            available_mb: Some(available),
        }
    }

    fn plain(code: &str) -> Self {
        Self {
            code: code.into(),
            needed_mb: None,
            available_mb: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = LocalModelAssessment)]
pub struct Assessment {
    pub rating: Rating,
    pub reasons: Vec<Reason>,
}

impl Machine {
    /// How well this machine runs a model. A model that is installed already has its place on the
    /// disk.
    pub fn assess(&self, needs: &Needs, installed: bool) -> Assessment {
        let mut rating = Rating::Suited;
        let mut reasons = Vec::new();
        let on_gpu = self.gpu.is_some() && self.gpu_memory_mb >= needs.memory_mb;
        let usable = self.memory_mb.saturating_sub(SPARE_MEMORY_MB);
        if on_gpu {
            reasons.push(Reason::figures("gpu_fits", needs.memory_mb, self.gpu_memory_mb));
        } else if needs.gpu {
            rating = Rating::CannotRun;
            reasons.push(if self.gpu.is_some() {
                Reason::figures("gpu_needed", needs.memory_mb, self.gpu_memory_mb)
            } else {
                Reason::plain("gpu_needed")
            });
        } else if usable + self.gpu_memory_mb < needs.memory_mb {
            rating = Rating::CannotRun;
            reasons.push(Reason::figures(
                "memory_low",
                needs.memory_mb,
                usable + self.gpu_memory_mb,
            ));
        } else {
            if self.gpu.is_some() && self.gpu_memory_mb > 0 {
                rating = Rating::Limited;
                reasons.push(Reason::figures("gpu_shared", needs.memory_mb, self.gpu_memory_mb));
            }
            if usable / 10 * 7 < needs.memory_mb.saturating_sub(self.gpu_memory_mb) {
                rating = Rating::Limited;
                reasons.push(Reason::figures("memory_tight", needs.memory_mb, usable));
            } else if reasons.is_empty() {
                reasons.push(Reason::figures("memory_fits", needs.memory_mb, usable));
            }
            if needs.slow_without_gpu && self.gpu.is_none() {
                rating = Rating::Limited;
                reasons.push(Reason::plain("cpu_slow"));
            }
            if self.cores < 4 {
                rating = Rating::Limited;
                reasons.push(Reason::figures("cpu_few", 4, u64::from(self.cores)));
            }
        }
        if !installed
            && let Some(free) = self.disk_free_mb
            && free < needs.disk_mb + SPARE_DISK_MB
        {
            rating = Rating::CannotRun;
            reasons.push(Reason::figures("disk_low", needs.disk_mb + SPARE_DISK_MB, free));
        }
        Assessment { rating, reasons }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Use;

    const GB: u64 = 1024 * 1024 * 1024;

    fn small() -> Machine {
        Machine {
            cores: 4,
            memory_mb: 8 * 1024,
            disk_free_mb: Some(100 * 1024),
            ..Machine::default()
        }
    }

    fn codes(a: &Assessment) -> Vec<&str> {
        a.reasons.iter().map(|r| r.code.as_str()).collect()
    }

    #[test]
    fn memory_decides_without_a_graphics_card() {
        let m = small();
        let chat = |gb: u64| m.assess(&Needs::of(&[Use::Chat], gb * GB, false, false), false);
        assert_eq!(chat(2).rating, Rating::Suited);
        assert_eq!(codes(&chat(2)), ["memory_fits"]);
        assert_eq!(chat(5).rating, Rating::Limited);
        assert_eq!(codes(&chat(5)), ["memory_tight"]);
        let no = chat(8);
        assert_eq!(no.rating, Rating::CannotRun);
        assert_eq!(codes(&no), ["memory_low"]);
        assert_eq!(no.reasons[0].needed_mb, Some(8 * 1024 + 1024 + 768));
        assert_eq!(no.reasons[0].available_mb, Some(8 * 1024 - 512));
    }

    #[test]
    fn a_graphics_card_runs_what_fits_and_shares_the_rest() {
        let m = Machine {
            gpu: Some("RTX".into()),
            gpu_memory_mb: 12 * 1024,
            memory_mb: 32 * 1024,
            ..small()
        };
        let image = |gb: u64| m.assess(&Needs::of(&[Use::Image], gb * GB, false, true), false);
        assert_eq!(image(6).rating, Rating::Suited);
        assert_eq!(codes(&image(6)), ["gpu_fits"]);
        assert_eq!(image(20).rating, Rating::Limited);
        assert_eq!(codes(&image(20)), ["gpu_shared"]);
        // An engine that only works on the card cannot spill over.
        let only = m.assess(&Needs::of(&[Use::Video], 20 * GB, true, true), false);
        assert_eq!(
            (only.rating, codes(&only)),
            (Rating::CannotRun, vec!["gpu_needed"])
        );
    }

    #[test]
    fn creating_on_a_processor_is_slow_and_says_so() {
        let a = small().assess(&Needs::of(&[Use::Image], 2 * GB, false, false), false);
        assert_eq!(a.rating, Rating::Limited);
        assert!(codes(&a).contains(&"cpu_slow"));
        let none = small().assess(&Needs::of(&[Use::Video], GB, true, false), false);
        assert_eq!(none.rating, Rating::CannotRun);
        assert_eq!(none.reasons[0].needed_mb, None);
    }

    #[test]
    fn a_full_disk_stops_a_download_not_a_model_already_there() {
        let m = Machine {
            disk_free_mb: Some(3 * 1024),
            ..small()
        };
        let needs = Needs::of(&[Use::Chat], 2 * GB, false, false);
        assert_eq!(m.assess(&needs, false).rating, Rating::CannotRun);
        assert_eq!(codes(&m.assess(&needs, false)), ["memory_fits", "disk_low"]);
        assert_eq!(m.assess(&needs, true).rating, Rating::Suited);
    }
}
