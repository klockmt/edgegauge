use std::time::Duration;

use super::*;
use crate::collect::testing::Tree;

/// The sizes of the mounts it was given; any other mount cannot be asked.
#[derive(Debug, Default)]
struct FakeFilesystems(HashMap<&'static str, Usage>);

impl Filesystems for FakeFilesystems {
    fn usage(&self, mount: &str) -> Option<Usage> {
        self.0.get(mount).copied()
    }
}

fn usage(total: u64, used: u64, available: u64) -> Usage {
    Usage {
        total_bytes: total,
        used_bytes: used,
        available_bytes: available,
    }
}

/// An image-based phone: btrfs over dm-crypt, a verity `/usr` and a boot partition.
fn phone(sectors: u64) -> Tree {
    let tree = Tree::new();
    let mounts = "1 0 0:28 /@ / rw - btrfs /dev/mapper/root rw\n\
        2 1 254:1 / /usr ro - erofs /dev/mapper/usr ro\n\
        3 1 259:1 / /boot rw - vfat /dev/sda1 rw\n";
    let stats = format!(
        "254 0 dm-0 1 0 {sectors} 0 1 0 {sectors} 0 0 0 0\n\
         259 1 sda1 1 0 8 0 1 0 8 0 0 0 0\n\
         7 0 loop0 short line\n"
    );
    tree.file("proc/self/mountinfo", mounts)
        .file("proc/diskstats", stats)
        .file("sys/block/dm-0/dm/name", "root\n");
    tree
}

fn sizes() -> FakeFilesystems {
    FakeFilesystems(HashMap::from([
        ("/", usage(1000, 600, 300)),
        ("/usr", usage(500, 500, 0)),
        ("/boot", usage(100, 25, 75)),
    ]))
}

#[test]
fn counts_like_df_and_leaves_the_full_image_out() {
    let tree = phone(0);
    let disks = DiskReader::default().read(tree.root(), &sizes(), Instant::now());
    let disks = disks.expect("disks");
    let mounts: Vec<&str> = disks.iter().map(|d| d.mount.as_str()).collect();
    assert_eq!(mounts, ["/", "/boot"]);
    assert_eq!(disks[0].total_bytes, Some(1000));
    assert_eq!(disks[0].used_pct, Some(600.0 * 100.0 / 900.0));
    assert_eq!(disks[1].used_pct, Some(25.0));
    assert_eq!(disks[0].read_bytes_per_s, None);
}

#[test]
fn measures_the_speed_through_device_mapper() {
    let mut reader = DiskReader::default();
    let start = Instant::now();
    reader.read(phone(0).root(), &sizes(), start);
    let later = start + Duration::from_secs(2);
    let disks = reader.read(phone(10).root(), &sizes(), later);
    let disks = disks.expect("disks");
    assert_eq!(disks[0].read_bytes_per_s, Some(2560.0));
    assert_eq!(disks[0].write_bytes_per_s, Some(2560.0));
    assert_eq!(disks[1].read_bytes_per_s, Some(0.0));
}

#[test]
fn keeps_a_full_disk_that_can_be_written() {
    let tree = phone(0);
    let full = FakeFilesystems(HashMap::from([("/boot", usage(100, 100, 0))]));
    let disks = DiskReader::default().read(tree.root(), &full, Instant::now());
    let boot = disks
        .expect("disks")
        .into_iter()
        .find(|d| d.mount == "/boot");
    assert_eq!(boot.and_then(|d| d.used_pct), Some(100.0));
}

#[test]
fn lists_a_disk_that_cannot_be_asked_and_hides_one_of_no_size() {
    let tree = phone(0);
    let none = FakeFilesystems(HashMap::from([("/boot", usage(0, 0, 0))]));
    let disks = DiskReader::default().read(tree.root(), &none, Instant::now());
    let disks = disks.expect("disks");
    let seen: Vec<(&str, Option<u64>)> = disks
        .iter()
        .map(|d| (d.mount.as_str(), d.total_bytes))
        .collect();
    assert_eq!(seen, [("/", None), ("/usr", None)]);
}

#[test]
fn knows_nothing_without_the_mount_table() {
    let tree = Tree::new();
    let read = DiskReader::default().read(tree.root(), &sizes(), Instant::now());
    assert_eq!(read, None);
}
