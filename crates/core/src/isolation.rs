//! Whether this process runs on a contributor's own computer or inside the disposable dev VM
//! (`make dev-vm`, ADR-0037).
//!
//! In development and demo modes, real model providers and the code sandbox are allowed only in
//! the VM: an agent with a real model acts on whatever it can reach, and on a workstation that is
//! the contributor's files and accounts. Production and test modes are never affected.
//!
//! The VM is recognised by two facts together: the root-owned marker `/etc/bragnan/dev-vm` that
//! its provisioning writes, and a hypervisor (the `hypervisor` CPU flag, or a virtual machine's
//! firmware vendor). This is a guard rail against accidents, not a boundary against someone who
//! sets out to get around it: creating the marker takes root on the machine anyway.

use std::path::Path;
use std::sync::OnceLock;

/// Where this process runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Isolation {
    /// Inside the dev VM.
    Vm,
    /// Anywhere else, including containers on a workstation.
    Host,
}

/// The marker the dev VM's provisioning writes, as root.
pub const VM_MARKER: &str = "/etc/bragnan/dev-vm";

/// Why real models are off in development on a workstation; shown in logs and in the UI.
pub const REAL_MODELS_NEED_THE_VM: &str = "In development and demo modes, real models and the code sandbox run only in the dev VM \
     (make dev-vm), never on your own computer. The offline model works here.";

/// The files [`detect_in`] reads, so that tests can point it at their own.
#[derive(Debug, Clone, Copy)]
pub struct Probe<'a> {
    pub marker: &'a Path,
    pub cpuinfo: &'a Path,
    pub dmi: &'a Path,
}

impl Default for Probe<'static> {
    fn default() -> Self {
        Self {
            marker: Path::new(VM_MARKER),
            cpuinfo: Path::new("/proc/cpuinfo"),
            dmi: Path::new("/sys/class/dmi/id"),
        }
    }
}

/// Where this process runs, detected once.
pub fn current() -> Isolation {
    static CURRENT: OnceLock<Isolation> = OnceLock::new();
    *CURRENT.get_or_init(|| {
        if cfg!(target_os = "linux") {
            detect_in(Probe::default())
        } else {
            Isolation::Host
        }
    })
}

/// Detects the VM from the files of `probe`.
pub fn detect_in(probe: Probe<'_>) -> Isolation {
    if root_owned_file(probe.marker) && hypervisor(probe) {
        Isolation::Vm
    } else {
        Isolation::Host
    }
}

#[cfg(unix)]
fn root_owned_file(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    // symlink_metadata: a link planted by anyone is not the marker.
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.uid() == 0 && m.mode() & 0o022 == 0)
}

#[cfg(not(unix))]
fn root_owned_file(_path: &Path) -> bool {
    false
}

fn hypervisor(probe: Probe<'_>) -> bool {
    let flagged = std::fs::read_to_string(probe.cpuinfo).is_ok_and(|info| {
        info.lines()
            .filter(|l| l.starts_with("flags"))
            .any(|l| l.split_whitespace().any(|f| f == "hypervisor"))
    });
    // Arm processors have no such flag: the firmware of every VM Lima can start names itself.
    const VIRTUAL: [&str; 6] = [
        "qemu",
        "kvm",
        "apple virtualization",
        "vmware",
        "virtualbox",
        "microsoft",
    ];
    let firmware = ["sys_vendor", "product_name"].iter().any(|f| {
        std::fs::read_to_string(probe.dmi.join(f)).is_ok_and(|v| {
            let v = v.to_ascii_lowercase();
            VIRTUAL.iter().any(|name| v.contains(name))
        })
    });
    flagged || firmware
}

/// Whether real model providers and the code sandbox may be used in `mode` from `isolation`.
pub fn real_models_allowed(mode: crate::config::Mode, isolation: Isolation) -> bool {
    use crate::config::Mode;
    match mode {
        Mode::Production | Mode::Test => true,
        Mode::Development | Mode::Demo => isolation == Isolation::Vm,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Mode;
    use std::fs;

    struct Files {
        dir: std::path::PathBuf,
    }

    impl Files {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("bragnan-isolation-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("dmi")).expect("temp dir");
            Self { dir }
        }
        fn write(&self, rel: &str, body: &str) {
            fs::write(self.dir.join(rel), body).expect("write");
        }
        fn detect(&self) -> Isolation {
            let marker = self.dir.join("dev-vm");
            let cpuinfo = self.dir.join("cpuinfo");
            let dmi = self.dir.join("dmi");
            detect_in(Probe {
                marker: &marker,
                cpuinfo: &cpuinfo,
                dmi: &dmi,
            })
        }
    }

    impl Drop for Files {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    /// Whether this test runs as root: a file it writes is then root's, like the real marker.
    #[cfg(unix)]
    fn running_as_root() -> bool {
        use std::os::unix::fs::MetadataExt;
        let probe = std::env::temp_dir().join(format!("bragnan-uid-{}", std::process::id()));
        let uid = fs::write(&probe, "")
            .ok()
            .and_then(|()| fs::metadata(&probe).ok())
            .map(|m| m.uid());
        let _ = fs::remove_file(&probe);
        uid == Some(0)
    }

    #[cfg(not(unix))]
    fn running_as_root() -> bool {
        false
    }

    #[test]
    fn a_hypervisor_without_the_marker_is_the_host() {
        let f = Files::new("no-marker");
        f.write(
            "cpuinfo",
            "processor\t: 0\nflags\t\t: fpu vme hypervisor lahf_lm\n",
        );
        f.write("dmi/sys_vendor", "QEMU\n");
        assert_eq!(f.detect(), Isolation::Host);
    }

    #[test]
    fn a_marker_on_bare_metal_is_the_host() {
        let f = Files::new("bare-metal");
        f.write("dev-vm", "");
        f.write("cpuinfo", "processor\t: 0\nflags\t\t: fpu vme lahf_lm\n");
        f.write("dmi/sys_vendor", "Framework\n");
        assert_eq!(f.detect(), Isolation::Host);
    }

    #[test]
    fn a_marker_someone_else_owns_is_not_the_marker() {
        if running_as_root() {
            return; // every file a root process writes is root's
        }
        let f = Files::new("user-marker");
        f.write("dev-vm", "");
        f.write("cpuinfo", "flags\t\t: fpu hypervisor\n");
        assert_eq!(f.detect(), Isolation::Host);
    }

    #[test]
    fn the_vm_needs_the_root_marker_and_a_hypervisor() {
        if !running_as_root() {
            // The marker must belong to root: only a root test run can write one.
            return;
        }
        let f = Files::new("vm");
        f.write("dev-vm", "");
        f.write("cpuinfo", "flags\t\t: fpu hypervisor\n");
        assert_eq!(f.detect(), Isolation::Vm);
        let arm = Files::new("vm-arm");
        arm.write("dev-vm", "");
        arm.write("cpuinfo", "Features\t: fp asimd\n");
        arm.write("dmi/sys_vendor", "QEMU\n");
        assert_eq!(arm.detect(), Isolation::Vm);
    }

    #[test]
    fn only_development_and_demo_on_the_host_are_held_back() {
        for mode in [Mode::Production, Mode::Test] {
            assert!(real_models_allowed(mode, Isolation::Host));
            assert!(real_models_allowed(mode, Isolation::Vm));
        }
        for mode in [Mode::Development, Mode::Demo] {
            assert!(!real_models_allowed(mode, Isolation::Host));
            assert!(real_models_allowed(mode, Isolation::Vm));
        }
    }
}
