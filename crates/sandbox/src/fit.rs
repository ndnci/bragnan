//! What the sandbox takes of the server it runs on (ADR-0091). Nobody sizes containers by hand: until
//! an administrator sets a limit, it follows the memory and the processors the engine reports, so
//! that the same install works on a small server and uses a large one.
//!
//! These are limits, not reservations: a container takes memory as it needs it and gives it back
//! when it closes. They may add up to more than is free, so containers of the sandbox are also the
//! first to give way: fewer processor shares than Bragnan when both want the processor, and the
//! first the kernel stops when the server runs out of memory.

use serde::{Deserialize, Serialize};

/// Processor shares of a sandbox container; the engine gives the others 1024.
pub const CPU_SHARES: i64 = 256;
/// How readily the kernel stops a sandbox container when memory runs out (0 for the others, 1000 at
/// most).
pub const OOM_SCORE: i64 = 800;
/// The free space an image downloaded on demand needs: unpacked, the largest take about 3 GB.
pub const ROOM_FOR_IMAGE: u64 = 5 << 30;

/// The server, as the container engine sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Machine {
    pub memory_mb: i64,
    pub cpus: f64,
}

impl Machine {
    /// What is assumed of an engine that does not say.
    const UNKNOWN: Self = Self {
        memory_mb: 4096,
        cpus: 2.0,
    };

    pub fn or_unknown(self) -> Self {
        if self.memory_mb > 0 && self.cpus >= 1.0 {
            self
        } else {
            Self::UNKNOWN
        }
    }
}

/// The limits that follow the server, until an administrator sets one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub runs: usize,
    pub browser_memory_mb: i64,
    pub build_memory_mb: i64,
    pub build_cpus: f64,
    pub workshops: usize,
    pub workshop_memory_mb: i64,
    pub workshop_cpus: f64,
}

/// A quarter of the server's memory for each open workshop and half for all of them, half of its
/// processors; a small server keeps one workshop of 512 MB.
pub fn limits(m: Machine) -> Limits {
    let m = m.or_unknown();
    let workshop_memory_mb = (m.memory_mb / 4).clamp(512, 2048);
    Limits {
        runs: if m.memory_mb >= 15_000 && m.cpus >= 4.0 {
            4
        } else {
            2
        },
        browser_memory_mb: (m.memory_mb / 2).clamp(768, 1536),
        build_memory_mb: (m.memory_mb / 2).clamp(1024, 2048),
        build_cpus: m.cpus.min(2.0),
        workshops: usize::try_from(m.memory_mb / 2 / workshop_memory_mb)
            .unwrap_or(1)
            .clamp(1, 4),
        workshop_memory_mb,
        workshop_cpus: (m.cpus / 2.0).clamp(1.0, 4.0),
    }
}

/// The engine refuses a container more processors than the server has.
pub fn cpus(wanted: f64, m: Machine) -> f64 {
    wanted.min(m.or_unknown().cpus)
}

/// What the sandbox may take, as the controller reports it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Capacity {
    /// Programs and browsers at the same time.
    pub runs: usize,
    /// Memory of each program, in MB.
    pub run_memory_mb: i64,
    /// Memory of each browser, in MB.
    pub browser_memory_mb: i64,
    /// Workshops open at the same time.
    pub workshops: usize,
    pub workshop_memory_mb: i64,
    pub workshop_cpus: f64,
    /// What each person's workshop may hold.
    pub workshop_disk_mb: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(gb: f64, cpus: f64) -> Limits {
        // An engine reports a little less than the memory sold.
        limits(Machine {
            memory_mb: (gb * 1024.0 * 0.96) as i64,
            cpus,
        })
    }

    #[test]
    fn limits_follow_the_server() {
        let small = on(2.0, 1.0);
        assert_eq!((small.workshops, small.workshop_memory_mb), (1, 512));
        assert_eq!((small.workshop_cpus, small.build_cpus), (1.0, 1.0));
        assert_eq!((small.runs, small.build_memory_mb), (2, 1024));

        let usual = on(8.0, 4.0);
        assert_eq!((usual.workshops, usual.workshop_memory_mb), (2, 1966));
        assert_eq!((usual.workshop_cpus, usual.browser_memory_mb), (2.0, 1536));

        let large = on(64.0, 16.0);
        assert_eq!((large.workshops, large.workshop_memory_mb), (4, 2048));
        assert_eq!((large.workshop_cpus, large.build_cpus, large.runs), (4.0, 2.0, 4));
    }

    #[test]
    fn open_workshops_never_take_more_than_half_the_memory() {
        for gb in [2.0, 3.0, 4.0, 6.0, 8.0, 16.0, 32.0, 128.0] {
            let l = on(gb, 2.0);
            let all = l.workshop_memory_mb * i64::try_from(l.workshops).unwrap_or(i64::MAX);
            assert!(all <= (gb * 1024.0) as i64 / 2, "{gb} GB: {all} MB");
        }
    }

    #[test]
    fn an_engine_that_does_not_say_gets_ordinary_limits() {
        let silent = Machine {
            memory_mb: 0,
            cpus: 0.0,
        };
        assert_eq!(limits(silent), limits(Machine::UNKNOWN));
        assert_eq!(cpus(8.0, silent), 2.0);
        assert_eq!(
            cpus(
                2.0,
                Machine {
                    memory_mb: 1024,
                    cpus: 1.0
                }
            ),
            1.0
        );
    }
}
