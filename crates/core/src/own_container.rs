//! The container this process runs in: the sandbox controller joins its programs' networks with it, and the
//! manager starts its jobs like it.

/// Its identifier, nothing outside of a container. The engine still has to say that it knows it.
pub fn id() -> Option<String> {
    id_in(&std::fs::read_to_string("/proc/self/mountinfo").ok()?)
}

/// By the path the engine mounts `/etc/hostname` from: Docker's `…/docker/containers/<id>/hostname`,
/// Podman's `…/overlay-containers/<id>/userdata/hostname` (ADR-0261).
fn id_in(mounts: &str) -> Option<String> {
    mounts.split("containers/").skip(1).find_map(|rest| {
        let id: String = rest.chars().take_while(char::is_ascii_hexdigit).collect();
        (id.len() == 64).then_some(id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_found_under_both_engines() {
        let id = "ab12".repeat(16);
        let docker =
            format!("1 2 8:1 /var/lib/docker/containers/{id}/hostname /etc/hostname rw - ext4 /dev/sda1 rw");
        let podman = format!(
            "1 2 0:25 /containers/storage/overlay-containers/{id}/userdata/hostname /etc/hostname rw - tmpfs tmpfs rw"
        );
        assert_eq!(id_in(&docker), Some(id.clone()));
        assert_eq!(id_in(&podman), Some(id));
        assert_eq!(id_in("1 2 8:1 / / rw - ext4 /dev/sda1 rw"), None);
    }
}
