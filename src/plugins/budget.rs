//! How many figures the plugins may name while the agent runs. Each new id is a new series of the
//! history, whose size limit the machine's own figures share: a plugin that invents ids would push
//! them out, and the series held in memory would in the end stop the agent.
//!
//! The room is split so that plugins that fill it do not stop another from reporting.

use std::collections::{BTreeMap, BTreeSet};

use crate::plugin_format::{Report, Sum};

/// Ids of items and sums, counted together: a report at its limit, and room for ids that change
/// with the machine, such as containers that come and go.
pub(super) const MAX_IDS_PER_PLUGIN: usize = 256;
/// Every plugin id has this many to itself.
pub(super) const OWN_IDS: usize = 32;
/// Beyond their own, all plugins take from this.
pub(super) const SHARED_IDS: usize = 1024;
/// The plugin ids that may name figures, or a writer that renames itself would get new ones of
/// its own for ever. With the above: at most 2560 series.
pub(super) const MAX_PLUGIN_IDS: usize = 48;

/// The ids named so far, by plugin id. Forgotten when the agent stops.
#[derive(Debug, Default)]
pub(super) struct Budget {
    named: BTreeMap<String, BTreeSet<String>>,
    shared: usize,
}

impl Budget {
    /// Counts what the report names for the first time. Over a limit, nothing of it is counted.
    pub fn admit(&mut self, report: &Report) -> Result<(), String> {
        let known = self.named.get(&report.id);
        let items = report.items.iter().map(|item| item.id.as_str());
        let new: Vec<String> = items
            .chain(report.sums.iter().map(Sum::id))
            .filter(|id| !known.is_some_and(|known| known.contains(*id)))
            .map(str::to_owned)
            .collect();
        if new.is_empty() {
            return Ok(());
        }
        let had = known.map_or(0, BTreeSet::len);
        let ids = had + new.len();
        let shared = beyond_own(ids) - beyond_own(had);
        self.check(had > 0, ids, shared)?;
        self.shared += shared;
        self.named.entry(report.id.clone()).or_default().extend(new);
        Ok(())
    }

    /// Whether a plugin may come to `ids`, `shared` more of them from what all share.
    fn check(&self, known: bool, ids: usize, shared: usize) -> Result<(), String> {
        let why = if ids > MAX_IDS_PER_PLUGIN {
            format!("{ids} item ids: a plugin may name {MAX_IDS_PER_PLUGIN}")
        } else if !known && self.named.len() >= MAX_PLUGIN_IDS {
            format!("one plugin id too many: {MAX_PLUGIN_IDS} may name figures")
        } else if self.shared + shared > SHARED_IDS {
            format!("{ids} item ids: {OWN_IDS} each, and the {SHARED_IDS} all share are taken")
        } else {
            return Ok(());
        };
        Err(format!("{why} while the agent runs"))
    }
}

fn beyond_own(ids: usize) -> usize {
    ids.saturating_sub(OWN_IDS)
}

#[cfg(test)]
mod tests;
