//! How many figures the plugins may name while the agent runs. Each new id is a new series of the
//! history, whose size limit the machine's own figures share: a plugin that invents ids would push
//! them out, and the series held in memory would in the end stop the agent.

use std::collections::{BTreeMap, BTreeSet};

use crate::plugin_format::{Report, Sum};

/// Ids of items and sums, counted together: a report at its limit, and room for ids that change
/// with the machine, such as containers that come and go.
pub(super) const MAX_IDS_PER_PLUGIN: usize = 256;
/// Of all plugins together, so that a new plugin id does not start the count again.
pub(super) const MAX_IDS: usize = 2048;

/// The ids named so far, by plugin id. Forgotten when the agent stops.
#[derive(Debug, Default)]
pub(super) struct Budget {
    named: BTreeMap<String, BTreeSet<String>>,
    total: usize,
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
        self.check(known.map_or(0, BTreeSet::len), new.len())?;
        if !new.is_empty() {
            self.total += new.len();
            self.named.entry(report.id.clone()).or_default().extend(new);
        }
        Ok(())
    }

    /// Whether `new` ids fit after the plugin's `had` and those of all plugins.
    fn check(&self, had: usize, new: usize) -> Result<(), String> {
        if had + new > MAX_IDS_PER_PLUGIN {
            return Err(format!(
                "{new} new item ids after {had}: a plugin may name {MAX_IDS_PER_PLUGIN} \
                 while the agent runs"
            ));
        }
        if self.total + new > MAX_IDS {
            return Err(format!(
                "{new} new item ids after {} of all plugins: they may name {MAX_IDS} \
                 while the agent runs",
                self.total
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
