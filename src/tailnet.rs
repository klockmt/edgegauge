//! The machine's tailnet addresses: those Tailscale put on its interface. The interface is asked,
//! not the `tailscale` command, so nothing is started and tailscaled's socket is not needed.

use std::collections::BTreeSet;
use std::io;
use std::net::IpAddr;

use nix::ifaddrs::{InterfaceAddress, getifaddrs};

use crate::listen::Addresses;

// shortcut: a tailscaled started with `--tun` uses another name and is not found; add a
// configuration key when a machine needs that.
pub(crate) const INTERFACE: &str = "tailscale0";

/// The addresses of the interface Tailscale made.
#[derive(Debug, Default)]
pub struct Tailnet;

impl Addresses for Tailnet {
    fn current(&mut self) -> io::Result<BTreeSet<IpAddr>> {
        Ok(pick(getifaddrs()?.filter_map(named)))
    }
}

/// The interface's name and its IP address, for the entries that have one.
fn named(entry: InterfaceAddress) -> Option<(String, IpAddr)> {
    let address = entry.address?;
    let v4 = address.as_sockaddr_in().map(|a| IpAddr::V4(a.ip()));
    let v6 = || address.as_sockaddr_in6().map(|a| IpAddr::V6(a.ip()));
    Some((entry.interface_name, v4.or_else(v6)?))
}

fn pick(all: impl IntoIterator<Item = (String, IpAddr)>) -> BTreeSet<IpAddr> {
    let ours = all
        .into_iter()
        .filter(|(name, ip)| name == INTERFACE && is_tailnet(*ip));
    ours.map(|(_, ip)| ip).collect()
}

/// Tailscale's ranges. The IPv4 one is carrier-grade NAT, which a mobile network also hands out,
/// so an address in it counts only on [`INTERFACE`].
fn is_tailnet(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]),
        IpAddr::V6(v6) => v6.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picked(all: &[(&str, &str)]) -> Vec<String> {
        let all = all
            .iter()
            .map(|(name, ip)| ((*name).to_owned(), ip.parse().unwrap()));
        pick(all).iter().map(IpAddr::to_string).collect()
    }

    #[test]
    fn takes_the_tailnet_addresses_of_the_tailscale_interface() {
        let all = [
            ("tailscale0", "fd7a:115c:a1e0::1"),
            ("tailscale0", "100.64.0.7"),
            ("tailscale0", "fe80::1"),
            ("tailscale0", "192.168.1.5"),
        ];
        assert_eq!(picked(&all), ["100.64.0.7", "fd7a:115c:a1e0::1"]);
    }

    #[test]
    fn takes_nothing_from_another_interface() {
        let all = [
            ("lo", "127.0.0.1"),
            ("rmnet0", "100.70.1.2"),
            ("wlan0", "192.168.1.5"),
            ("tailscale1", "100.64.0.7"),
        ];
        assert_eq!(picked(&all), Vec::<String>::new());
    }

    #[test]
    fn knows_the_edges_of_the_ranges() {
        for (address, wanted) in [
            ("100.64.0.0", true),
            ("100.127.255.255", true),
            ("100.63.255.255", false),
            ("100.128.0.0", false),
            ("101.64.0.0", false),
            ("fd7a:115c:a1e0:ab12::1", true),
            ("fd7a:115c:a1e1::1", false),
        ] {
            assert_eq!(is_tailnet(address.parse().unwrap()), wanted, "{address}");
        }
    }

    #[test]
    fn reads_the_interfaces_of_this_machine() {
        let loopback = getifaddrs()
            .unwrap()
            .filter_map(named)
            .any(|(name, ip)| name == "lo" && ip.is_loopback());
        assert!(loopback);
        assert!(Tailnet.current().is_ok());
    }
}
