//! The types of the API under `/api/v1/`. The contract of the page and, later, of the hub.
//!
//! Rules: a figure that can fail to be read is an `Option`, sent as `null` and never left out or
//! estimated. Units are in the field names and are base units (bytes, not GB). The API sends no
//! sentences: the page words a problem from its code, so that it can do so in two languages.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub use crate::plugin_format::{Item, Localized, State, Unit, Value};
pub use crate::series::SeriesId;

/// The agent reads the machine and adds to the history this often.
pub const SAMPLE_INTERVAL_S: u32 = 10;
/// The most points a history answer holds per series. With [`MAX_SERIES`] that keeps the largest
/// answer near 1 MB, which the agent holds for every connection that does not read it. The page's
/// periods are 168 points at most; a longer range is asked for in parts, by `from` and `to`.
pub const MAX_POINTS: u32 = 1_000;
/// The most series one history request may name.
pub const MAX_SERIES: usize = 16;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum StatusSchema {
    #[default]
    #[serde(rename = "edgegauge.status/v1")]
    V1,
}

/// `GET /api/v1/status`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Status {
    pub schema: StatusSchema,
    pub agent_version: String,
    pub machine: Machine,
    pub time: Time,
    /// The worst level of `problems`, `ok` when there are none.
    pub state: State,
    pub problems: Vec<Problem>,
    pub cpu: Cpu,
    pub memory: Memory,
    /// `null`: could not be read. The same for the lists below.
    pub disks: Option<Vec<Disk>>,
    /// Physical interfaces only, the one with the default route first.
    pub network: Option<Vec<Interface>>,
    pub temperatures: Option<Vec<Temperature>>,
    /// The busiest ones, the highest `cpu_pct` first.
    pub processes: Option<Vec<Process>>,
    /// Names of the systemd units that failed. Empty: none did.
    pub failed_services: Option<Vec<String>>,
    /// `null` in v0.1: no containers are read.
    pub containers: Option<Vec<Container>>,
    pub plugins: Vec<Plugin>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MachineKind {
    Phone,
    Laptop,
    Desktop,
    #[default]
    Server,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Machine {
    pub name: Option<String>,
    pub kind: MachineKind,
    pub os: Option<String>,
    pub kernel: Option<String>,
    pub arch: Option<String>,
    pub uptime_s: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Time {
    /// The agent's clock when it answered. Wrong while the clock is not synchronised.
    pub unix_s: i64,
    pub clock_synchronised: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Attention,
    Problem,
}

/// What is wrong, as a stable code the page translates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProblemCode {
    /// `subject`: the mount; `value`: its `used_pct`.
    DiskUsed,
    /// `value`: the available memory in `pct` of the total.
    MemoryAvailable,
    /// `subject`: the unit. `problem` when it is one marked essential.
    ServiceFailed,
    /// `plugin` and `subject`: the plugin and item ids; `value` and `unit` when it is a number.
    PluginItem,
    /// `plugin`: the plugin that could not report.
    PluginFailed,
}

/// The part of the page that shows the problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Cpu,
    Memory,
    Disks,
    Network,
    Temperatures,
    Processes,
    Services,
    Containers,
    Plugins,
    System,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Problem {
    pub level: Level,
    pub code: ProblemCode,
    pub section: Section,
    pub subject: Option<String>,
    pub plugin: Option<String>,
    pub value: Option<f64>,
    pub unit: Option<Unit>,
    /// Seconds since the agent first saw it, on a clock that does not jump.
    pub since_s: u64,
}

impl State {
    /// The state of the machine that has these problems.
    pub fn of(problems: &[Problem]) -> State {
        let worst = |level| problems.iter().any(|p| p.level == level);
        if worst(Level::Problem) {
            return State::Problem;
        }
        if worst(Level::Attention) {
            return State::Attention;
        }
        State::Ok
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Cpu {
    /// All cores together, 0 to 100.
    pub usage_pct: Option<f64>,
    pub temperature_c: Option<f64>,
    pub load_1m: Option<f64>,
    pub load_5m: Option<f64>,
    pub load_15m: Option<f64>,
    pub cores: Option<Vec<Core>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Core {
    /// The kernel's number: a core that is off leaves a hole.
    pub index: u32,
    pub usage_pct: Option<f64>,
    pub frequency_mhz: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Memory {
    pub total_bytes: Option<u64>,
    /// Total minus available.
    pub used_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
    pub swap_total_bytes: Option<u64>,
    pub swap_used_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Disk {
    pub mount: String,
    pub total_bytes: Option<u64>,
    pub used_bytes: Option<u64>,
    /// Free for an ordinary user; less than total minus used where blocks are reserved.
    pub available_bytes: Option<u64>,
    /// As `df` counts it: used of used plus available. The thresholds apply to this.
    pub used_pct: Option<f64>,
    pub read_bytes_per_s: Option<f64>,
    pub write_bytes_per_s: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceKind {
    Ethernet,
    Wifi,
    Cellular,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Interface {
    /// As the system calls it, but for an adapter named after its MAC address, which is left out:
    /// `enx`, `wlx` or `wwx`, numbered when there are several.
    pub name: String,
    pub kind: Option<InterfaceKind>,
    pub rx_bytes_per_s: Option<f64>,
    pub tx_bytes_per_s: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SensorKind {
    Cpu,
    Memory,
    Storage,
    Battery,
    Charger,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Temperature {
    /// The sensor's name as the kernel gives it, made unique.
    pub name: String,
    /// What it measures, for the page to name it; `other` when unknown.
    pub kind: SensorKind,
    pub temperature_c: Option<f64>,
}

/// A process. Its command line is never read: it can hold secrets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    pub user: Option<String>,
    pub cpu_pct: Option<f64>,
    pub memory_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ContainerState {
    Running,
    Stopped,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Container {
    pub name: String,
    pub state: Option<ContainerState>,
    pub uptime_s: Option<u64>,
    pub cpu_pct: Option<f64>,
    pub memory_bytes: Option<u64>,
}

/// Why a plugin has no current figures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PluginFailure {
    Timeout,
    /// It could not be started or ended with an error.
    ExitStatus,
    OutputTooLarge,
    /// Its output is not a valid report.
    Invalid,
    /// Its file in `metrics.d` is older than its `ttl_s`.
    Stale,
}

/// One plugin's figures: the items it reported, then the sums the agent computed for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Plugin {
    pub id: String,
    /// `null` when the plugin failed before it could say.
    pub title: Option<Localized>,
    pub failure: Option<PluginFailure>,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Period {
    #[serde(rename = "10min")]
    Minutes10,
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
}

impl Period {
    pub const ALL: [Period; 4] = [Period::Minutes10, Period::Hour, Period::Day, Period::Week];

    /// The name in `?period=`.
    pub fn name(self) -> &'static str {
        match self {
            Period::Minutes10 => "10min",
            Period::Hour => "1h",
            Period::Day => "24h",
            Period::Week => "7d",
        }
    }

    pub fn step_s(self) -> u32 {
        match self {
            Period::Minutes10 => 10,
            Period::Hour => 60,
            Period::Day => 900,
            Period::Week => 3600,
        }
    }

    pub fn points(self) -> u32 {
        match self {
            Period::Minutes10 => 60,
            Period::Hour => 60,
            Period::Day => 96,
            Period::Week => 168,
        }
    }
}

/// The time axis of a history answer: point `i` covers `step_s` seconds from
/// `from_unix_s + i * step_s`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub from_unix_s: i64,
    pub step_s: u32,
    pub points: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum HistorySchema {
    #[default]
    #[serde(rename = "edgegauge.history/v1")]
    V1,
}

/// One series as columns of `points` values each; `null` where nothing was recorded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Series {
    pub id: SeriesId,
    pub mean: Vec<Option<f64>>,
    pub min: Vec<Option<f64>>,
    pub max: Vec<Option<f64>>,
}

impl Series {
    /// A series with nothing recorded.
    pub fn gaps(id: SeriesId, points: u32) -> Series {
        let column = vec![None; points as usize];
        Series {
            id,
            mean: column.clone(),
            min: column.clone(),
            max: column,
        }
    }
}

/// `GET /api/v1/history`. The series are in the order they were asked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryAnswer {
    pub schema: HistorySchema,
    pub from_unix_s: i64,
    pub step_s: u32,
    pub points: u32,
    pub series: Vec<Series>,
}

impl HistoryAnswer {
    pub fn new(range: Range, series: Vec<Series>) -> HistoryAnswer {
        HistoryAnswer {
            schema: HistorySchema::V1,
            from_unix_s: range.from_unix_s,
            step_s: range.step_s,
            points: range.points,
            series,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum BlockDevicesSchema {
    #[default]
    #[serde(rename = "edgegauge.block-devices/v1")]
    V1,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum CapabilitiesSchema {
    #[default]
    #[serde(rename = "edgegauge.capabilities/v1")]
    V1,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PeriodShape {
    pub period: Period,
    pub step_s: u32,
    pub points: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryInfo {
    pub limit_bytes: u64,
    pub used_bytes: Option<u64>,
    /// The time of the oldest point kept; `null` while nothing is recorded.
    pub oldest_unix_s: Option<i64>,
}

/// `GET /api/v1/block-devices`: the disks, their partitions and what is made of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BlockDevices {
    pub schema: BlockDevicesSchema,
    pub devices: Option<Vec<BlockDevice>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BlockDevice {
    /// The kernel's name, or the mapping's own.
    pub name: String,
    /// As `lsblk` says it: `disk`, `part`, `crypt`, `lvm`, `loop`, `rom`, `raid1`...
    pub kind: String,
    pub size_bytes: u64,
    /// The shortest path first.
    pub mounts: Vec<String>,
    /// Swap is in use on it.
    pub swap: bool,
    pub children: Vec<BlockDevice>,
}

impl BlockDevices {
    pub fn new(devices: Option<Vec<BlockDevice>>) -> BlockDevices {
        BlockDevices {
            schema: BlockDevicesSchema::V1,
            devices,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum MachinesSchema {
    #[default]
    #[serde(rename = "edgegauge.machines/v1")]
    V1,
}

/// One machine of the list, by the last figures it gave.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MachineSummary {
    /// Its place in `/api/v1/machines/<id>/…`; `null` for the machine that answers.
    pub id: Option<String>,
    pub name: Option<String>,
    /// `null`, with `state` and `age_s`, while it has not answered yet.
    pub kind: Option<MachineKind>,
    pub state: Option<State>,
    /// The time since it gave them.
    pub age_s: Option<u64>,
}

/// `GET /api/v1/machines`: this machine first, then those a hub follows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Machines {
    pub schema: MachinesSchema,
    pub machines: Vec<MachineSummary>,
}

/// `GET /api/v1/capabilities`: what this agent can be asked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Capabilities {
    pub schema: CapabilitiesSchema,
    pub agent_version: String,
    pub sample_interval_s: u32,
    pub periods: Vec<PeriodShape>,
    pub max_points: u32,
    pub max_series: usize,
    /// The series of the latest sample.
    pub series: Vec<SeriesId>,
    /// `null`: this agent has no usable history.
    pub history: Option<HistoryInfo>,
    pub containers: bool,
}

impl Capabilities {
    pub fn new(series: Vec<SeriesId>, history: Option<HistoryInfo>, containers: bool) -> Self {
        let shape = |period: Period| PeriodShape {
            period,
            step_s: period.step_s(),
            points: period.points(),
        };
        Capabilities {
            schema: CapabilitiesSchema::V1,
            agent_version: env!("CARGO_PKG_VERSION").to_owned(),
            sample_interval_s: SAMPLE_INTERVAL_S,
            periods: Period::ALL.map(shape).to_vec(),
            max_points: MAX_POINTS,
            max_series: MAX_SERIES,
            series,
            history,
            containers,
        }
    }
}

#[cfg(test)]
mod tests;
