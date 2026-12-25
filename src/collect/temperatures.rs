//! Temperatures from the thermal zones and from hwmon.
//!
//! The kernel also shows each thermal zone as a hwmon device; those copies are skipped, told by
//! their `device` link. A sensor that fails or reports nonsense is listed with no temperature.
//!
//! On some chips a read is a command to the device: it takes milliseconds and can keep a drive
//! from saving power. Those are asked at most every 9 s, and repeat their last value between.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use super::files;
use crate::api::{SensorKind, Temperature};

const ZONES: &str = "sys/class/thermal";
const HWMON: &str = "sys/class/hwmon";

/// NVMe, SATA and UFS drives, and the sensors of memory modules on the I2C bus.
const SLOW_CHIPS: [&str; 5] = ["nvme", "drivetemp", "ufs", "spd5118", "jc42"];
/// Just under the sample interval, so that a tick a few ms early does not repeat a sample.
const SLOW_EVERY: Duration = Duration::from_secs(9);

#[derive(Debug, Default)]
pub struct TemperatureReader {
    /// When each slow sensor was last asked and what it said, by its file.
    slow: HashMap<String, (Instant, Option<f64>)>,
}

/// The hottest of the CPU's sensors: one core at its limit is what matters.
pub fn of_cpu(sensors: &[Temperature]) -> Option<f64> {
    let cpu = sensors.iter().filter(|s| s.kind == SensorKind::Cpu);
    cpu.filter_map(|s| s.temperature_c).reduce(f64::max)
}

fn zones(root: &Path) -> Vec<Temperature> {
    let zone = |number| {
        let dir = format!("{ZONES}/thermal_zone{number}");
        let name = files::line(root, &format!("{dir}/type"));
        let name = name.unwrap_or_else(|| format!("thermal_zone{number}"));
        sensor(name, celsius(root, &format!("{dir}/temp")))
    };
    let numbers = files::numbered(root, ZONES, "thermal_zone", "");
    numbers.into_iter().map(zone).collect()
}

impl TemperatureReader {
    /// `None` when the machine shows neither directory.
    pub fn read(&mut self, root: &Path, now: Instant) -> Option<Vec<Temperature>> {
        if !root.join(ZONES).is_dir() && !root.join(HWMON).is_dir() {
            return None;
        }
        let mut sensors = zones(root);
        for number in files::numbered(root, HWMON, "hwmon", "") {
            sensors.extend(self.device(root, number, now));
        }
        Some(unique(sensors))
    }

    /// The sensors of one hwmon device, none when it only repeats a thermal zone.
    fn device(&mut self, root: &Path, number: u32, now: Instant) -> Vec<Temperature> {
        let dir = format!("{HWMON}/hwmon{number}");
        if repeats_a_zone(root, &dir) {
            return Vec::new();
        }
        let chip = files::line(root, &format!("{dir}/name"));
        let chip = chip.unwrap_or_else(|| format!("hwmon{number}"));
        let inputs = files::numbered(root, &dir, "temp", "_input");
        let labels = labels(root, &dir, &inputs);
        let input = |(n, label): (&u32, &Option<String>)| {
            let name = name_of(&chip, label.as_deref(), *n, inputs.len() == 1);
            let path = format!("{dir}/temp{n}_input");
            let mut found = sensor(name, self.value(root, &chip, path, now));
            if label.as_deref().is_some_and(|l| is_extra(l, &labels)) {
                found.kind = SensorKind::Other;
            }
            found
        };
        inputs.iter().zip(&labels).map(input).collect()
    }

    fn value(&mut self, root: &Path, chip: &str, path: String, now: Instant) -> Option<f64> {
        if !SLOW_CHIPS.contains(&chip) {
            return celsius(root, &path);
        }
        match self.slow.get(&path) {
            Some((asked, value)) if now.saturating_duration_since(*asked) < SLOW_EVERY => *value,
            _ => {
                let value = celsius(root, &path);
                self.slow.insert(path, (now, value));
                value
            }
        }
    }
}

fn labels(root: &Path, dir: &str, inputs: &[u32]) -> Vec<Option<String>> {
    let label = |n: &u32| files::line(root, &format!("{dir}/temp{n}_label"));
    inputs.iter().map(label).collect()
}

fn name_of(chip: &str, label: Option<&str>, input: u32, alone: bool) -> String {
    match label {
        Some(label) => format!("{chip} {label}"),
        None if alone => chip.to_owned(),
        None => format!("{chip} temp{input}"),
    }
}

/// A sensor that does not speak for its chip, and so must not stand for its kind. An NVMe drive
/// holds its limits against `Composite`; a numbered sensor of it may run 30 °C hotter. An AMD
/// processor's `Tctl` steers the fans and on some models sits up to 27 °C above the die, which
/// those export as `Tdie`. A power supply's `ambient temp` is the air around it.
fn is_extra(label: &str, chip: &[Option<String>]) -> bool {
    let has = |wanted: &str| chip.iter().flatten().any(|l| l == wanted);
    let outranked = has("Composite") && label != "Composite" || has("Tdie") && label == "Tctl";
    outranked || label == "ambient temp"
}

fn repeats_a_zone(root: &Path, dir: &str) -> bool {
    let Ok(target) = std::fs::read_link(root.join(dir).join("device")) else {
        return false;
    };
    let name = target.file_name().and_then(|n| n.to_str());
    name.is_some_and(|n| n.starts_with("thermal_zone"))
}

/// The files give millidegrees. Exactly zero is what a sensor that is off says.
fn celsius(root: &Path, path: &str) -> Option<f64> {
    let milli: i64 = files::value(root, path)?;
    let degrees = milli as f64 / 1000.0;
    (milli != 0 && degrees > -40.0 && degrees < 150.0).then_some(degrees)
}

fn sensor(name: String, temperature_c: Option<f64>) -> Temperature {
    // A name is also the id of a history series, which takes no control character.
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    Temperature {
        kind: kind(&name.to_ascii_lowercase()),
        name,
        temperature_c,
    }
}

const CPU: [&str; 7] = [
    "cpu",
    "coretemp",
    "k10temp",
    "zenpower",
    "x86_pkg_temp",
    "soc-",
    "soc_",
];
const MEMORY: [&str; 4] = ["ddr", "dram", "spd5118", "jc42"];
const STORAGE: [&str; 4] = ["nvme", "drivetemp", "ufs", "emmc"];

fn kind(name: &str) -> SensorKind {
    let starts = |prefixes: &[&str]| prefixes.iter().any(|p| name.starts_with(p));
    if starts(&CPU) {
        SensorKind::Cpu
    } else if starts(&MEMORY) {
        SensorKind::Memory
    } else if starts(&STORAGE) {
        SensorKind::Storage
    } else if starts(&["bat"]) || name.contains("batt") {
        SensorKind::Battery
    } else if name.contains("charg") || name.contains("chg") {
        SensorKind::Charger
    } else {
        SensorKind::Other
    }
}

/// The second sensor of a name is `name 2`, and so on.
fn unique(mut sensors: Vec<Temperature>) -> Vec<Temperature> {
    let mut taken = HashSet::new();
    for sensor in &mut sensors {
        let name = sensor.name.clone();
        let mut number = 1;
        while !taken.insert(sensor.name.clone()) {
            number += 1;
            sensor.name = format!("{name} {number}");
        }
    }
    sensors
}

#[cfg(test)]
mod tests;
