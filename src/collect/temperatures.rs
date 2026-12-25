//! Temperatures from the thermal zones, from hwmon and from the power supplies.
//!
//! The kernel also shows each thermal zone as a hwmon device, and a supply's temperature as one and
//! as a zone too; each sensor is listed once. The hwmon copies are told by their `device` link. A
//! sensor that fails or reports nonsense is listed with no temperature.
//!
//! On some chips a read is a command to the device: it takes milliseconds and can keep a drive
//! from saving power. Those are asked at most every 9 s, and repeat their last value between.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

mod supplies;

use super::files;
use crate::api::{SensorKind, Temperature};

const ZONES: &str = "sys/class/thermal";
const HWMON: &str = "sys/class/hwmon";
/// Zones and hwmon give millidegrees.
const MILLI: f64 = 1000.0;

/// NVMe, SATA and UFS drives, the sensors of memory modules on the I2C bus, and Qualcomm's Wi-Fi,
/// whose firmware may take up to 5 s to answer.
const SLOW_CHIPS: [&str; 6] = [
    "nvme",
    "drivetemp",
    "ufs",
    "spd5118",
    "jc42",
    "ath10k_hwmon",
];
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
        sensor(name, celsius(root, &format!("{dir}/temp"), MILLI))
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
        let supplies = supplies::names(root);
        let of_supply = |name: &String| supplies::sensors(root, name);
        let supplied: Vec<Temperature> = supplies.iter().flat_map(of_supply).collect();
        let mut sensors = zones(root);
        sensors.retain(|zone| !supplied.iter().any(|s| s.name == zone.name));
        let chips = files::numbered(root, HWMON, "hwmon", "").into_iter();
        for number in chips.filter(|n| !is_a_copy(root, *n, &supplies)) {
            sensors.extend(self.device(root, number, now));
        }
        sensors.extend(supplied);
        Some(unique(sensors))
    }

    /// The sensors of one hwmon device.
    fn device(&mut self, root: &Path, number: u32, now: Instant) -> Vec<Temperature> {
        let dir = format!("{HWMON}/hwmon{number}");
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
            return celsius(root, &path, MILLI);
        }
        match self.slow.get(&path) {
            Some((asked, value)) if now.saturating_duration_since(*asked) < SLOW_EVERY => *value,
            _ => {
                let value = celsius(root, &path, MILLI);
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
/// those export as `Tdie`.
fn is_extra(label: &str, chip: &[Option<String>]) -> bool {
    let has = |wanted: &str| chip.iter().flatten().any(|l| l == wanted);
    has("Composite") && label != "Composite" || has("Tdie") && label == "Tctl"
}

/// Whether a hwmon device belongs to a thermal zone or to a power supply, which are read themselves.
fn is_a_copy(root: &Path, number: u32, supplies: &BTreeSet<String>) -> bool {
    let link = format!("{HWMON}/hwmon{number}/device");
    let Ok(target) = std::fs::read_link(root.join(link)) else {
        return false;
    };
    let name = target.file_name().and_then(|n| n.to_str());
    name.is_some_and(|n| n.starts_with("thermal_zone") || supplies.contains(n))
}

/// Exactly zero is what a sensor that is off says.
fn celsius(root: &Path, path: &str, per_degree: f64) -> Option<f64> {
    let raw: i64 = files::value(root, path)?;
    let degrees = raw as f64 / per_degree;
    (raw != 0 && degrees > -40.0 && degrees < 150.0).then_some(degrees)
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
