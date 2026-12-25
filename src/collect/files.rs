//! Small readers of the kernel's files below the collector's root.

use std::path::Path;
use std::str::FromStr;

/// The content of a file, `None` when it cannot be read: absent, not ours, or the driver failed.
/// A program's name may be any bytes, so what is not UTF-8 is replaced and not refused.
pub fn text(root: &Path, path: &str) -> Option<String> {
    let bytes = std::fs::read(root.join(path)).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The content without the newline, or the NUL of a device tree property. Empty is `None`.
pub fn line(root: &Path, path: &str) -> Option<String> {
    let text = text(root, path)?;
    let line = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    (!line.is_empty()).then(|| line.to_owned())
}

/// A file that holds one value.
pub fn value<T: FromStr>(root: &Path, path: &str) -> Option<T> {
    line(root, path)?.parse().ok()
}

/// The `N` of every entry `<prefix>N<suffix>` of a directory, in numeric order.
pub fn numbered(root: &Path, dir: &str, prefix: &str, suffix: &str) -> Vec<u32> {
    let Ok(entries) = std::fs::read_dir(root.join(dir)) else {
        return Vec::new();
    };
    let number = |name: &str| {
        name.strip_prefix(prefix)?
            .strip_suffix(suffix)?
            .parse()
            .ok()
    };
    let mut numbers: Vec<u32> = entries
        .filter_map(|entry| number(entry.ok()?.file_name().to_str()?))
        .collect();
    numbers.sort_unstable();
    numbers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::testing::Tree;

    #[test]
    fn reads_a_line_and_its_value_without_the_padding() {
        let tree = Tree::new();
        tree.file("a", "  42\n")
            .file("dt", "handset\0")
            .file("empty", "\n");
        assert_eq!(value::<u32>(tree.root(), "a"), Some(42));
        assert_eq!(line(tree.root(), "dt").as_deref(), Some("handset"));
        assert_eq!(line(tree.root(), "empty"), None);
        assert_eq!(value::<u32>(tree.root(), "dt"), None);
        assert_eq!(text(tree.root(), "absent"), None);
    }

    #[test]
    fn keeps_a_file_that_is_not_utf8() {
        let tree = Tree::new();
        tree.file("comm", [b'a', 0xff, b'b']);
        assert_eq!(text(tree.root(), "comm").as_deref(), Some("a\u{fffd}b"));
    }

    #[test]
    fn lists_numbered_entries_in_numeric_order() {
        let tree = Tree::new();
        tree.file("d/cpu10", "")
            .file("d/cpu2", "")
            .file("d/cpufreq", "")
            .file("d/temp3_input", "")
            .file("d/temp3_label", "");
        assert_eq!(numbered(tree.root(), "d", "cpu", ""), [2, 10]);
        assert_eq!(numbered(tree.root(), "d", "temp", "_input"), [3]);
        assert!(numbered(tree.root(), "absent", "cpu", "").is_empty());
    }
}
