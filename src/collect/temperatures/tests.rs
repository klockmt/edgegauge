use super::*;
use crate::collect::testing::Tree;

mod phone;

/// One reading by a collector that has read nothing yet.
fn read(root: &Path) -> Option<Vec<Temperature>> {
    TemperatureReader::default().read(root, Instant::now())
}

fn zone(tree: &Tree, number: u32, name: &str, temp: &str) {
    let dir = format!("{ZONES}/thermal_zone{number}");
    tree.file(&format!("{dir}/type"), name)
        .file(&format!("{dir}/temp"), temp);
}

fn shown(sensors: &[Temperature]) -> Vec<(&str, Option<f64>)> {
    sensors
        .iter()
        .map(|s| (s.name.as_str(), s.temperature_c))
        .collect()
}

#[test]
fn lists_zones_in_order_with_unique_names_and_no_nonsense() {
    let tree = Tree::new();
    zone(&tree, 10, "cpu0-thermal", "-274000");
    zone(&tree, 2, "cpu0-thermal", "41500\n");
    zone(&tree, 11, "modem", "0");
    zone(&tree, 12, "camera", "200000");
    tree.file(&format!("{ZONES}/thermal_zone13/type"), "gpu\n");
    let sensors = read(tree.root()).expect("sensors");
    let wanted = [
        ("cpu0-thermal", Some(41.5)),
        ("cpu0-thermal 2", None),
        ("modem", None),
        ("camera", None),
        ("gpu", None),
    ];
    assert_eq!(shown(&sensors), wanted);
}

fn chip(tree: &Tree, number: u32, name: &str, inputs: &[(u32, &str)]) {
    let dir = format!("{HWMON}/hwmon{number}");
    tree.file(&format!("{dir}/name"), name);
    for (input, temp) in inputs {
        tree.file(&format!("{dir}/temp{input}_input"), temp);
    }
}

#[test]
fn reads_hwmon_but_not_its_copy_of_a_zone() {
    let tree = Tree::new();
    zone(&tree, 0, "acpitz", "30000");
    chip(&tree, 1, "acpitz", &[(1, "30000")]);
    chip(&tree, 2, "k10temp", &[(1, "52000"), (3, "49000")]);
    chip(&tree, 3, "nvme", &[(1, "35000")]);
    tree.link(&format!("{HWMON}/hwmon1/device"), "../../thermal_zone0")
        .file(&format!("{HWMON}/hwmon2/temp1_label"), "Tctl");
    let sensors = read(tree.root()).expect("sensors");
    let wanted = [
        ("acpitz", Some(30.0)),
        ("k10temp Tctl", Some(52.0)),
        ("k10temp temp3", Some(49.0)),
        ("nvme", Some(35.0)),
    ];
    assert_eq!(shown(&sensors), wanted);
    assert_eq!(of_cpu(&sensors), Some(52.0));
}

fn labelled(tree: &Tree, number: u32, name: &str, sensors: &[(&str, &str)]) {
    let dir = format!("{HWMON}/hwmon{number}");
    tree.file(&format!("{dir}/name"), name);
    for (input, (label, temp)) in (1..).zip(sensors) {
        tree.file(&format!("{dir}/temp{input}_input"), temp)
            .file(&format!("{dir}/temp{input}_label"), label);
    }
}

fn kinds(tree: &Tree) -> Vec<(String, SensorKind)> {
    let sensors = read(tree.root()).expect("sensors").into_iter();
    sensors.map(|s| (s.name, s.kind)).collect()
}

fn named(wanted: &[(&str, SensorKind)]) -> Vec<(String, SensorKind)> {
    let owned = |(name, kind): &(&str, SensorKind)| (name.to_string(), *kind);
    wanted.iter().map(owned).collect()
}

#[test]
fn lets_only_the_composite_sensor_speak_for_an_nvme_drive() {
    let tree = Tree::new();
    let drive = [
        ("Composite", "66000"),
        ("Sensor 1", "94000"),
        ("Sensor 2", "66000"),
    ];
    labelled(&tree, 0, "nvme", &drive);
    chip(&tree, 1, "drivetemp", &[(1, "31000")]);
    let wanted = [
        ("nvme Composite", SensorKind::Storage),
        ("nvme Sensor 1", SensorKind::Other),
        ("nvme Sensor 2", SensorKind::Other),
        ("drivetemp", SensorKind::Storage),
    ];
    assert_eq!(kinds(&tree), named(&wanted));
}

#[test]
fn takes_the_die_temperature_over_a_shifted_tctl() {
    let tree = Tree::new();
    let shifted = [("Tctl", "72000"), ("Tdie", "45000"), ("Tccd1", "47000")];
    labelled(&tree, 0, "k10temp", &shifted);
    labelled(&tree, 1, "zenpower", &[("Tctl", "46000")]);
    let wanted = [
        ("k10temp Tctl", SensorKind::Other),
        ("k10temp Tdie", SensorKind::Cpu),
        ("k10temp Tccd1", SensorKind::Cpu),
        ("zenpower Tctl", SensorKind::Cpu),
    ];
    assert_eq!(kinds(&tree), named(&wanted));
    assert_eq!(of_cpu(&read(tree.root()).expect("sensors")), Some(47.0));
}

#[test]
fn asks_a_slow_sensor_again_only_after_nine_seconds() {
    let tree = Tree::new();
    let at = |temp: &str| {
        chip(&tree, 0, "nvme", &[(1, temp)]);
        chip(&tree, 1, "ath10k_hwmon", &[(1, temp)]);
        chip(&tree, 2, "k10temp", &[(1, temp)]);
    };
    let (mut reader, start) = (TemperatureReader::default(), Instant::now());
    let mut after = |seconds| {
        let now = start + Duration::from_secs(seconds);
        let sensors = reader.read(tree.root(), now).expect("sensors");
        let read = sensors.iter().map(|s| s.temperature_c);
        read.collect::<Vec<_>>()
    };
    at("40000");
    assert_eq!(after(0), [Some(40.0); 3]);
    at("41000");
    assert_eq!(after(8), [Some(40.0), Some(40.0), Some(41.0)]);
    assert_eq!(after(9), [Some(41.0); 3]);
}

#[test]
fn tells_what_a_sensor_measures() {
    let cases = [
        ("cpu-thermal", SensorKind::Cpu),
        ("x86_pkg_temp", SensorKind::Cpu),
        ("ddr-thermal", SensorKind::Memory),
        ("ufs-thermal", SensorKind::Storage),
        ("battery-thermal", SensorKind::Other),
        ("charger-thermal", SensorKind::Other),
        ("aoss0-thermal", SensorKind::Other),
    ];
    for (name, wanted) in cases {
        assert_eq!(kind(name), wanted, "{name}");
    }
}

#[test]
fn knows_nothing_without_the_directories() {
    let tree = Tree::new();
    assert_eq!(read(tree.root()), None);
    assert_eq!(of_cpu(&[]), None);
}

#[test]
fn leaves_the_mac_address_out_of_a_sensor_named_after_an_adapter() {
    let tree = Tree::new();
    chip(&tree, 0, "enx001122334455", &[(1, "40000")]);
    chip(&tree, 1, "enx66778899aabb", &[(1, "41000")]);
    let sensors = read(tree.root()).expect("sensors");
    assert_eq!(
        shown(&sensors),
        [("enx", Some(40.0)), ("enx 2", Some(41.0))]
    );
}
