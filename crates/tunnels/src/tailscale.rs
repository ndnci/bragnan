//! What `tailscaled` says of itself, asked on its own socket.

use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::timeout;

use crate::Device;

const WAIT: Duration = Duration::from_secs(5);
/// The status of a large network of devices.
const MAX_STATUS: u64 = 16 * 1024 * 1024;

/// The part of the status that is used.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// `Running`, `NeedsLogin`, `Starting`…
    pub state: String,
    /// The device everything goes out by, when it is on. Nothing else means that sites do not see this server:
    /// a device that was removed leaves no trace, and everything then goes out directly.
    pub out_by: Option<String>,
    /// The devices that let others go out by them, the ones that are on first.
    pub devices: Vec<Device>,
}

impl Status {
    pub fn read(v: &Value) -> Self {
        let first = |v: &Value| Some(v["TailscaleIPs"].get(0)?.as_str()?.split('/').next()?.to_owned());
        let exit = &v["ExitNodeStatus"];
        let mut devices: Vec<Device> = v["Peer"]
            .as_object()
            .into_iter()
            .flat_map(|p| p.values())
            .filter(|p| p["ExitNodeOption"].as_bool() == Some(true))
            .filter_map(|p| {
                Some(Device {
                    address: first(p)?,
                    name: p["HostName"]
                        .as_str()
                        .unwrap_or_default()
                        .chars()
                        .take(80)
                        .collect(),
                    system: p["OS"].as_str().unwrap_or_default().chars().take(20).collect(),
                    online: p["Online"].as_bool() == Some(true),
                })
            })
            .collect();
        devices.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| a.name.cmp(&b.name)));
        Self {
            state: v["BackendState"].as_str().unwrap_or_default().to_owned(),
            out_by: (exit["Online"].as_bool() == Some(true))
                .then(|| first(exit))
                .flatten(),
            devices,
        }
    }

    /// Whether what goes in comes out by `device`.
    pub fn leads_out_by(&self, device: &str) -> bool {
        self.state == "Running" && self.out_by.as_deref() == Some(device)
    }

    pub fn needs_login(&self) -> bool {
        matches!(self.state.as_str(), "NeedsLogin" | "NeedsMachineAuth")
    }
}

/// Asks the program behind `socket`. Nothing when it does not answer: never taken for a yes.
pub async fn status(socket: &Path) -> Option<Status> {
    let ask = async {
        let mut s = UnixStream::connect(socket).await.ok()?;
        s.write_all(b"GET /localapi/v0/status HTTP/1.0\r\nHost: local-tailscaled.sock\r\n\r\n")
            .await
            .ok()?;
        let mut answer = Vec::new();
        s.take(MAX_STATUS).read_to_end(&mut answer).await.ok()?;
        let body = answer.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
        if !answer.starts_with(b"HTTP/1.0 200") && !answer.starts_with(b"HTTP/1.1 200") {
            return None;
        }
        serde_json::from_slice::<Value>(&answer[body..]).ok()
    };
    timeout(WAIT, ask).await.ok()?.as_ref().map(Status::read)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn peer(name: &str, ip: &str, exit: bool, online: bool) -> Value {
        json!({ "HostName": name, "OS": "linux", "Online": online, "ExitNodeOption": exit, "TailscaleIPs": [ip, "fd7a::1"] })
    }

    #[test]
    fn only_a_device_that_is_on_leads_out() {
        let mut v = json!({
            "BackendState": "Running",
            "ExitNodeStatus": { "ID": "1", "Online": true, "TailscaleIPs": ["100.64.0.1/32", "fd7a::1/128"] },
            "Peer": { "a": peer("tower", "100.64.0.9", true, false), "b": peer("home", "100.64.0.1", true, true),
                      "c": peer("phone", "100.64.0.3", false, true) },
        });
        let s = Status::read(&v);
        assert!(s.leads_out_by("100.64.0.1") && !s.leads_out_by("100.64.0.9"));
        let names: Vec<_> = s.devices.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["home", "tower"]);
        v["ExitNodeStatus"]["Online"] = json!(false);
        assert!(!Status::read(&v).leads_out_by("100.64.0.1"));
        // The device was removed from the account: running, and everything would go out directly.
        v["ExitNodeStatus"] = Value::Null;
        assert!(!Status::read(&v).leads_out_by("100.64.0.1"));
        v["BackendState"] = json!("NeedsLogin");
        assert!(Status::read(&v).needs_login());
        assert_eq!(Status::read(&Value::Null), Status::default());
    }
}
