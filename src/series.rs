//! The ids of the history's series. The list is fixed in v0.1:
//!
//! | Id | What |
//! |---|---|
//! | `cpu.usage_pct`, `cpu.temperature_c`, `cpu.load_1m` | the whole CPU |
//! | `cpu.cores.usage_pct:<index>`, `cpu.cores.frequency_mhz:<index>` | one core |
//! | `memory.used_bytes`, `memory.available_bytes`, `memory.swap_used_bytes` | memory |
//! | `disks.used_bytes:<mount>` | one disk |
//! | `disks.read_bytes_per_s:<mount>`, `disks.write_bytes_per_s:<mount>` | one disk |
//! | `network.rx_bytes_per_s`, `network.tx_bytes_per_s` | the interface with the default route |
//! | `temperatures.temperature_c:<name>` | one sensor |
//! | `plugin.<plugin id>.<item id>` | a plugin's number item, or a boolean one as 0 or 1 |

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::api::{Core, Disk, Plugin, Temperature, Value};
use crate::collect::Reading;
use crate::plugin_format::{is_item_id, is_plugin_id};

/// The id of one series, sent and received as its text.
///
/// ```
/// # use edgegauge::series::SeriesId;
/// let id: SeriesId = "disks.used_bytes:/".parse().unwrap();
/// assert_eq!(id, SeriesId::DiskUsedBytes("/".to_owned()));
/// assert_eq!(id.to_string(), "disks.used_bytes:/");
/// ```
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(into = "String", try_from = "String")]
pub enum SeriesId {
    CpuUsagePct,
    CpuTemperatureC,
    CpuLoad1m,
    CoreUsagePct(u32),
    CoreFrequencyMhz(u32),
    MemoryUsedBytes,
    MemoryAvailableBytes,
    SwapUsedBytes,
    DiskUsedBytes(String),
    DiskReadBytesPerS(String),
    DiskWriteBytesPerS(String),
    NetworkRxBytesPerS,
    NetworkTxBytesPerS,
    TemperatureC(String),
    Plugin { plugin: String, item: String },
}

impl SeriesId {
    /// The mount this is a figure of, if it is one of a disk.
    pub(crate) fn mount(&self) -> Option<&str> {
        match self {
            SeriesId::DiskUsedBytes(mount)
            | SeriesId::DiskReadBytesPerS(mount)
            | SeriesId::DiskWriteBytesPerS(mount) => Some(mount),
            _ => None,
        }
    }

    /// Whether the text of this id gives the id again. The kernel lets a mount's name be longer
    /// than an id's, and hold a newline.
    pub(crate) fn reads_back(&self) -> bool {
        match self {
            SeriesId::TemperatureC(name) => is_text(name),
            _ => self.mount().is_none_or(is_text),
        }
    }
}

/// A text that is not one of the ids above. It does not repeat the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownSeries;

impl fmt::Display for UnknownSeries {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unknown series id")
    }
}

impl std::error::Error for UnknownSeries {}

impl fmt::Display for SeriesId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SeriesId::CpuUsagePct => f.write_str("cpu.usage_pct"),
            SeriesId::CpuTemperatureC => f.write_str("cpu.temperature_c"),
            SeriesId::CpuLoad1m => f.write_str("cpu.load_1m"),
            SeriesId::CoreUsagePct(core) => write!(f, "cpu.cores.usage_pct:{core}"),
            SeriesId::CoreFrequencyMhz(core) => write!(f, "cpu.cores.frequency_mhz:{core}"),
            SeriesId::MemoryUsedBytes => f.write_str("memory.used_bytes"),
            SeriesId::MemoryAvailableBytes => f.write_str("memory.available_bytes"),
            SeriesId::SwapUsedBytes => f.write_str("memory.swap_used_bytes"),
            SeriesId::DiskUsedBytes(mount) => write!(f, "disks.used_bytes:{mount}"),
            SeriesId::DiskReadBytesPerS(mount) => write!(f, "disks.read_bytes_per_s:{mount}"),
            SeriesId::DiskWriteBytesPerS(mount) => write!(f, "disks.write_bytes_per_s:{mount}"),
            SeriesId::NetworkRxBytesPerS => f.write_str("network.rx_bytes_per_s"),
            SeriesId::NetworkTxBytesPerS => f.write_str("network.tx_bytes_per_s"),
            SeriesId::TemperatureC(name) => write!(f, "temperatures.temperature_c:{name}"),
            SeriesId::Plugin { plugin, item } => write!(f, "plugin.{plugin}.{item}"),
        }
    }
}

fn whole(name: &str) -> Option<SeriesId> {
    Some(match name {
        "cpu.usage_pct" => SeriesId::CpuUsagePct,
        "cpu.temperature_c" => SeriesId::CpuTemperatureC,
        "cpu.load_1m" => SeriesId::CpuLoad1m,
        "memory.used_bytes" => SeriesId::MemoryUsedBytes,
        "memory.available_bytes" => SeriesId::MemoryAvailableBytes,
        "memory.swap_used_bytes" => SeriesId::SwapUsedBytes,
        "network.rx_bytes_per_s" => SeriesId::NetworkRxBytesPerS,
        "network.tx_bytes_per_s" => SeriesId::NetworkTxBytesPerS,
        _ => return None,
    })
}

/// Whether an id can hold this mount or sensor name.
fn is_text(subject: &str) -> bool {
    (1..=255).contains(&subject.len()) && !subject.chars().any(char::is_control)
}

/// The ids that name one thing after a colon: a core, a mount or a sensor.
fn of_subject(name: &str, subject: &str) -> Option<SeriesId> {
    let core = || {
        subject
            .parse()
            .ok()
            .filter(|n: &u32| n.to_string() == subject)
    };
    let text = || is_text(subject).then(|| subject.to_owned());
    match name {
        "cpu.cores.usage_pct" => core().map(SeriesId::CoreUsagePct),
        "cpu.cores.frequency_mhz" => core().map(SeriesId::CoreFrequencyMhz),
        "disks.used_bytes" => text().map(SeriesId::DiskUsedBytes),
        "disks.read_bytes_per_s" => text().map(SeriesId::DiskReadBytesPerS),
        "disks.write_bytes_per_s" => text().map(SeriesId::DiskWriteBytesPerS),
        "temperatures.temperature_c" => text().map(SeriesId::TemperatureC),
        _ => None,
    }
}

fn of_plugin(rest: &str) -> Option<SeriesId> {
    let (plugin, item) = rest.split_once('.')?;
    (is_plugin_id(plugin) && is_item_id(item)).then(|| SeriesId::Plugin {
        plugin: plugin.to_owned(),
        item: item.to_owned(),
    })
}

impl std::str::FromStr for SeriesId {
    type Err = UnknownSeries;

    fn from_str(text: &str) -> Result<SeriesId, UnknownSeries> {
        if let Some(rest) = text.strip_prefix("plugin.") {
            return of_plugin(rest).ok_or(UnknownSeries);
        }
        let id = match text.split_once(':') {
            Some((name, subject)) => of_subject(name, subject),
            None => whole(text),
        };
        id.ok_or(UnknownSeries)
    }
}

impl TryFrom<String> for SeriesId {
    type Error = UnknownSeries;

    fn try_from(text: String) -> Result<SeriesId, UnknownSeries> {
        text.parse()
    }
}

impl From<SeriesId> for String {
    fn from(id: SeriesId) -> String {
        id.to_string()
    }
}

type Point = (SeriesId, Option<f64>);

/// What the history records of one sample: every figure above that could be read.
pub fn points(reading: &Reading, plugins: &[Plugin]) -> Vec<(SeriesId, f64)> {
    let mut all = machine_points(reading);
    all.extend(network_points(reading));
    all.extend(reading.cpu.cores.iter().flatten().flat_map(core_points));
    all.extend(reading.disks.iter().flatten().flat_map(disk_points));
    all.extend(reading.temperatures.iter().flatten().map(sensor_point));
    all.extend(plugins.iter().flat_map(plugin_points));
    let read = |(id, value): Point| value.filter(|v| v.is_finite()).map(|v| (id, v));
    all.into_iter().filter_map(read).collect()
}

fn machine_points(reading: &Reading) -> Vec<Point> {
    let bytes = |figure: Option<u64>| figure.map(|b| b as f64);
    let (cpu, memory) = (&reading.cpu, &reading.memory);
    vec![
        (SeriesId::CpuUsagePct, cpu.usage_pct),
        (SeriesId::CpuTemperatureC, cpu.temperature_c),
        (SeriesId::CpuLoad1m, cpu.load_1m),
        (SeriesId::MemoryUsedBytes, bytes(memory.used_bytes)),
        (
            SeriesId::MemoryAvailableBytes,
            bytes(memory.available_bytes),
        ),
        (SeriesId::SwapUsedBytes, bytes(memory.swap_used_bytes)),
    ]
}

/// The first interface is the one with the default route.
fn network_points(reading: &Reading) -> [Point; 2] {
    let first = reading.network.iter().flatten().next();
    let rx = first.and_then(|i| i.rx_bytes_per_s);
    let tx = first.and_then(|i| i.tx_bytes_per_s);
    [
        (SeriesId::NetworkRxBytesPerS, rx),
        (SeriesId::NetworkTxBytesPerS, tx),
    ]
}

fn core_points(core: &Core) -> [Point; 2] {
    [
        (SeriesId::CoreUsagePct(core.index), core.usage_pct),
        (SeriesId::CoreFrequencyMhz(core.index), core.frequency_mhz),
    ]
}

fn disk_points(disk: &Disk) -> [Point; 3] {
    let mount = || disk.mount.clone();
    let used = disk.used_bytes.map(|b| b as f64);
    [
        (SeriesId::DiskUsedBytes(mount()), used),
        (SeriesId::DiskReadBytesPerS(mount()), disk.read_bytes_per_s),
        (
            SeriesId::DiskWriteBytesPerS(mount()),
            disk.write_bytes_per_s,
        ),
    ]
}

fn sensor_point(sensor: &Temperature) -> Point {
    let id = SeriesId::TemperatureC(sensor.name.clone());
    (id, sensor.temperature_c)
}

/// Booleans are kept as 0 and 1, so that a daily sum can ask what one was; a point's mean is then
/// the share of the time it was true. Texts are not kept.
fn plugin_points(plugin: &Plugin) -> impl Iterator<Item = Point> {
    plugin.items.iter().filter_map(|item| {
        let number = match item.value {
            Some(Value::Number { number, .. }) => number,
            Some(Value::Boolean { boolean }) => f64::from(u8::from(boolean)),
            _ => return None,
        };
        let id = SeriesId::Plugin {
            plugin: plugin.id.clone(),
            item: item.id.clone(),
        };
        Some((id, Some(number)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Interface, Item, Localized, State, Unit};

    fn number_plugin() -> Plugin {
        let label = || Localized {
            en: "x".to_owned(),
            pt_br: "x".to_owned(),
        };
        let item = |id: &str, value| Item {
            id: id.to_owned(),
            label: label(),
            value,
            state: State::Ok,
        };
        let number = Value::Number {
            number: 2.9,
            unit: Unit::W,
        };
        Plugin {
            id: "phone".to_owned(),
            title: None,
            failure: None,
            items: vec![
                item("power", Some(number)),
                item("charging", Some(Value::Boolean { boolean: true })),
                item("resting", Some(Value::Boolean { boolean: false })),
                item("cycles", None),
                item("slot", Some(Value::Text { text: label() })),
            ],
        }
    }

    #[test]
    fn records_only_what_was_read() {
        assert!(points(&Reading::default(), &[]).is_empty());
        let mut reading = Reading::default();
        reading.memory.used_bytes = Some(1024);
        reading.cpu.cores = Some(vec![Core {
            index: 3,
            usage_pct: Some(5.0),
            frequency_mhz: None,
        }]);
        let wanted = [
            (SeriesId::MemoryUsedBytes, 1024.0),
            (SeriesId::CoreUsagePct(3), 5.0),
        ];
        assert_eq!(points(&reading, &[]), wanted);
    }

    #[test]
    fn records_disks_sensors_the_first_interface_and_plugin_figures() {
        let interface = |name: &str, rx| Interface {
            name: name.to_owned(),
            kind: None,
            rx_bytes_per_s: Some(rx),
            tx_bytes_per_s: None,
        };
        let reading = Reading {
            network: Some(vec![interface("eth0", 1.0), interface("wlan0", 9.0)]),
            disks: Some(vec![Disk {
                mount: "/".to_owned(),
                total_bytes: Some(10),
                used_bytes: Some(4),
                available_bytes: None,
                used_pct: None,
                read_bytes_per_s: None,
                write_bytes_per_s: Some(2.0),
            }]),
            temperatures: Some(vec![Temperature {
                name: "battery".to_owned(),
                kind: crate::api::SensorKind::Battery,
                temperature_c: Some(33.0),
            }]),
            ..Reading::default()
        };
        let ids: Vec<String> = points(&reading, &[number_plugin()])
            .into_iter()
            .map(|(id, value)| format!("{id}={value}"))
            .collect();
        let wanted = [
            "network.rx_bytes_per_s=1",
            "disks.used_bytes:/=4",
            "disks.write_bytes_per_s:/=2",
            "temperatures.temperature_c:battery=33",
            "plugin.phone.power=2.9",
            "plugin.phone.charging=1",
            "plugin.phone.resting=0",
        ];
        assert_eq!(ids, wanted);
    }

    #[test]
    fn reads_back_every_id_it_writes() {
        let text = || "/var:x y".to_owned();
        let ids = [
            SeriesId::CpuUsagePct,
            SeriesId::CpuTemperatureC,
            SeriesId::CpuLoad1m,
            SeriesId::CoreUsagePct(0),
            SeriesId::CoreFrequencyMhz(7),
            SeriesId::MemoryUsedBytes,
            SeriesId::MemoryAvailableBytes,
            SeriesId::SwapUsedBytes,
            SeriesId::DiskUsedBytes(text()),
            SeriesId::DiskReadBytesPerS(text()),
            SeriesId::DiskWriteBytesPerS(text()),
            SeriesId::NetworkRxBytesPerS,
            SeriesId::NetworkTxBytesPerS,
            SeriesId::TemperatureC(text()),
            of_plugin("phone.power").unwrap(),
        ];
        for id in ids {
            assert_eq!(id.to_string().parse(), Ok(id.clone()), "{id}");
        }
    }

    #[test]
    fn refuses_anything_else() {
        let long = format!("disks.used_bytes:{}", "a".repeat(256));
        let bad = [
            "",
            "cpu",
            "cpu.usage_pct:1",
            "cpu.cores.usage_pct:01",
            "cpu.cores.usage_pct:-1",
            "disks.used_bytes",
            "disks.used_bytes:",
            "disks.used_bytes:a\nb",
            "plugin.phone",
            "plugin.Phone.power",
            "plugin.phone.a.b",
            long.as_str(),
        ];
        for text in bad {
            assert_eq!(text.parse::<SeriesId>(), Err(UnknownSeries), "{text:?}");
        }
    }

    #[test]
    fn travels_as_a_json_text() {
        let json = serde_json::to_string(&SeriesId::CpuUsagePct).unwrap();
        assert_eq!(json, r#""cpu.usage_pct""#);
        assert!(serde_json::from_str::<SeriesId>(r#""nothing""#).is_err());
    }
}
