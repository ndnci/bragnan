//! What Docker and the backups take on the disk (ADR-0150). Docker walks through its volumes to answer,
//! so this is asked a few times a day by the worker, never by a screen that refreshes.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::install::{Install, docker, native};
use crate::usage::bytes;

/// Longer than this, the disk is too busy to be asked now.
pub const PATIENCE: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    /// The volumes of the install, without the name of its project: `pgdata`, `objects`…
    pub volumes: Vec<(String, u64)>,
    /// Every image of this Docker and what building them left, Bragnan's or not.
    pub images_bytes: u64,
    pub backups_bytes: u64,
}

pub async fn held(install: &Install) -> Result<Held, String> {
    if native() {
        return held_in_folders(install).await;
    }
    let read = async {
        let sizes = docker(&["system", "df", "--format", "{{.Type}}\t{{.Size}}"]).await?;
        let volumes = docker(&[
            "system",
            "df",
            "--verbose",
            "--format",
            "{{range .Volumes}}{{.Name}}\t{{.Size}}\n{{end}}",
        ])
        .await?;
        Ok(Held {
            volumes: volumes_of(&install.project(), &volumes),
            images_bytes: images(&sizes),
            backups_bytes: install.backups().iter().map(|b| b.bytes).sum(),
        })
    };
    tokio::time::timeout(PATIENCE, read)
        .await
        .map_err(|_| "Docker took too long to say what it holds".to_owned())?
}

/// Without containers, the data and the versions are folders of the install. Podman's images are there only for the
/// optional parts, when there are some.
async fn held_in_folders(install: &Install) -> Result<Held, String> {
    let dir = install.dir.clone();
    let folders = tokio::task::spawn_blocking(move || {
        let volumes = ["pgdata", "objects"].map(|v| (v.to_owned(), size_of(&dir.join("data").join(v))));
        (volumes.to_vec(), size_of(&dir.join("versions")))
    });
    let podman = async {
        let sizes = docker(&["system", "df", "--format", "{{.Type}}\t{{.Size}}"]).await;
        sizes.map_or(0, |s| images(&s))
    };
    let read = async { tokio::join!(folders, podman) };
    let (folders, podman) = tokio::time::timeout(PATIENCE, read)
        .await
        .map_err(|_| "the disk took too long to say what it holds".to_owned())?;
    let (volumes, versions) = folders.map_err(|e| e.to_string())?;
    Ok(Held {
        volumes,
        images_bytes: versions + podman,
        backups_bytes: install.backups().iter().map(|b| b.bytes).sum(),
    })
}

/// What a folder takes on the disk. Links are not followed; what cannot be read counts for nothing.
fn size_of(folder: &std::path::Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    let mut total = 0;
    let mut left = vec![folder.to_owned()];
    while let Some(dir) = left.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(about) = entry.path().symlink_metadata() else {
                continue;
            };
            total += about.blocks() * 512;
            if about.is_dir() {
                left.push(entry.path());
            }
        }
    }
    total
}

fn images(sizes: &str) -> u64 {
    sizes
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(of, _)| matches!(*of, "Images" | "Build Cache"))
        .map(|(_, size)| bytes(size))
        .sum()
}

fn volumes_of(project: &str, listed: &str) -> Vec<(String, u64)> {
    listed
        .lines()
        .filter_map(|l| {
            let (name, size) = l.split_once('\t')?;
            let own = name.strip_prefix(project)?.strip_prefix('_')?;
            Some((own.to_owned(), bytes(size)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_docker_says_is_read() {
        let sizes = "Images\t20.99GB\nContainers\t37.02MB\nLocal Volumes\t15.75GB\nBuild Cache\t1.5GB";
        assert_eq!(images(sizes), 22_490_000_000);
        let listed =
            "bragnan_pgdata\t120MB\nbragnan_objects\t2kB\nbragnan-dev_pgdata\t9GB\nblog_data\t1GB\nx\t0B\n";
        assert_eq!(
            volumes_of("bragnan", listed),
            [("pgdata".to_owned(), 120_000_000), ("objects".to_owned(), 2_000)]
        );
        assert_eq!(images("nothing it knows"), 0);
    }
}
