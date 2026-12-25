//! The tree of block devices, as `lsblk` shows it, from `/sys/class/block`.

use std::collections::BTreeMap;
use std::path::Path;

use super::files;
use super::mounts::{self, Mount};
use crate::api::BlockDevice;

/// The unit of a device's `size`, whatever its own sector size.
const SECTOR_BYTES: u64 = 512;
const DEVICES: &str = "sys/class/block";

struct Device {
    /// `major` and `minor`: the order of `lsblk`.
    number: (u32, u32),
    /// The disk a partition is on.
    disk: Option<String>,
    /// The devices made of this one: a mapping, a RAID.
    holders: Vec<String>,
    shown: BlockDevice,
}

/// By the kernel's name, such as `dm-0`.
type Devices = BTreeMap<String, Device>;

/// `None` where the kernel's list cannot be read. A device made of two others is below both.
pub fn read(root: &Path) -> Option<Vec<BlockDevice>> {
    let names = names(root, DEVICES)?;
    let mountinfo = files::text(root, "proc/self/mountinfo").unwrap_or_default();
    let mounts = mounts::whole(&mountinfo);
    let swaps = files::text(root, "proc/swaps").unwrap_or_default();
    let device = |name: String| Some((name.clone(), device(root, &name, &mounts, &swaps)?));
    let devices: Devices = names.into_iter().filter_map(device).collect();
    let on_top = devices.iter().filter(|(name, _)| !is_below(name, &devices));
    Some(trees(on_top.map(|(name, _)| name.as_str()), &devices))
}

fn names(root: &Path, dir: &str) -> Option<Vec<String>> {
    let entries = std::fs::read_dir(root.join(dir)).ok()?;
    let names = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
    Some(names.collect())
}

/// `None` for what `lsblk` hides too: a RAM disk, and a device of no size, such as a free loop.
fn device(root: &Path, name: &str, mounts: &[Mount], swaps: &str) -> Option<Device> {
    let dir = format!("{DEVICES}/{name}");
    let sectors: u64 = files::value(root, &format!("{dir}/size"))?;
    if sectors == 0 || name.starts_with("ram") {
        return None;
    }
    let number = files::line(root, &format!("{dir}/dev"))?;
    let (major, minor) = number.split_once(':')?;
    let mapped = files::line(root, &format!("{dir}/dm/name"));
    let is_it = |path: &str| {
        let mapper = path.strip_prefix("/dev/mapper/");
        mapper.map_or(path.strip_prefix("/dev/") == Some(name), |m| {
            mapped.as_deref() == Some(m)
        })
    };
    let here = mounts
        .iter()
        .filter(|m| m.number == number || is_it(&m.source));
    let disk = disk_of(root, &dir);
    Some(Device {
        number: (major.parse().ok()?, minor.parse().ok()?),
        holders: names(root, &format!("{dir}/holders")).unwrap_or_default(),
        shown: BlockDevice {
            kind: kind(root, &dir, name, disk.is_some()),
            size_bytes: sectors.checked_mul(SECTOR_BYTES)?,
            mounts: here.map(|m| m.point.clone()).collect(),
            swap: swaps
                .lines()
                .any(|line| line.split_whitespace().next().is_some_and(is_it)),
            name: mapped.unwrap_or_else(|| name.to_owned()),
            children: Vec::new(),
        },
        disk,
    })
}

/// A partition's directory is inside its disk's.
fn disk_of(root: &Path, dir: &str) -> Option<String> {
    files::line(root, &format!("{dir}/partition"))?;
    let real = std::fs::read_link(root.join(dir)).ok()?;
    Some(real.parent()?.file_name()?.to_str()?.to_owned())
}

/// The words of `lsblk`.
fn kind(root: &Path, dir: &str, name: &str, is_partition: bool) -> String {
    if is_partition {
        return "part".to_owned();
    }
    if name.starts_with("dm-") {
        // "CRYPT-LUKS2-…", "LVM-…": who made the mapping comes first.
        let uuid = files::line(root, &format!("{dir}/dm/uuid")).unwrap_or_default();
        let maker = uuid.split_once('-').map_or("dm", |(maker, _)| maker);
        return maker.to_lowercase();
    }
    let raid = files::line(root, &format!("{dir}/md/level"));
    let known = [("loop", "loop"), ("sr", "rom")];
    let known = known.iter().find(|(prefix, _)| name.starts_with(prefix));
    raid.unwrap_or_else(|| known.map_or("disk", |(_, word)| word).to_owned())
}

fn is_below(name: &str, devices: &Devices) -> bool {
    let disk = devices[name].disk.as_ref();
    let held = |device: &Device| device.holders.iter().any(|holder| holder == name);
    disk.is_some_and(|disk| devices.contains_key(disk)) || devices.values().any(held)
}

fn trees<'a>(names: impl Iterator<Item = &'a str>, devices: &'a Devices) -> Vec<BlockDevice> {
    let mut found: Vec<(&str, &Device)> = names
        .filter_map(|name| Some((name, devices.get(name)?)))
        .collect();
    found.sort_by_key(|(_, device)| device.number);
    let tree = |(name, device): (&str, &'a Device)| {
        let on_it = |(_, other): &(&String, &Device)| other.disk.as_deref() == Some(name);
        let partitions = devices.iter().filter(on_it).map(|(name, _)| name.as_str());
        let below = partitions.chain(device.holders.iter().map(String::as_str));
        BlockDevice {
            children: trees(below.collect::<Vec<_>>().into_iter(), devices),
            ..device.shown.clone()
        }
    };
    found.into_iter().map(tree).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::testing::Tree;

    /// A disk with 12 partitions, the last one encrypted, swap in memory and what is not shown.
    fn machine() -> Tree {
        let tree = Tree::new();
        let device = |path: &str, number: &str, sectors: u64| {
            let name = path.rsplit('/').next().unwrap();
            let dir = format!("sys/devices/{path}");
            tree.file(&format!("{dir}/dev"), format!("{number}\n"))
                .file(&format!("{dir}/size"), format!("{sectors}\n"))
                .link(
                    &format!("sys/class/block/{name}"),
                    &format!("../../devices/{path}"),
                );
            dir
        };
        device("sda", "8:0", 1000);
        for (at, minor) in [(1, 1), (2, 2), (12, 12)] {
            let dir = device(&format!("sda/sda{at}"), &format!("8:{minor}"), 100);
            tree.file(&format!("{dir}/partition"), format!("{at}\n"));
        }
        tree.file("sys/devices/sda/sda12/holders/dm-0/x", "");
        let mapped = device("dm-0", "253:0", 90);
        tree.file(&format!("{mapped}/dm/name"), "root\n")
            .file(&format!("{mapped}/dm/uuid"), "CRYPT-LUKS2-0-root\n");
        device("zram0", "252:0", 8);
        device("loop0", "7:0", 0);
        device("ram0", "1:0", 8);
        tree.file("proc/swaps", "Filename Type\n/dev/zram0 partition 1 0 100\n")
            .file(
                "proc/self/mountinfo",
                "1 0 0:28 /@ / rw - btrfs /dev/mapper/root rw,subvol=/@\n\
                 2 1 0:28 /@home /home rw - btrfs /dev/mapper/root rw,subvol=/@home\n\
                 3 1 0:28 /@/var/lib/private/x /var/lib/x rw - btrfs /dev/mapper/root rw,subvol=/@\n\
                 4 1 8:1 / /boot rw - vfat /dev/sda1 rw\n",
            );
        tree
    }

    /// Each device as `lsblk` prints it, two spaces for each level.
    fn lines(devices: &[BlockDevice], depth: usize) -> Vec<String> {
        let one = |d: &BlockDevice| {
            let swap = if d.swap { " [SWAP]" } else { "" };
            let mounts = d.mounts.join(",");
            let line = format!("{} {} {} {mounts}{swap}", d.name, d.size_bytes, d.kind);
            let own = format!("{}{}", "  ".repeat(depth), line.trim_end());
            [vec![own], lines(&d.children, depth + 1)].concat()
        };
        devices.iter().flat_map(one).collect()
    }

    #[test]
    fn shows_the_tree_that_lsblk_shows() {
        let found = read(machine().root()).unwrap();
        let wanted = [
            "sda 512000 disk",
            "  sda1 51200 part /boot",
            "  sda2 51200 part",
            "  sda12 51200 part",
            "    root 46080 crypt /,/home",
            "zram0 4096 disk  [SWAP]",
        ];
        assert_eq!(lines(&found, 0), wanted);
    }

    #[test]
    fn is_unknown_without_the_kernels_list() {
        assert_eq!(read(Tree::new().root()), None);
    }
}
