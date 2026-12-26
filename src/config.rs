//! The TOML configuration. Every key is optional: with no file the defaults apply.
//! `config/edgegauge.example.toml` shows all of them.

use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};

use toml::{Table, Value};

use crate::api::MachineKind;

/// The history's default size and its largest: 1 GB.
pub const MAX_HISTORY_BYTES: u64 = 1_000_000_000;
const MIN_HISTORY_BYTES: u64 = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub machine: MachineSettings,
    pub thresholds: Thresholds,
    /// Units whose failure is a `problem` and not only `attention`.
    pub essential_services: Vec<String>,
    pub history: HistorySettings,
    /// The port to listen on.
    pub port: u16,
    pub plugins: PluginSettings,
    /// The machines a hub follows; none for an agent that is no hub.
    pub machines: Vec<HubMachine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubMachine {
    /// Its name in the list, in the API and of its directory.
    pub id: String,
    pub address: SocketAddr,
}

/// Overrides what is read from the machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MachineSettings {
    pub kind: Option<MachineKind>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thresholds {
    pub disk_used_attention_pct: u8,
    pub disk_used_problem_pct: u8,
    /// Below this much memory available.
    pub memory_available_attention_pct: u8,
    pub memory_available_problem_pct: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistorySettings {
    pub limit_bytes: u64,
    pub dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginSettings {
    pub exec_dirs: Vec<PathBuf>,
    pub metrics_dirs: Vec<PathBuf>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            machine: MachineSettings::default(),
            thresholds: Thresholds::default(),
            essential_services: Vec::new(),
            history: HistorySettings {
                limit_bytes: MAX_HISTORY_BYTES,
                dir: PathBuf::from("/var/lib/edgegauge"),
            },
            port: 8470,
            plugins: PluginSettings {
                exec_dirs: vec![PathBuf::from("/usr/lib/edgegauge/plugins.d")],
                metrics_dirs: vec![PathBuf::from("/run/edgegauge/metrics.d")],
            },
            machines: Vec::new(),
        }
    }
}

impl Default for Thresholds {
    fn default() -> Thresholds {
        Thresholds {
            disk_used_attention_pct: 85,
            disk_used_problem_pct: 95,
            memory_available_attention_pct: 15,
            memory_available_problem_pct: 7,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// The file could not be read.
    File { path: PathBuf, cause: String },
    /// The file is not TOML.
    Syntax(String),
    /// A key that is unknown, or a value that is not what its key takes.
    Value {
        key: String,
        value: String,
        expected: String,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::File { path, cause } => {
                write!(f, "config file {}: {cause}", path.display())
            }
            ConfigError::Syntax(cause) => write!(f, "config file is not TOML: {cause}"),
            ConfigError::Value {
                key,
                value,
                expected,
            } => write!(f, "config key `{key}` = {value}: expected {expected}"),
        }
    }
}

impl std::error::Error for ConfigError {}

fn invalid(key: String, value: &Value, expected: &str) -> ConfigError {
    ConfigError::Value {
        key,
        // JSON spells strings, numbers and lists as TOML does, and needs no TOML writer.
        value: serde_json::to_string(value).unwrap_or_default(),
        expected: expected.to_owned(),
    }
}

/// One `[section]`: keys are taken out of it, and what is left is unknown.
struct Section {
    name: &'static str,
    table: Table,
}

impl Section {
    fn take(root: &mut Table, name: &'static str) -> Result<Section, ConfigError> {
        let table = match root.remove(name) {
            None => Table::new(),
            Some(Value::Table(table)) => table,
            Some(other) => return Err(invalid(name.to_owned(), &other, "a table")),
        };
        Ok(Section { name, table })
    }

    /// Sets `target` from `key`, when the file has it.
    fn read<T>(
        &mut self,
        key: &str,
        target: &mut T,
        expected: &str,
        parse: impl Fn(&Value) -> Option<T>,
    ) -> Result<(), ConfigError> {
        let Some(value) = self.table.remove(key) else {
            return Ok(());
        };
        let key = format!("{}.{key}", self.name);
        *target = parse(&value).ok_or_else(|| invalid(key, &value, expected))?;
        Ok(())
    }

    fn finish(self, known: &str) -> Result<(), ConfigError> {
        match self.table.iter().next() {
            None => Ok(()),
            Some((key, value)) => {
                let expected = format!("no such key; [{}] takes {known}", self.name);
                Err(invalid(format!("{}.{key}", self.name), value, &expected))
            }
        }
    }
}

fn integer_in(value: &Value, low: u64, high: u64) -> Option<u64> {
    let number = u64::try_from(value.as_integer()?).ok()?;
    (low..=high).contains(&number).then_some(number)
}

fn percent(value: &Value) -> Option<u8> {
    u8::try_from(integer_in(value, 1, 100)?).ok()
}

fn kind(value: &Value) -> Option<Option<MachineKind>> {
    match value.as_str()? {
        "phone" => Some(Some(MachineKind::Phone)),
        "server" => Some(Some(MachineKind::Server)),
        _ => None,
    }
}

fn text(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    (!text.trim().is_empty()).then(|| text.to_owned())
}

fn texts(value: &Value) -> Option<Vec<String>> {
    value.as_array()?.iter().map(text).collect()
}

fn directory(value: &Value) -> Option<PathBuf> {
    let path = PathBuf::from(value.as_str()?);
    path.is_absolute().then_some(path)
}

fn directories(value: &Value) -> Option<Vec<PathBuf>> {
    value.as_array()?.iter().map(directory).collect()
}

fn machine(root: &mut Table, out: &mut MachineSettings) -> Result<(), ConfigError> {
    let mut section = Section::take(root, "machine")?;
    section.read("kind", &mut out.kind, "\"phone\" or \"server\"", kind)?;
    section.read("name", &mut out.name, "a text", |v| text(v).map(Some))?;
    section.finish("kind, name")
}

fn thresholds(root: &mut Table, out: &mut Thresholds) -> Result<(), ConfigError> {
    let mut section = Section::take(root, "thresholds")?;
    let expected = "an integer from 1 to 100";
    let fields = [
        ("disk_used_attention_pct", &mut out.disk_used_attention_pct),
        ("disk_used_problem_pct", &mut out.disk_used_problem_pct),
        (
            "memory_available_attention_pct",
            &mut out.memory_available_attention_pct,
        ),
        (
            "memory_available_problem_pct",
            &mut out.memory_available_problem_pct,
        ),
    ];
    for (key, target) in fields {
        section.read(key, target, expected, percent)?;
    }
    section.finish("disk_used_*_pct and memory_available_*_pct, each attention or problem")?;
    in_order(out)
}

/// A problem must be worse than what only asks for attention.
fn in_order(t: &Thresholds) -> Result<(), ConfigError> {
    let wrong = |key: &str, value: u8, expected: String| ConfigError::Value {
        key: format!("thresholds.{key}"),
        value: value.to_string(),
        expected,
    };
    let (low, high) = (t.disk_used_attention_pct, t.disk_used_problem_pct);
    if high <= low {
        let expected = format!("more than disk_used_attention_pct ({low})");
        return Err(wrong("disk_used_problem_pct", high, expected));
    }
    let (high, low) = (
        t.memory_available_attention_pct,
        t.memory_available_problem_pct,
    );
    if low >= high {
        let expected = format!("less than memory_available_attention_pct ({high})");
        return Err(wrong("memory_available_problem_pct", low, expected));
    }
    Ok(())
}

fn services(root: &mut Table, out: &mut Vec<String>) -> Result<(), ConfigError> {
    let mut section = Section::take(root, "services")?;
    section.read("essential", out, "a list of unit names", texts)?;
    section.finish("essential")
}

fn history(root: &mut Table, out: &mut HistorySettings) -> Result<(), ConfigError> {
    let mut section = Section::take(root, "history")?;
    let expected = format!("an integer from {MIN_HISTORY_BYTES} to {MAX_HISTORY_BYTES}");
    let limit = |v: &Value| integer_in(v, MIN_HISTORY_BYTES, MAX_HISTORY_BYTES);
    section.read("limit_bytes", &mut out.limit_bytes, &expected, limit)?;
    section.read("dir", &mut out.dir, "an absolute path", directory)?;
    section.finish("limit_bytes, dir")
}

fn server(root: &mut Table, port: &mut u16) -> Result<(), ConfigError> {
    let mut section = Section::take(root, "server")?;
    let parse = |v: &Value| integer_in(v, 1, 65_535).and_then(|n| u16::try_from(n).ok());
    section.read("port", port, "an integer from 1 to 65535", parse)?;
    section.finish("port")
}

fn plugins(root: &mut Table, out: &mut PluginSettings) -> Result<(), ConfigError> {
    let mut section = Section::take(root, "plugins")?;
    let expected = "a list of absolute paths";
    section.read("exec_dirs", &mut out.exec_dirs, expected, directories)?;
    section.read("metrics_dirs", &mut out.metrics_dirs, expected, directories)?;
    section.finish("exec_dirs, metrics_dirs")
}

/// A directory gets this name: no dot and no slash can be in it.
fn is_machine_id(id: &str) -> bool {
    let known = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    (1..=64).contains(&id.len()) && id.bytes().all(known)
}

/// An address, not a name: a machine of the tailnet keeps its own, and no DNS is asked.
fn address(value: &Value, port: u16) -> Option<SocketAddr> {
    let text = value.as_str()?;
    let with_port = text.parse::<IpAddr>().map(|ip| SocketAddr::new(ip, port));
    with_port.or_else(|_| text.parse()).ok()
}

fn hub_machine(id: String, value: &Value, port: u16) -> Result<HubMachine, ConfigError> {
    let wrong = |expected: &str| invalid(format!("hub.machines.{id}"), value, expected);
    if !is_machine_id(&id) {
        return Err(wrong("a name of at most 64 letters, digits, - and _"));
    }
    let address = address(value, port).ok_or_else(|| wrong("an address such as \"100.64.0.7\""))?;
    Ok(HubMachine { id, address })
}

fn hub(root: &mut Table, port: u16, out: &mut Vec<HubMachine>) -> Result<(), ConfigError> {
    let mut section = Section::take(root, "hub")?;
    let mut machines = Table::new();
    let table = |v: &Value| v.as_table().cloned();
    section.read("machines", &mut machines, "a table", table)?;
    for (id, value) in machines {
        out.push(hub_machine(id, &value, port)?);
    }
    section.finish("machines")
}

impl Config {
    /// Reads the text of a configuration file.
    ///
    /// ```
    /// # use edgegauge::config::Config;
    /// let config = Config::parse("[server]\nport = 9000").unwrap();
    /// assert_eq!((config.port, config.thresholds.disk_used_problem_pct), (9000, 95));
    /// ```
    pub fn parse(toml: &str) -> Result<Config, ConfigError> {
        let mut root: Table = toml
            .parse()
            .map_err(|e: toml::de::Error| ConfigError::Syntax(e.to_string()))?;
        let mut config = Config::default();
        machine(&mut root, &mut config.machine)?;
        thresholds(&mut root, &mut config.thresholds)?;
        services(&mut root, &mut config.essential_services)?;
        history(&mut root, &mut config.history)?;
        server(&mut root, &mut config.port)?;
        plugins(&mut root, &mut config.plugins)?;
        hub(&mut root, config.port, &mut config.machines)?;
        match root.iter().next() {
            None => Ok(config),
            Some((key, value)) => Err(invalid(key.clone(), value, "no such section or key")),
        }
    }

    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|e| ConfigError::File {
            path: path.to_owned(),
            cause: e.to_string(),
        })?;
        Config::parse(&text)
    }
}

#[cfg(test)]
mod tests;
