//! Tunnels for the ways out (ADR-0137): a separate service that keeps a WireGuard connection (wireproxy) or a
//! Tailscale one (tailscaled) open, in user space, without any privilege, and gives the core an HTTP proxy
//! that leads into it.
//!
//! - The core asks for a tunnel each time it needs one ([`client::Tunnels::open`]): the first time starts it, the
//!   next ones only say that it is still there. One that nobody asked for in half an hour is closed.
//! - The secret comes with the request and is never written outside of the memory of the container, save for the
//!   identity Tailscale gives this device, in a volume: without it, each restart would ask for a new key.
//! - Tailscale goes out directly, without a word, when no device lets it through. So its state is read before and
//!   after each connection is opened, before the first byte of the request passes ([`gate`]).
//! - A program that stops is started again a limited number of times, then not before the tunnel changes or an
//!   hour has passed (ADR-0127).

pub mod client;
pub mod gate;
pub mod server;
pub mod tailscale;
pub mod wireguard;

use serde::{Deserialize, Serialize};

/// Tunnels open at the same time: each is a program of about 15 MB.
pub const MAX_TUNNELS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Wireguard,
    Tailscale,
}

/// What a tunnel is made with.
#[derive(Clone, Serialize, Deserialize)]
pub struct Ask {
    pub kind: Kind,
    /// The WireGuard file, or the key of Tailscale.
    pub secret: String,
    /// The address of the device Tailscale goes out by. Without one, the only device there is.
    #[serde(default)]
    pub exit_node: Option<String>,
}

/// A device of the person's Tailscale account that lets others go out by it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    /// Its address in their Tailscale network: what [`Ask::exit_node`] names.
    pub address: String,
    pub name: String,
    /// `windows`, `macOS`, `tvOS`, `linux`…
    #[serde(default)]
    pub system: String,
    pub online: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Up,
    /// Several devices let others out, or none does: the person says which.
    Choose,
    /// The device it goes out by is off, or no longer lets others out.
    DeviceOff,
    /// The key was refused, or has expired.
    Login,
    /// The program does not start, or stops by itself.
    Failed,
    /// [`MAX_TUNNELS`] are open.
    Full,
}

/// A tunnel, as the service answers.
#[derive(Clone, Serialize, Deserialize)]
pub struct Opened {
    pub state: State,
    /// Of its HTTP proxy, on the service's own host, with the name [`gate::USER`].
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub password: String,
    /// The devices to choose from, with Tailscale.
    #[serde(default)]
    pub devices: Vec<Device>,
}

impl Opened {
    pub(crate) fn not(state: State, devices: Vec<Device>) -> Self {
        Self {
            state,
            port: 0,
            password: String::new(),
            devices,
        }
    }
}
