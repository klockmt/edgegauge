//! The machines a hub follows: written by hand under `[hub.machines]`, or by `edgegauge device` in a
//! file of their own beside the configuration.

use std::net::{IpAddr, SocketAddr};

use toml::{Table, Value};

use super::{ConfigError, MAX_HISTORY_BYTES, MIN_HISTORY_BYTES, Section, integer_in, invalid};

/// The file `edgegauge device` writes. It is there, also empty, on a hub.
pub(super) const FILE: &str = "hub.toml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubMachine {
    /// Its name in the list, in the API and of its directory.
    pub id: String,
    pub address: SocketAddr,
    /// The most its copy takes.
    pub limit_bytes: u64,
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

/// Either the address alone, or `{ address = "...", limit_bytes = ... }`.
fn machine(id: String, value: &Value, port: u16) -> Result<HubMachine, ConfigError> {
    let wrong = |expected: &str| invalid(format!("hub.machines.{id}"), value, expected);
    if !is_machine_id(&id) {
        return Err(wrong("a name of at most 64 letters, digits, - and _"));
    }
    let mut limit_bytes = MAX_HISTORY_BYTES;
    let mut at = Some(value);
    if let Some(table) = value.as_table() {
        if table.keys().any(|k| k != "address" && k != "limit_bytes") {
            return Err(wrong("only address and limit_bytes"));
        }
        at = table.get("address");
        if let Some(limit) = table.get("limit_bytes") {
            limit_bytes = integer_in(limit, MIN_HISTORY_BYTES, MAX_HISTORY_BYTES)
                .ok_or_else(|| wrong("limit_bytes from 1000000 to 1000000000"))?;
        }
    }
    let address = at.and_then(|at| address(at, port));
    Ok(HubMachine {
        address: address.ok_or_else(|| wrong("an address such as \"100.64.0.7\""))?,
        limit_bytes,
        id,
    })
}

/// Takes the table `key` out of `root`. A machine listed again replaces the one before.
pub(super) fn machines(
    root: &mut Table,
    key: &str,
    port: u16,
    out: &mut Vec<HubMachine>,
) -> Result<(), ConfigError> {
    let table = match root.remove(key) {
        None => return Ok(()),
        Some(Value::Table(table)) => table,
        Some(other) => return Err(invalid(key.to_owned(), &other, "a table")),
    };
    for (id, value) in table {
        let machine = machine(id, &value, port)?;
        out.retain(|known| known.id != machine.id);
        out.push(machine);
    }
    Ok(())
}

pub(super) fn section(
    root: &mut Table,
    port: u16,
    out: &mut Vec<HubMachine>,
) -> Result<(), ConfigError> {
    let mut section = Section::take(root, "hub")?;
    machines(&mut section.table, "machines", port, out)?;
    section.finish("machines")
}
