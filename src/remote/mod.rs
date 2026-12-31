//! Steering the station from another PC: the station does all the work, and the other PC is its screen.
//!
//! The station is [`host`], and the remote is [`guest`]. Both can be in the same program, because every PC can be either
//! one. What goes between them is in [`wire`], and docs/for-builders.md tells why it is UDP.
//!
//! The rules that keep a transmitter safe are kept at the station, because a remote can be gone at any moment. The most
//! important one, that sending goes off when a remote is silent, is in [`crate::station::Station::tick`]: what starts a
//! message looks at that first.

pub mod act;
pub mod guest;
pub mod host;
pub mod picture;
pub mod pipe;
pub mod wire;

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use shackpatch::secure::StationKey;

/// The station listens here. ShackPatch has 47000.
pub const PORT: u16 = 47_040;
/// How long a remote can be silent before sending goes off, at least and at most, in seconds.
pub const SILENCE_S: (u32, u32) = (5, 60);

/// Another PC with a key that only this one and that one have.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Remote {
    pub id: String,
    pub name: String,
    /// In a form that only this Windows user on this PC can open.
    pub key: String,
    /// Where the station was last. Not used for a remote.
    pub address: Option<SocketAddr>,
}

impl Remote {
    fn new(id: &str, name: &str, key: &StationKey, address: Option<SocketAddr>) -> anyhow::Result<Remote> {
        Ok(Remote { id: id.into(), name: name.into(), key: crate::secret::protect(key.bytes())?, address })
    }

    fn open(&self) -> Option<StationKey> {
        StationKey::from_bytes(&crate::secret::unprotect(&self.key).ok()?)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoteSettings {
    /// Another PC can steer this one. Off until somebody at this PC turns it on.
    pub allow: bool,
    /// It can also turn sending on.
    pub may_send: bool,
    /// Sending goes off when it was silent for so many seconds.
    pub silence_s: u32,
    pub remotes: Vec<Remote>,
    /// The other way around: the PC that this one can steer.
    pub station: Option<Remote>,
    /// As soon as the program starts.
    pub at_start: bool,
}

impl Default for RemoteSettings {
    fn default() -> Self {
        RemoteSettings { allow: false, may_send: false, silence_s: 15, remotes: vec![], station: None, at_start: false }
    }
}

/// Milliseconds that only go up, also over a new start of the program.
#[derive(Clone, Copy)]
struct Clock {
    start: Instant,
    from: u64,
}

impl Clock {
    fn new() -> Clock {
        Clock { start: Instant::now(), from: crate::time::now().max(1) as u64 }
    }

    fn ms(&self) -> u64 {
        self.from + self.start.elapsed().as_millis() as u64
    }

    fn ns(&self) -> u64 {
        self.start.elapsed().as_nanos() as u64
    }
}

/// The name of this PC for the others. A second copy of the program says that it is one.
pub fn own_name(copy: &str) -> String {
    let pc = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "this PC".into());
    if copy.is_empty() { pc } else { format!("{pc} {copy}") }
}

/// The addresses where a remote can find this PC, and whether each is of a VPN.
pub fn addresses() -> Vec<(Ipv4Addr, bool)> {
    let mut all: Vec<(Ipv4Addr, bool)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .iter()
        .filter_map(|i| match &i.addr {
            if_addrs::IfAddr::V4(v4) if !v4.ip.is_loopback() && !v4.ip.is_link_local() => Some((v4.ip, is_vpn(&i.name, v4.broadcast.is_none() || v4.prefixlen >= 31))),
            _ => None,
        })
        .collect();
    all.sort_by_key(|(ip, vpn)| (*vpn, *ip));
    all.dedup();
    all
}

/// A VPN has a name that says so, or a network with room for only one PC.
fn is_vpn(name: &str, alone: bool) -> bool {
    let name = name.to_lowercase();
    alone || ["vpn", "wireguard", "tailscale", "zerotier", "wg", "tun", "tap", "openvpn", "netbird"].iter().any(|w| name.split(|c: char| !c.is_alphanumeric()).any(|p| p.trim_end_matches(|c: char| c.is_ascii_digit()) == *w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vpn_is_known_by_its_name() {
        for name in ["Tailscale", "WireGuard Tunnel", "wg0", "OpenVPN TAP-Windows6", "Home VPN", "ZeroTier One [abc]"] {
            assert!(is_vpn(name, false), "{name}");
        }
        assert!(!is_vpn("Ethernet", false) && !is_vpn("Wi-Fi", false) && is_vpn("Local Area Connection 2", true));
    }

    /// Rule 1: nobody can steer this PC until somebody at it turned that on.
    #[test]
    fn it_is_off_at_first() {
        let r = RemoteSettings::default();
        assert!(!r.allow && !r.may_send && r.silence_s == 15 && r.remotes.is_empty());
        let old: crate::config::Config = serde_json::from_str("{}").unwrap();
        assert!(!old.remote.allow && !old.remote.may_send);
    }
}
