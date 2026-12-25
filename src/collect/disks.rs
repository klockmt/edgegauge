//! The mounted disks: size as `df` counts it, and speed from `/proc/diskstats`.
//!
//! A read-only filesystem with no free block is an image (the `/usr` of an immutable system, a
//! squashfs): it is full by construction and is not listed.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use super::files;
use super::filesystems::{Filesystems, Usage};
use super::mounts::{self, Mounted};
use super::rates::{Rates, Totals};
use crate::api::Disk;

/// The unit of `diskstats`, whatever the device's own sector size.
const SECTOR_BYTES: u64 = 512;

#[derive(Debug, Default)]
pub struct DiskReader {
    rates: Rates,
}

/// What `diskstats` says of every block device.
#[derive(Default)]
struct Counters {
    /// By `major:minor`.
    bytes: HashMap<String, Totals>,
    /// The `major:minor` of a kernel name such as `dm-0`.
    numbers: HashMap<String, String>,
}

impl DiskReader {
    pub fn read(
        &mut self,
        root: &Path,
        filesystems: &dyn Filesystems,
        now: Instant,
    ) -> Option<Vec<Disk>> {
        let mountinfo = files::text(root, "proc/self/mountinfo")?;
        let counters = counters(root);
        let speeds = self.rates.since_last(now, counters.bytes.clone());
        let listed = |device: Mounted| {
            let (mount, usage) = measured(&device, filesystems)?;
            let number = diskstats_number(root, &device, &counters).unwrap_or_default();
            let speed = speeds.get(&number).copied().unwrap_or_default();
            Some(disk(mount, usage, speed))
        };
        let devices = mounts::block_devices(&mountinfo).into_iter();
        Some(devices.filter_map(listed).collect())
    }
}

/// The first mount point that answers. `None` for what is not listed: a filesystem of no size,
/// which `df` hides too, and a full read-only image.
fn measured(device: &Mounted, filesystems: &dyn Filesystems) -> Option<(String, Option<Usage>)> {
    let answered = device
        .points
        .iter()
        .find_map(|point| Some((point.clone(), filesystems.usage(point)?)));
    match answered {
        Some((_, usage)) if usage.total_bytes == 0 => None,
        Some((_, usage)) if device.read_only && usage.used_bytes == usage.total_bytes => None,
        Some((point, usage)) => Some((point, Some(usage))),
        None => Some((device.points.first()?.clone(), None)),
    }
}

fn disk(mount: String, usage: Option<Usage>, speed: [Option<f64>; 2]) -> Disk {
    let used_pct = usage.and_then(|u| {
        let usable = u.used_bytes.checked_add(u.available_bytes)?;
        (usable > 0).then(|| u.used_bytes as f64 * 100.0 / usable as f64)
    });
    Disk {
        mount,
        total_bytes: usage.map(|u| u.total_bytes),
        used_bytes: usage.map(|u| u.used_bytes),
        available_bytes: usage.map(|u| u.available_bytes),
        used_pct,
        read_bytes_per_s: speed[0],
        write_bytes_per_s: speed[1],
    }
}

fn counters(root: &Path) -> Counters {
    let mut counters = Counters::default();
    let text = files::text(root, "proc/diskstats").unwrap_or_default();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [major, minor, name, _, _, read, _, _, _, written, ..] = fields[..] else {
            continue;
        };
        let bytes = |sectors: &str| sectors.parse::<u64>().ok()?.checked_mul(SECTOR_BYTES);
        let Some((read, written)) = bytes(read).zip(bytes(written)) else {
            continue;
        };
        let number = format!("{major}:{minor}");
        counters.numbers.insert(name.to_owned(), number.clone());
        counters.bytes.insert(number, [read, written]);
    }
    counters
}

/// btrfs mounts under a number of its own, so its device is found by name.
fn diskstats_number(root: &Path, device: &Mounted, counters: &Counters) -> Option<String> {
    if counters.bytes.contains_key(&device.number) {
        return Some(device.number.clone());
    }
    let name = device.source.rsplit('/').next()?;
    let name = match device.source.starts_with("/dev/mapper/") {
        true => mapped(root, name)?,
        false => name.to_owned(),
    };
    counters.numbers.get(&name).cloned()
}

/// The `dm-N` behind a device-mapper name, asked of `/sys` as `/dev` may be hidden from us.
fn mapped(root: &Path, mapper: &str) -> Option<String> {
    let numbers = files::numbered(root, "sys/block", "dm-", "");
    let is_it = |number: &u32| {
        let name = files::line(root, &format!("sys/block/dm-{number}/dm/name"));
        name.as_deref() == Some(mapper)
    };
    let number = numbers.into_iter().find(is_it)?;
    Some(format!("dm-{number}"))
}

#[cfg(test)]
mod tests;
