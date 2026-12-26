//! The block devices that are mounted, from `/proc/self/mountinfo`.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mounted {
    /// `major:minor` as mountinfo gives it; the major is 0 for btrfs.
    pub number: String,
    /// The block device's path, such as `/dev/mapper/root`.
    pub source: String,
    /// The filesystem itself is read-only, not only this mount of it: a sandbox that remounts
    /// everything read-only for the agent does not show here.
    pub read_only: bool,
    /// Where it is mounted, the shortest path first.
    pub points: Vec<String>,
}

/// A filesystem and one place it is mounted at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    /// As in [`Mounted`].
    pub number: String,
    pub source: String,
    pub point: String,
}

struct Line<'a> {
    number: &'a str,
    /// What of the filesystem is mounted: all of it, a btrfs subvolume, or a directory of it.
    top: &'a str,
    subvolume: Option<&'a str>,
    point: String,
    kind: &'a str,
    source: &'a str,
    read_only: bool,
}

impl<'a> Line<'a> {
    fn parse(line: &'a str) -> Option<Line<'a>> {
        let (mount, filesystem) = line.split_once(" - ")?;
        let mut mount = mount.split(' ');
        let number = mount.nth(2)?;
        let top = mount.next()?;
        let point = unescaped(mount.next()?);
        let mut filesystem = filesystem.split(' ');
        let kind = filesystem.next()?;
        let source = filesystem.next()?;
        let mut options = filesystem.next()?.split(',');
        let read_only = options.clone().any(|option| option == "ro");
        let subvolume = options.find_map(|option| option.strip_prefix("subvol="));
        Some(Line {
            number,
            top,
            subvolume,
            point,
            kind,
            source,
            read_only,
        })
    }

    /// Of a block device, and not of a user's own program: that one names any source it likes,
    /// and could leave a question about its size unanswered for ever.
    fn is_disk(&self) -> bool {
        let by_a_program = self.kind == "fuse" || self.kind.starts_with("fuse.");
        self.source.starts_with("/dev/") && !by_a_program
    }
}

/// One entry per block device, however many times it is mounted: bind mounts and btrfs
/// subvolumes are the same disk. A mount hidden under a later one does not count.
pub fn block_devices(mountinfo: &str) -> Vec<Mounted> {
    let mut devices: BTreeMap<&str, Mounted> = BTreeMap::new();
    let real = visible(mountinfo).filter(Line::is_disk);
    for line in real {
        let device = devices.entry(line.number).or_insert_with(|| Mounted {
            number: line.number.to_owned(),
            source: line.source.to_owned(),
            read_only: line.read_only,
            points: Vec::new(),
        });
        device.points.push(line.point);
    }
    sorted(devices.into_values().collect())
}

/// The mounts of whole filesystems and subvolumes, the shortest path first. A directory mounted
/// somewhere else is left out: the agent's own sandbox makes such mounts, which only it sees.
pub fn whole(mountinfo: &str) -> Vec<Mount> {
    let is_whole = |l: &Line| l.top == l.subvolume.unwrap_or("/");
    let real = visible(mountinfo).filter(|l| l.is_disk() && is_whole(l));
    let mount = |l: Line| Mount {
        number: l.number.to_owned(),
        source: l.source.to_owned(),
        point: l.point,
    };
    let mut mounts: Vec<Mount> = real.map(mount).collect();
    mounts.sort_by(|a, b| (a.point.len(), &a.point).cmp(&(b.point.len(), &b.point)));
    mounts
}

/// The last mount of each point, which hides the others.
fn visible(mountinfo: &str) -> impl Iterator<Item = Line<'_>> {
    let lines = mountinfo.lines().filter_map(Line::parse);
    let on_top: BTreeMap<String, Line> = lines.map(|l| (l.point.clone(), l)).collect();
    on_top.into_values()
}

fn sorted(mut devices: Vec<Mounted>) -> Vec<Mounted> {
    for device in &mut devices {
        device
            .points
            .sort_by(|a, b| (a.len(), a).cmp(&(b.len(), b)));
    }
    devices.sort_by(|a, b| a.points.cmp(&b.points));
    devices
}

/// The kernel writes a space, tab, newline or backslash of a path as `\ooo`.
fn unescaped(path: &str) -> String {
    let mut parts = path.split('\\');
    let mut plain = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let code = part.get(..3).and_then(|o| u8::from_str_radix(o, 8).ok());
        match code {
            Some(code) => {
                plain.push(char::from(code));
                plain.push_str(&part[3..]);
            }
            None => plain.push_str(part),
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNTS: &str = "\
        21 1 0:28 /@ / rw shared:1 - btrfs /dev/mapper/root rw,subvol=/@\n\
        22 21 0:28 /@home /home rw - btrfs /dev/mapper/root rw,subvol=/@home\n\
        23 21 254:1 / /usr ro,nodev - erofs /dev/mapper/usr ro\n\
        24 21 259:1 / /boot rw - vfat /dev/nvme0n1p1 rw\n\
        25 24 259:1 /x /var/lib/a\\040b ro - vfat /dev/nvme0n1p1 rw\n\
        26 21 0:30 / /tmp rw - tmpfs tmpfs rw\n\
        27 21 8:1 / /data rw - ext4 /dev/sda1 rw\n\
        28 27 0:31 / /data rw - tmpfs tmpfs rw\n\
        garbage\n";

    #[test]
    fn keeps_one_entry_per_real_device() {
        let devices = block_devices(MOUNTS);
        let points: Vec<&[String]> = devices.iter().map(|d| d.points.as_slice()).collect();
        let wanted: [&[&str]; 3] = [&["/", "/home"], &["/boot", "/var/lib/a b"], &["/usr"]];
        assert_eq!(points, wanted);
    }

    #[test]
    fn leaves_out_a_directory_mounted_elsewhere() {
        let points: Vec<String> = whole(MOUNTS).into_iter().map(|m| m.point).collect();
        assert_eq!(points, ["/", "/usr", "/boot", "/home"]);
    }

    /// Any user may mount these where fusermount is installed, naming any source: their program
    /// answers `statvfs` whenever it likes. `fuseblk` takes root.
    #[test]
    fn leaves_out_what_a_user_can_mount() {
        let mounts = "\
            30 21 0:40 / /media/x rw - fuse /dev/sda9 rw,user_id=1000\n\
            31 21 0:41 / /media/y rw - fuse.sshfs /dev/sda9 rw,user_id=1000\n\
            32 21 8:2 / /media/ntfs rw - fuseblk /dev/sda2 rw\n";
        let points: Vec<_> = block_devices(mounts)
            .into_iter()
            .map(|d| d.points)
            .collect();
        assert_eq!(points, [["/media/ntfs"]]);
        assert_eq!(whole(mounts).len(), 1);
    }

    #[test]
    fn tells_a_read_only_filesystem_from_a_read_only_mount() {
        let devices = block_devices(MOUNTS);
        let read_only: Vec<bool> = devices.iter().map(|d| d.read_only).collect();
        assert_eq!(read_only, [false, false, true]);
    }

    #[test]
    fn undoes_the_escapes_and_keeps_what_is_not_one() {
        assert_eq!(unescaped(r"a\040b\134c"), r"a b\c");
        assert_eq!(unescaped(r"a\x"), "ax");
    }
}
