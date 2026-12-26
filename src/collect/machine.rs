//! What the machine is: its names, versions, uptime and kind.

use std::path::Path;

use super::files;
use crate::api::{Machine, MachineKind};

pub fn read(root: &Path) -> Machine {
    let kernel_value = |name: &str| files::line(root, &format!("proc/sys/kernel/{name}"));
    Machine {
        name: kernel_value("hostname"),
        kind: kind(root),
        os: os(root),
        kernel: kernel_value("osrelease"),
        arch: kernel_value("arch"),
        uptime_s: uptime(root),
    }
}

fn uptime(root: &Path) -> Option<u64> {
    let line = files::line(root, "proc/uptime")?;
    let seconds: f64 = line.split_whitespace().next()?.parse().ok()?;
    Some(seconds as u64)
}

/// The value of `KEY=value` in a shell-like file, without its quotes.
fn assigned(text: &str, key: &str) -> Option<String> {
    let value = text
        .lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))?;
    let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
    (!value.is_empty()).then(|| value.to_owned())
}

fn os(root: &Path) -> Option<String> {
    let text =
        files::text(root, "etc/os-release").or_else(|| files::text(root, "usr/lib/os-release"))?;
    if let Some(pretty) = assigned(&text, "PRETTY_NAME") {
        return Some(pretty);
    }
    let name = assigned(&text, "NAME")?;
    match assigned(&text, "VERSION_ID") {
        Some(version) => Some(format!("{name} {version}")),
        None => Some(name),
    }
}

/// What the owner declared wins over what the firmware says.
fn kind(root: &Path) -> MachineKind {
    let declared = files::text(root, "etc/machine-info");
    let chassis = declared
        .and_then(|text| assigned(&text, "CHASSIS"))
        .or_else(|| files::line(root, "sys/firmware/devicetree/base/chassis-type"))
        .or_else(|| dmi_chassis(root));
    match chassis.as_deref() {
        Some("handset" | "tablet") => MachineKind::Phone,
        Some("laptop" | "convertible") => MachineKind::Laptop,
        Some("desktop") => MachineKind::Desktop,
        _ => MachineKind::Server,
    }
}

/// The SMBIOS chassis types, under the words of `machine-info`.
fn dmi_chassis(root: &Path) -> Option<String> {
    let word = match files::value(root, "sys/class/dmi/id/chassis_type")? {
        11 => "handset",
        30 => "tablet",
        8 | 9 | 10 | 14 => "laptop",
        31 | 32 => "convertible",
        // Some hypervisors say desktop (3): a virtual machine is a server unless its owner says otherwise.
        3..=7 | 13 | 35 | 36 if !is_virtual(root) => "desktop",
        _ => return None,
    };
    Some(word.to_owned())
}

/// Told by the processor, on x86: the word `hypervisor` among its flags.
fn is_virtual(root: &Path) -> bool {
    let cpus = files::text(root, "proc/cpuinfo").unwrap_or_default();
    let flags = cpus.lines().find(|l| l.starts_with("flags"));
    flags.is_some_and(|l| l.split_whitespace().any(|flag| flag == "hypervisor"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::testing::Tree;

    #[test]
    fn reads_the_names_versions_and_uptime() {
        let tree = Tree::new();
        tree.file("proc/sys/kernel/hostname", "moto\n")
            .file("proc/sys/kernel/osrelease", "7.3.0\n")
            .file("proc/sys/kernel/arch", "aarch64\n")
            .file("proc/uptime", "1096860.53 900.1\n")
            .file(
                "etc/os-release",
                "NAME=Duranium\nPRETTY_NAME=\"Duranium 26\"\n",
            );
        let wanted = Machine {
            name: Some("moto".to_owned()),
            kind: MachineKind::Server,
            os: Some("Duranium 26".to_owned()),
            kernel: Some("7.3.0".to_owned()),
            arch: Some("aarch64".to_owned()),
            uptime_s: Some(1_096_860),
        };
        assert_eq!(read(tree.root()), wanted);
    }

    #[test]
    fn names_the_system_without_a_pretty_name() {
        let tree = Tree::new();
        tree.file(
            "usr/lib/os-release",
            "NAME='Oracle Linux'\nVERSION_ID=10.3\n",
        );
        assert_eq!(os(tree.root()).as_deref(), Some("Oracle Linux 10.3"));
        tree.file("usr/lib/os-release", "NAME=Arch\n");
        assert_eq!(os(tree.root()).as_deref(), Some("Arch"));
        tree.file("usr/lib/os-release", "ID=x\n");
        assert_eq!(os(tree.root()), None);
    }

    #[test]
    fn knows_the_kind_by_the_device_tree_or_the_firmware() {
        let tree = Tree::new();
        assert_eq!(kind(tree.root()), MachineKind::Server);
        tree.file("sys/firmware/devicetree/base/chassis-type", "handset\0");
        assert_eq!(kind(tree.root()), MachineKind::Phone);
        let pc = Tree::new();
        for (chassis, wanted) in [
            ("11", MachineKind::Phone),
            ("10", MachineKind::Laptop),
            ("31", MachineKind::Laptop),
            ("3", MachineKind::Desktop),
            ("35", MachineKind::Desktop),
            ("23", MachineKind::Server),
            ("1", MachineKind::Server),
        ] {
            pc.file("sys/class/dmi/id/chassis_type", chassis);
            assert_eq!(kind(pc.root()), wanted, "{chassis}");
        }
    }

    #[test]
    fn a_virtual_machine_that_says_desktop_is_a_server() {
        let tree = Tree::new();
        tree.file("sys/class/dmi/id/chassis_type", "3\n").file(
            "proc/cpuinfo",
            "processor\t: 0\nflags\t\t: fpu hypervisor lm\n",
        );
        assert_eq!(kind(tree.root()), MachineKind::Server);
    }

    #[test]
    fn lets_the_owner_say_what_the_machine_is() {
        let tree = Tree::new();
        tree.file("sys/firmware/devicetree/base/chassis-type", "handset\0")
            .file("etc/machine-info", "CHASSIS=server\n");
        assert_eq!(kind(tree.root()), MachineKind::Server);
    }
}
