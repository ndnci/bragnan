//! What the machine and each container use now (ADR-0124). Read when somebody looks, and at most every
//! two seconds whoever looks: `docker stats` costs more than what it measures on a small server.

use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use utoipa::ToSchema;

/// One container.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = ServerPartUse)]
pub struct Part {
    /// The service of the install (`api`, `worker`…), else the container's name.
    pub name: String,
    /// `bragnan`, `sandbox` (a program or a browser of the assistant) or `other` (not Bragnan's).
    pub of: PartOf,
    /// Of the whole machine, 0 to 100.
    pub cpu_percent: f32,
    pub memory_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ServerPartOf)]
pub enum PartOf {
    Bragnan,
    Sandbox,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = ServerGpuUse)]
pub struct Gpu {
    pub name: String,
    pub percent: f32,
    pub memory_bytes: u64,
    pub memory_total_bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = MachineUse)]
pub struct Use {
    /// Of all the processors, 0 to 100.
    pub cpu_percent: f32,
    pub processors: u32,
    pub memory_bytes: u64,
    pub memory_total_bytes: u64,
    pub disk_bytes: u64,
    pub disk_total_bytes: u64,
    /// The graphics cards a container of the install was given; empty without one.
    pub gpus: Vec<Gpu>,
    /// The containers, the busiest first; empty when nobody reads them.
    pub parts: Vec<Part>,
}

const FRESH: Duration = Duration::from_secs(2);

struct Last {
    system: sysinfo::System,
    read: Option<(Instant, Use)>,
}

/// The last reading, kept so that several people looking cost one.
pub struct Usage(Mutex<Option<Last>>);

impl Default for Usage {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl Usage {
    /// The machine alone, without its containers.
    pub async fn machine(&self, dir: &Path) -> Use {
        self.read(dir, async |_| (Vec::new(), Vec::new())).await
    }

    /// The machine and what runs on it; `more` reads the containers and the graphics cards.
    pub async fn read(&self, dir: &Path, more: impl AsyncFnOnce(u32) -> (Vec<Part>, Vec<Gpu>)) -> Use {
        let mut guard = self.0.lock().await;
        if let Some(Last {
            read: Some((at, used)),
            ..
        }) = &*guard
            && at.elapsed() < FRESH
        {
            return used.clone();
        }
        if guard.is_none() {
            let Ok(mut system) = sysinfo::System::new() else {
                return Use::default();
            };
            // How busy a processor is takes two readings.
            system.refresh_cpu_usage();
            tokio::time::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL).await;
            *guard = Some(Last { system, read: None });
        }
        let Some(last) = guard.as_mut() else {
            return Use::default();
        };
        last.system.refresh_cpu_usage();
        last.system.refresh_memory();
        let processors = last.system.cpus().len().max(1) as u32;
        let disk = sysinfo::Disks::new_with_refreshed_list().ok().and_then(|disks| {
            disks
                .iter()
                .filter(|d| dir.starts_with(d.mount_point()))
                .max_by_key(|d| d.mount_point().as_os_str().len())
                .map(|d| (d.total_space(), d.available_space()))
        });
        let (disk_total, disk_free) = disk.unwrap_or_default();
        let (mut parts, gpus) = more(processors).await;
        parts.sort_by(|a, b| {
            b.cpu_percent
                .total_cmp(&a.cpu_percent)
                .then(b.memory_bytes.cmp(&a.memory_bytes))
        });
        let used = Use {
            cpu_percent: last.system.global_cpu_usage().clamp(0.0, 100.0),
            processors,
            memory_bytes: last
                .system
                .total_memory()
                .saturating_sub(last.system.available_memory()),
            memory_total_bytes: last.system.total_memory(),
            disk_bytes: disk_total.saturating_sub(disk_free),
            disk_total_bytes: disk_total,
            gpus,
            parts,
        };
        last.read = Some((Instant::now(), used.clone()));
        used
    }
}

/// `12.3MiB` as Docker writes it, in bytes.
pub(crate) fn bytes(text: &str) -> u64 {
    let text = text.trim();
    let split = text
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let times = match unit.trim() {
        "KiB" => 1_u64 << 10,
        "MiB" => 1 << 20,
        "GiB" => 1 << 30,
        "TiB" => 1 << 40,
        "kB" | "KB" => 1_000,
        "MB" => 1_000_000,
        "GB" => 1_000_000_000,
        "TB" => 1_000_000_000_000,
        _ => 1,
    };
    (number.parse::<f64>().unwrap_or(0.0) * times as f64) as u64
}

/// The lines of `docker stats`, with whose each container is, from `docker ps`.
pub fn parts(project: &str, listed: &str, stats: &str, processors: u32) -> Vec<Part> {
    let whose = |id: &str| {
        listed.lines().find_map(|l| {
            let mut f = l.split('\t');
            let (found, name, of, service, sandbox) = (f.next()?, f.next()?, f.next()?, f.next()?, f.next()?);
            (found == id).then(|| {
                if !sandbox.is_empty() {
                    (name.to_owned(), PartOf::Sandbox)
                } else if of == project && !service.is_empty() {
                    (service.to_owned(), PartOf::Bragnan)
                } else {
                    (name.to_owned(), PartOf::Other)
                }
            })
        })
    };
    stats
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let (id, cpu, memory) = (f.next()?, f.next()?, f.next()?);
            let (name, of) = whose(id)?;
            // Docker counts a full processor as 100: two full ones are 200.
            let cpu = cpu.trim_end_matches('%').parse::<f32>().unwrap_or(0.0);
            Some(Part {
                name,
                of,
                cpu_percent: (cpu / processors.max(1) as f32).clamp(0.0, 100.0),
                memory_bytes: bytes(memory.split('/').next().unwrap_or("")),
            })
        })
        .collect()
}

/// What one unit of systemd holds, and the processor it used since it started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitUse {
    pub service: String,
    pub memory_bytes: u64,
    pub processor_nanoseconds: u64,
}

/// `systemctl show -p Id,MemoryCurrent,CPUUsageNSec UNIT…`: a paragraph for each. What does not run says `[not set]`.
pub fn units(project: &str, said: &str) -> Vec<UnitUse> {
    said.split("\n\n")
        .filter_map(|unit| {
            let of = |key: &str| unit.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='));
            Some(UnitUse {
                service: of("Id")?
                    .strip_prefix(project)?
                    .strip_prefix('-')?
                    .strip_suffix(".service")?
                    .to_owned(),
                memory_bytes: of("MemoryCurrent")?.parse().ok()?,
                processor_nanoseconds: of("CPUUsageNSec")?.parse().ok()?,
            })
        })
        .collect()
}

pub fn between(
    before: &[UnitUse],
    now: &[UnitUse],
    elapsed: std::time::Duration,
    processors: u32,
) -> Vec<Part> {
    let whole = elapsed.as_nanos().max(1) as f32 * processors.max(1) as f32;
    now.iter()
        .map(|n| {
            // One that was not there a moment ago is measured the next time.
            let used = before.iter().find(|b| b.service == n.service).map_or(0, |b| {
                n.processor_nanoseconds.saturating_sub(b.processor_nanoseconds)
            });
            Part {
                name: n.service.clone(),
                of: PartOf::Bragnan,
                cpu_percent: (used as f32 / whole * 100.0).clamp(0.0, 100.0),
                memory_bytes: n.memory_bytes,
            }
        })
        .collect()
}

/// `nvidia-smi --query-gpu=name,utilization.gpu,memory.used,memory.total --format=csv,noheader,nounits`.
pub fn gpus(text: &str) -> Vec<Gpu> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(',').map(str::trim).collect();
            let [name, percent, used, total] = f[..] else {
                return None;
            };
            let mib = |n: &str| n.parse::<u64>().ok().map(|n| n << 20);
            Some(Gpu {
                name: name.to_owned(),
                percent: percent.parse().unwrap_or(0.0),
                memory_bytes: mib(used)?,
                memory_total_bytes: mib(total)?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn containers_are_read_with_whose_they_are() {
        let listed = "a1\tbragnan-api-1\tbragnan\tapi\t\nb2\tbragnan-run-x\t\t\trun\nc3\tblog\tblog\tweb\t";
        let stats =
            "a1\t150.00%\t512MiB / 7.6GiB\nb2\t0.50%\t1.5GiB / 2GiB\nc3\t0.00%\t900kB / 1GB\nzz\t1%\t1B / 1B";
        let found = parts("bragnan", listed, stats, 4);
        assert_eq!(found.len(), 3);
        assert_eq!((found[0].name.as_str(), found[0].of), ("api", PartOf::Bragnan));
        assert_eq!(found[0].cpu_percent, 37.5);
        assert_eq!(found[0].memory_bytes, 512 << 20);
        assert_eq!(found[1].of, PartOf::Sandbox);
        assert_eq!(found[1].memory_bytes, 3 << 29);
        assert_eq!((found[2].of, found[2].memory_bytes), (PartOf::Other, 900_000));
    }

    #[test]
    fn a_graphics_card_is_read_and_anything_else_is_none() {
        let read = gpus("NVIDIA GeForce RTX 4090, 37, 1024, 24564\n");
        assert_eq!(read[0].percent, 37.0);
        assert_eq!(read[0].memory_bytes, 1 << 30);
        assert!(gpus("command not found").is_empty());
    }

    #[tokio::test]
    async fn the_machine_is_read_once_for_everybody_who_looks() {
        let usage = Usage::default();
        let first = usage.machine(&std::env::temp_dir()).await;
        assert!(first.memory_total_bytes > 0 && first.processors > 0);
        assert!((0.0..=100.0).contains(&first.cpu_percent));
        assert_eq!(first, usage.machine(&std::env::temp_dir()).await);
    }

    #[test]
    fn what_a_service_without_a_container_uses_is_read() {
        let said = |cpu: u64| {
            format!(
                "Id=bragnan-api.service\nMemoryCurrent=1048576\nCPUUsageNSec={cpu}\n\n\
                 Id=bragnan-web.service\nMemoryCurrent=[not set]\nCPUUsageNSec=[not set]\n"
            )
        };
        let (before, now) = (units("bragnan", &said(0)), units("bragnan", &said(1_000_000_000)));
        assert_eq!(now.len(), 1);
        let parts = between(&before, &now, std::time::Duration::from_secs(1), 4);
        assert_eq!(
            (parts[0].name.as_str(), parts[0].memory_bytes, parts[0].of),
            ("api", 1_048_576, PartOf::Bragnan)
        );
        assert!((parts[0].cpu_percent - 25.0).abs() < 0.1);
        assert!(between(&[], &now, std::time::Duration::from_secs(1), 4)[0].cpu_percent < 0.1);
    }
}
