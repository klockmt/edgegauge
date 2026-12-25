//! Memory and swap from `/proc/meminfo`.

use std::path::Path;

use super::files;
use crate::api::Memory;

pub fn read(root: &Path) -> Memory {
    let text = files::text(root, "proc/meminfo").unwrap_or_default();
    let bytes = |name: &str| {
        let line = text
            .lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))?;
        let kib: u64 = line.split_whitespace().next()?.parse().ok()?;
        kib.checked_mul(1024)
    };
    let (total, available) = (bytes("MemTotal"), bytes("MemAvailable"));
    let (swap_total, swap_free) = (bytes("SwapTotal"), bytes("SwapFree"));
    Memory {
        total_bytes: total,
        used_bytes: total.zip(available).map(|(t, a)| t.saturating_sub(a)),
        available_bytes: available,
        swap_total_bytes: swap_total,
        swap_used_bytes: swap_total.zip(swap_free).map(|(t, f)| t.saturating_sub(f)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::testing::Tree;

    #[test]
    fn counts_used_as_total_minus_available() {
        let tree = Tree::new();
        tree.file(
            "proc/meminfo",
            "MemTotal:  1000 kB\nMemFree:  100 kB\nMemAvailable:  400 kB\n\
             SwapCached:  5 kB\nSwapTotal:  200 kB\nSwapFree:  150 kB\n",
        );
        let wanted = Memory {
            total_bytes: Some(1_024_000),
            used_bytes: Some(614_400),
            available_bytes: Some(409_600),
            swap_total_bytes: Some(204_800),
            swap_used_bytes: Some(51_200),
        };
        assert_eq!(read(tree.root()), wanted);
    }

    #[test]
    fn guesses_nothing_that_is_not_there() {
        let tree = Tree::new();
        tree.file("proc/meminfo", "MemTotal:  1000 kB\nSwapTotal: x kB\n");
        let memory = read(tree.root());
        assert_eq!(memory.total_bytes, Some(1_024_000));
        assert_eq!(memory.used_bytes, None);
        assert_eq!(memory.swap_total_bytes, None);
    }
}
