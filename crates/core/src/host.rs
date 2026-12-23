//! What a process sees of the server it runs on, from a container too: Linux shows every process the load,
//! the processors, the memory and the pressure of the whole machine under `/proc`, without any right.
//! That includes what the container engine does not show (ADR-0127). It does not say which program is
//! responsible: only the server's own list of processes does.

use std::path::Path;

/// A look at the server.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// Programs that run or wait to run, on average over a minute.
    pub load: f64,
    pub cores: u32,
    /// The share of the memory that can still be given, from 0 to 100.
    pub memory_free: f64,
    /// The share of the last minute during which every program waited for memory, from 0 to 100; zero
    /// where the kernel does not say.
    pub memory_stall: f64,
}

/// What makes the server suffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// Several programs wait for each processor.
    Load,
    /// Almost no memory is left, or programs wait for it.
    Memory,
    /// The worker is close to its own memory limit: the kernel kills it at the limit.
    Worker,
}

impl Cause {
    pub fn as_str(self) -> &'static str {
        match self {
            Cause::Load => "load",
            Cause::Memory => "memory",
            Cause::Worker => "worker",
        }
    }
}

impl Sample {
    /// What is wrong at this moment, on the server or in this container (`own`, see [`own_memory`]).
    /// `calm` asks for a wider margin: for a server that suffered, before it counts as well again.
    pub fn trouble(&self, own: Option<f64>, calm: bool) -> Option<Cause> {
        let (load, free, stall, mine) = if calm {
            (1.5, 10.0, 5.0, 70.0)
        } else {
            (3.0, 5.0, 20.0, 85.0)
        };
        if own.is_some_and(|o| o >= mine) {
            Some(Cause::Worker)
        } else if self.memory_free < free || self.memory_stall >= stall {
            Some(Cause::Memory)
        } else if self.load_per_core() >= load {
            Some(Cause::Load)
        } else {
            None
        }
    }

    /// `None` where there is no such thing (not Linux).
    pub fn read() -> Option<Self> {
        Self::read_in(Path::new("/proc"))
    }

    fn read_in(proc: &Path) -> Option<Self> {
        let text = |name: &str| std::fs::read_to_string(proc.join(name)).ok();
        Self::parse(
            &text("loadavg")?,
            &text("stat")?,
            &text("meminfo")?,
            text("pressure/memory").as_deref(),
        )
    }

    fn parse(loadavg: &str, stat: &str, meminfo: &str, pressure: Option<&str>) -> Option<Self> {
        let load = loadavg.split_whitespace().next()?.parse().ok()?;
        let cores = stat
            .lines()
            .filter(|l| {
                l.strip_prefix("cpu")
                    .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
            })
            .count();
        let kb = |name: &str| -> Option<f64> {
            let line = meminfo.lines().find_map(|l| l.strip_prefix(name))?;
            line.trim_start_matches(':')
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        };
        let stall = pressure
            .and_then(|p| p.lines().find(|l| l.starts_with("full")))
            .and_then(|l| l.split_whitespace().find_map(|w| w.strip_prefix("avg60=")))
            .and_then(|v| v.parse().ok())
            .unwrap_or_default();
        Some(Sample {
            load,
            cores: u32::try_from(cores).ok().filter(|n| *n > 0)?,
            memory_free: 100.0 * kb("MemAvailable")? / kb("MemTotal")?.max(1.0),
            memory_stall: stall,
        })
    }

    pub fn load_per_core(&self) -> f64 {
        self.load / f64::from(self.cores)
    }
}

/// The share of its own memory limit that this container uses, from 0 to 100; `None` without a limit.
pub fn own_memory() -> Option<f64> {
    let read = |name: &str| std::fs::read_to_string(Path::new("/sys/fs/cgroup").join(name)).ok();
    let limit: f64 = read("memory.max")?.trim().parse().ok()?;
    let used: f64 = read("memory.current")?.trim().parse().ok()?;
    // Files the kernel keeps at hand and gives back when needed do not count.
    let kept: f64 = read("memory.stat")?
        .lines()
        .find_map(|l| l.strip_prefix("inactive_file "))
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or_default();
    Some(100.0 * (used - kept).max(0.0) / limit.max(1.0))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const STAT: &str = "cpu  1 2 3\ncpu0 1 2\ncpu1 1 2\ncpu2 1 2\ncpu3 1 2\nintr 5\n";
    const MEM: &str = "MemTotal:        8000000 kB\nMemFree:  100 kB\nMemAvailable:    2000000 kB\n";

    #[test]
    fn a_server_is_read_from_proc() {
        let s = Sample::parse(
            "320.11 300.00 200.00 5/9000 1\n",
            STAT,
            MEM,
            Some("some avg10=1.00 avg60=2.00 avg300=0 total=1\nfull avg10=1 avg60=12.50 avg300=0 total=1\n"),
        )
        .unwrap();
        assert_eq!((s.cores, s.load_per_core()), (4, 80.0275));
        assert_eq!((s.memory_free, s.memory_stall), (25.0, 12.5));
        // Older kernels do not measure the pressure.
        assert_eq!(
            Sample::parse("0.5 0 0 1/2 3", STAT, MEM, None)
                .unwrap()
                .memory_stall,
            0.0
        );
        assert!(Sample::parse("", STAT, MEM, None).is_none());
    }
}
