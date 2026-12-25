//! The temperatures of the power supplies. The kernel says what a supply is, so a battery or a
//! charger is told by that and not by a name. It shows such a temperature up to three times: in the
//! supply's own files, in its hwmon device and in a thermal zone of its name. The files are read.

use std::collections::BTreeSet;
use std::path::Path;

use super::{celsius, sensor};
use crate::api::{SensorKind, Temperature};
use crate::collect::files;

const SUPPLIES: &str = "sys/class/power_supply";
/// These files give tenths of a degree.
const PER_DEGREE: f64 = 10.0;

pub fn names(root: &Path) -> BTreeSet<String> {
    let Ok(entries) = std::fs::read_dir(root.join(SUPPLIES)) else {
        return BTreeSet::new();
    };
    let name =
        |entry: std::io::Result<std::fs::DirEntry>| entry.ok()?.file_name().into_string().ok();
    entries.filter_map(name).collect()
}

/// The supply's temperature under its own name, and the air's around it where it has that.
pub fn sensors(root: &Path, supply: &str) -> Vec<Temperature> {
    let dir = format!("{SUPPLIES}/{supply}");
    let of = |(file, suffix): (&str, &str)| {
        let path = format!("{dir}/{file}");
        if !root.join(&path).exists() {
            return None;
        }
        let mut found = sensor(
            format!("{supply}{suffix}"),
            celsius(root, &path, PER_DEGREE),
        );
        found.kind = match suffix.is_empty() {
            true => kind(root, &dir),
            false => SensorKind::Other,
        };
        Some(found)
    };
    let files = [("temp", ""), ("temp_ambient", " ambient")];
    files.into_iter().filter_map(of).collect()
}

/// A mouse's or a headset's battery, of scope `Device`, is not the machine's.
fn kind(root: &Path, dir: &str) -> SensorKind {
    let line = |file: &str| files::line(root, &format!("{dir}/{file}"));
    if line("scope").as_deref() == Some("Device") {
        return SensorKind::Other;
    }
    match line("type").as_deref() {
        Some("Battery" | "UPS") => SensorKind::Battery,
        Some("Mains" | "USB" | "Wireless") => SensorKind::Charger,
        _ => SensorKind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::testing::Tree;

    fn supply(tree: &Tree, name: &str, files: &[(&str, &str)]) {
        for (file, content) in files {
            tree.file(&format!("{SUPPLIES}/{name}/{file}"), content);
        }
    }

    fn read(tree: &Tree) -> Vec<(String, SensorKind, Option<f64>)> {
        let all = names(tree.root()).into_iter();
        let found = all.flat_map(|name| sensors(tree.root(), &name));
        found.map(|s| (s.name, s.kind, s.temperature_c)).collect()
    }

    #[test]
    fn tells_a_battery_and_a_charger_by_their_type() {
        let tree = Tree::new();
        supply(&tree, "a", &[("type", "Mains\n"), ("temp", "412\n")]);
        supply(&tree, "b", &[("type", "Battery"), ("temp", "294")]);
        supply(
            &tree,
            "c",
            &[("type", "Battery"), ("temp", "251"), ("scope", "Device")],
        );
        supply(&tree, "d", &[("type", "USB")]);
        let wanted = [
            ("a".to_owned(), SensorKind::Charger, Some(41.2)),
            ("b".to_owned(), SensorKind::Battery, Some(29.4)),
            ("c".to_owned(), SensorKind::Other, Some(25.1)),
        ];
        assert_eq!(read(&tree), wanted);
    }

    #[test]
    fn does_not_take_the_air_around_a_battery_for_the_battery() {
        let tree = Tree::new();
        let gauge = [
            ("type", "Battery"),
            ("temp", "310"),
            ("temp_ambient", "440"),
        ];
        supply(&tree, "BAT0", &gauge);
        let wanted = [
            ("BAT0".to_owned(), SensorKind::Battery, Some(31.0)),
            ("BAT0 ambient".to_owned(), SensorKind::Other, Some(44.0)),
        ];
        assert_eq!(read(&tree), wanted);
    }

    #[test]
    fn has_no_supply_without_the_directory() {
        assert!(names(Tree::new().root()).is_empty());
    }
}
