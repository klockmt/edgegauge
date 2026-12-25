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
//! | `plugin.<plugin id>.<item id>` | a plugin's number item |

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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

/// The ids that name one thing after a colon: a core, a mount or a sensor.
fn of_subject(name: &str, subject: &str) -> Option<SeriesId> {
    let core = || {
        subject
            .parse()
            .ok()
            .filter(|n: &u32| n.to_string() == subject)
    };
    let text = || {
        let plain = (1..=255).contains(&subject.len()) && !subject.chars().any(char::is_control);
        plain.then(|| subject.to_owned())
    };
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

#[cfg(test)]
mod tests {
    use super::*;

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
