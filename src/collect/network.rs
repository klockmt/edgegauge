//! The physical interfaces, the one with the default route first, and their speed.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use super::rates::{Rates, Totals};
use super::{files, names};
use crate::api::{Interface, InterfaceKind};

/// `ARPHRD_ETHER` and `ARPHRD_RAWIP`, what `/sys/class/net/<name>/type` says.
const ETHER: u32 = 1;
const RAW_IP: u32 = 519;

#[derive(Debug, Default)]
pub struct NetworkReader {
    rates: Rates,
}

impl NetworkReader {
    pub fn read(&mut self, root: &Path, now: Instant) -> Option<Vec<Interface>> {
        let mut totals = totals(&files::text(root, "proc/net/dev")?);
        // Virtual ones (loopback, bridges, tunnels, containers) have no device behind them.
        totals.retain(|name, _| root.join(format!("sys/class/net/{name}/device")).exists());
        let first = default_route(root);
        let speeds = self.rates.since_last(now, totals.clone());
        // shortcut: a default route on a bridge or bond names no physical interface and the list
        // stays by name; follow its `lower_*` links if such a server shows up.
        let mut names = shown_names(totals.into_keys().collect());
        names.sort_by_key(|(real, _)| Some(real) != first.as_ref());
        let listed = |(real, shown): (String, String)| {
            let speed = speeds.get(&real).copied().unwrap_or_default();
            interface(root, &real, shown, speed)
        };
        Some(names.into_iter().map(listed).collect())
    }
}

/// Each interface with the name it is shown by, in the order of the real names: a number told by
/// that order stays put when the default route moves.
// shortcut: two adapters of one kind that are named after their MAC are told apart by that order,
// so plugging in another may move a number.
fn shown_names(mut real: Vec<String>) -> Vec<(String, String)> {
    real.sort();
    let mut shown: Vec<String> = real.iter().map(|name| names::without_mac(name)).collect();
    names::number_repeats(&mut shown);
    real.into_iter().zip(shown).collect()
}

fn interface(root: &Path, real: &str, shown: String, speed: [Option<f64>; 2]) -> Interface {
    Interface {
        kind: kind(root, real),
        name: shown,
        rx_bytes_per_s: speed[0],
        tx_bytes_per_s: speed[1],
    }
}

/// Received and sent bytes of every interface.
fn totals(dev: &str) -> HashMap<String, Totals> {
    let interface = |line: &str| {
        let (name, counters) = line.split_once(':')?;
        let fields: Vec<&str> = counters.split_whitespace().collect();
        let received = fields.first()?.parse().ok()?;
        let sent = fields.get(8)?.parse().ok()?;
        Some((name.trim().to_owned(), [received, sent]))
    };
    dev.lines().filter_map(interface).collect()
}

/// The interface of the default route with the lowest metric, IPv4 before IPv6.
fn default_route(root: &Path) -> Option<String> {
    let ipv4 = files::text(root, "proc/net/route").unwrap_or_default();
    let ipv6 = files::text(root, "proc/net/ipv6_route").unwrap_or_default();
    lowest(ipv4.lines().filter_map(ipv4_default))
        .or_else(|| lowest(ipv6.lines().filter_map(ipv6_default)))
}

fn lowest<'a>(routes: impl Iterator<Item = (u32, &'a str)>) -> Option<String> {
    let best = routes.min_by_key(|(metric, _)| *metric)?;
    Some(best.1.to_owned())
}

/// `Iface Destination Gateway Flags RefCnt Use Metric Mask`, the flags in hexadecimal.
fn ipv4_default(line: &str) -> Option<(u32, &str)> {
    let fields: Vec<&str> = line.split_whitespace().collect();
    let [name, "00000000", _, flags, _, _, metric, "00000000", ..] = fields[..] else {
        return None;
    };
    up(flags).then_some((metric.parse().ok()?, name))
}

/// `destination prefix source prefix next_hop metric refcnt use flags name`, all hexadecimal.
fn ipv6_default(line: &str) -> Option<(u32, &str)> {
    let fields: Vec<&str> = line.split_whitespace().collect();
    let [destination, "00", _, _, _, metric, _, _, flags, name] = fields[..] else {
        return None;
    };
    let default = destination.bytes().all(|b| b == b'0') && name != "lo" && up(flags);
    default.then_some((u32::from_str_radix(metric, 16).ok()?, name))
}

/// `RTF_UP` set and `RTF_REJECT` not.
fn up(flags: &str) -> bool {
    u32::from_str_radix(flags, 16).is_ok_and(|f| f & 0x1 != 0 && f & 0x200 == 0)
}

fn kind(root: &Path, name: &str) -> Option<InterfaceKind> {
    let dir = format!("sys/class/net/{name}");
    let has = |entry: &str| root.join(&dir).join(entry).exists();
    if has("wireless") || has("phy80211") {
        return Some(InterfaceKind::Wifi);
    }
    let uevent = files::text(root, &format!("{dir}/uevent")).unwrap_or_default();
    let number: u32 = files::value(root, &format!("{dir}/type"))?;
    let cellular = number == RAW_IP || uevent.lines().any(|l| l == "DEVTYPE=wwan");
    Some(match number {
        _ if cellular => InterfaceKind::Cellular,
        ETHER => InterfaceKind::Ethernet,
        _ => InterfaceKind::Other,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::collect::testing::Tree;

    const ROUTES: &str = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\n\
        eth0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\n\
        wlan0\t00000000\t0101A8C0\t0003\t0\t0\t300\t00000000\n\
        eth0\t0000A8C0\t00000000\t0001\t0\t0\t0\t00FFFFFF\n";

    fn machine(received: u64) -> Tree {
        let tree = Tree::new();
        let line = |name: &str| format!("  {name}: {received} 1 0 0 0 0 0 0 {received} 1 0\n");
        let names = ["lo", "eth0", "wlan0", "rmnet0", "tailscale0"];
        let dev: String = names.iter().map(|n| line(n)).collect();
        tree.file(
            "proc/net/dev",
            format!("Inter-| Receive\n face |bytes\n{dev}"),
        );
        for (name, number) in [("eth0", "1"), ("wlan0", "1"), ("rmnet0", "519")] {
            tree.file(&format!("sys/class/net/{name}/device/x"), "")
                .file(&format!("sys/class/net/{name}/type"), number);
        }
        tree.file("sys/class/net/wlan0/phy80211/name", "phy0");
        tree
    }

    fn names(interfaces: &[Interface]) -> Vec<&str> {
        interfaces.iter().map(|i| i.name.as_str()).collect()
    }

    #[test]
    fn lists_physical_interfaces_with_the_default_route_first() {
        let tree = machine(0);
        tree.file("proc/net/route", ROUTES);
        let list = NetworkReader::default().read(tree.root(), Instant::now());
        let list = list.expect("interfaces");
        assert_eq!(names(&list), ["wlan0", "eth0", "rmnet0"]);
        let kinds: Vec<Option<InterfaceKind>> = list.iter().map(|i| i.kind).collect();
        let wanted = [
            InterfaceKind::Wifi,
            InterfaceKind::Ethernet,
            InterfaceKind::Cellular,
        ];
        assert_eq!(kinds, wanted.map(Some));
        assert_eq!(list[0].rx_bytes_per_s, None);
    }

    #[test]
    fn leaves_the_mac_address_out_of_an_adapters_name() {
        let tree = Tree::new();
        let adapters = ["enx66778899aabb", "enx001122334455", "wlx001122334455"];
        let line = |name: &&str| format!("  {name}: 1 1 0 0 0 0 0 0 1 1 0\n");
        let dev: String = adapters.iter().map(line).collect();
        tree.file("proc/net/dev", format!("a\nb\n{dev}"));
        for name in adapters {
            tree.file(&format!("sys/class/net/{name}/device/x"), "")
                .file(&format!("sys/class/net/{name}/type"), "1");
        }
        // The default route moves to the second adapter: its name stays `enx 2`.
        let route = "enx66778899aabb\t00000000\t0101A8C0\t0003\t0\t0\t1\t00000000\n";
        tree.file("proc/net/route", route);
        let list = NetworkReader::default().read(tree.root(), Instant::now());
        assert_eq!(names(&list.expect("interfaces")), ["enx 2", "enx", "wlx"]);
    }

    #[test]
    fn measures_the_speed_between_two_readings() {
        let mut reader = NetworkReader::default();
        let start = Instant::now();
        reader.read(machine(1000).root(), start);
        let later = start + Duration::from_secs(4);
        let list = reader
            .read(machine(3000).root(), later)
            .expect("interfaces");
        assert_eq!(
            names(&list),
            ["eth0", "rmnet0", "wlan0"],
            "no route: by name"
        );
        assert_eq!(list[0].rx_bytes_per_s, Some(500.0));
        assert_eq!(list[0].tx_bytes_per_s, Some(500.0));
    }

    #[test]
    fn finds_an_ipv6_only_default_route_and_skips_the_reject_one() {
        let tree = Tree::new();
        let zero = "0".repeat(32);
        let routes = format!(
            "{zero} 00 {zero} 00 {zero} ffffffff 00000001 00000000 00200200 lo\n\
             {zero} 00 {zero} 00 fe80 00000400 00000001 00000000 00000003 eth0\n"
        );
        tree.file("proc/net/ipv6_route", routes);
        assert_eq!(default_route(tree.root()).as_deref(), Some("eth0"));
    }

    #[test]
    fn knows_the_other_kinds_and_admits_not_knowing() {
        let tree = Tree::new();
        tree.file("sys/class/net/wwan0/type", "1")
            .file("sys/class/net/wwan0/uevent", "DEVTYPE=wwan\n")
            .file("sys/class/net/can0/type", "280");
        assert_eq!(kind(tree.root(), "wwan0"), Some(InterfaceKind::Cellular));
        assert_eq!(kind(tree.root(), "can0"), Some(InterfaceKind::Other));
        assert_eq!(kind(tree.root(), "gone"), None);
        assert_eq!(
            NetworkReader::default().read(tree.root(), Instant::now()),
            None
        );
    }
}
