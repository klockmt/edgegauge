//! What a phone (SM7150, Linux 7.3) shows under `/sys`, as read from it on 2026-12-25.

use super::*;

/// Its 30 thermal zones. `cpu0` to `cpu5` were not in the reading, so theirs are made up.
const ZONES_READ: [(&str, &str); 30] = [
    ("aoss0-thermal", "37500"),
    ("aoss1-thermal", "36500"),
    ("cpu0-thermal", "37100"),
    ("cpu1-thermal", "37100"),
    ("cpu2-thermal", "37100"),
    ("cpu3-thermal", "37100"),
    ("cpu4-thermal", "37100"),
    ("cpu5-thermal", "37100"),
    ("cpu6-thermal", "38500"),
    ("cpu7-thermal", "38800"),
    ("cpu8-thermal", "38500"),
    ("cpu9-thermal", "37500"),
    ("cpuss0-thermal", "37500"),
    ("cpuss1-thermal", "35600"),
    ("gpuss0-thermal", "35600"),
    ("gpuss1-thermal", "34900"),
    ("cwlan-thermal", "34900"),
    ("audio-thermal", "35900"),
    ("ddr-thermal", "35900"),
    ("q6-hvx-thermal", "36200"),
    ("camera-thermal", "36500"),
    ("mdm-core-thermal", "35900"),
    ("mdm-dsp-thermal", "36500"),
    ("npu-thermal", "36200"),
    ("video-thermal", "36200"),
    ("pm6150l-thermal", "37000"),
    ("pm6150-thermal", "33727"),
    ("nvm-therm-adc", "31568"),
    ("quiet_therm", "31568"),
    ("qcom_qg", "29400"),
];

/// Its power supplies with their types; only the gauge has a temperature.
const SUPPLIES_READ: [(&str, &str); 3] = [
    ("qcom_qg", "Battery"),
    ("hanoip-pm6150-monitor-charger", "USB"),
    ("tcpm-source-psy-c440000.spmi:pmic@0:typec@1500", "USB"),
];

/// A hwmon device and the device it belongs to, as the kernel links them.
fn owned_chip(tree: &Tree, number: usize, name: &str, owner: &str) {
    let dir = format!("sys/class/hwmon/hwmon{number}");
    tree.file(&format!("{dir}/name"), name)
        .link(&format!("{dir}/device"), &format!("../../{owner}"));
}

/// Every zone is a hwmon device too, but the gauge's: its supply registers one instead.
fn zones_and_their_copies(tree: &Tree) {
    for (number, (name, temp)) in ZONES_READ.iter().enumerate() {
        zone(tree, number as u32, name, temp);
        if *name == "qcom_qg" {
            continue;
        }
        let owner = format!("thermal_zone{number}");
        owned_chip(tree, number, &name.replace('-', "_"), &owner);
        tree.file(&format!("sys/class/hwmon/hwmon{number}/temp1_input"), temp);
    }
}

fn supplies_and_their_chips(tree: &Tree) {
    for (number, (name, kind)) in (40..).zip(SUPPLIES_READ) {
        tree.file(&format!("sys/class/power_supply/{name}/type"), kind);
        owned_chip(tree, number, &name.replace('-', "_"), name);
    }
    tree.file("sys/class/power_supply/qcom_qg/temp", "294")
        .file("sys/class/hwmon/hwmon40/temp1_input", "29400")
        .file("sys/class/hwmon/hwmon40/temp1_label", "temp");
}

/// With the radio off the read fails, here as the read of a directory does.
fn phone() -> Tree {
    let tree = Tree::new();
    zones_and_their_copies(&tree);
    supplies_and_their_chips(&tree);
    owned_chip(&tree, 50, "ath10k_hwmon", "18800000.wifi");
    tree.file("sys/class/hwmon/hwmon50/temp1_input/off", "");
    tree
}

fn of_kind(sensors: &[Temperature], kind: SensorKind) -> Vec<&str> {
    let wanted = sensors.iter().filter(|s| s.kind == kind);
    wanted.map(|s| s.name.as_str()).collect()
}

#[test]
fn lists_every_sensor_of_the_phone_once_with_its_value() {
    let sensors = read(phone().root()).expect("sensors");
    let value = |temp: &str| Some(temp.parse::<f64>().expect("millidegrees") / 1000.0);
    let zones = ZONES_READ.iter().filter(|(name, _)| *name != "qcom_qg");
    let mut wanted: Vec<(&str, Option<f64>)> = zones.map(|(n, t)| (*n, value(t))).collect();
    wanted.extend([("ath10k_hwmon", None), ("qcom_qg", Some(29.4))]);
    assert_eq!(shown(&sensors), wanted);
}

#[test]
fn knows_the_processor_memory_and_battery_of_the_phone() {
    let sensors = read(phone().root()).expect("sensors");
    let cpu = of_kind(&sensors, SensorKind::Cpu);
    assert_eq!(cpu.len(), 12, "ten cores and two clusters: {cpu:?}");
    assert!(cpu.iter().all(|name| name.starts_with("cpu")));
    assert_eq!(of_cpu(&sensors), Some(38.8));
    assert_eq!(of_kind(&sensors, SensorKind::Memory), ["ddr-thermal"]);
    assert_eq!(of_kind(&sensors, SensorKind::Battery), ["qcom_qg"]);
    assert!(of_kind(&sensors, SensorKind::Charger).is_empty());
    assert!(of_kind(&sensors, SensorKind::Storage).is_empty());
    assert_eq!(of_kind(&sensors, SensorKind::Other).len(), 17);
}
