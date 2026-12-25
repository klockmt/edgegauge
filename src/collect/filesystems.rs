//! The size of a mounted filesystem, which no file of `/proc` tells.

use std::fmt;
use std::path::PathBuf;

/// Sizes as `df` counts them. `available` is what an ordinary user can still write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
}

pub trait Filesystems: fmt::Debug + Send + Sync {
    /// `None` when the mount cannot be asked, for instance below a directory closed to the agent.
    fn usage(&self, mount: &str) -> Option<Usage>;
}

#[derive(Debug)]
pub struct Statvfs {
    pub root: PathBuf,
}

impl Filesystems for Statvfs {
    fn usage(&self, mount: &str) -> Option<Usage> {
        let path = self.root.join(mount.trim_start_matches('/'));
        let stat = rustix::fs::statvfs(&path).ok()?;
        let bytes = |blocks: u64| blocks.checked_mul(stat.f_frsize);
        Some(Usage {
            total_bytes: bytes(stat.f_blocks)?,
            used_bytes: bytes(stat.f_blocks.saturating_sub(stat.f_bfree))?,
            available_bytes: bytes(stat.f_bavail)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::testing::Tree;

    #[test]
    fn asks_the_kernel_about_a_path_below_its_root() {
        let tree = Tree::new();
        let filesystems = Statvfs {
            root: tree.root().to_owned(),
        };
        let usage = filesystems.usage("/").expect("the temporary filesystem");
        assert!(usage.total_bytes > 0);
        assert!(usage.used_bytes <= usage.total_bytes);
        assert_eq!(filesystems.usage("/absent"), None);
    }
}
