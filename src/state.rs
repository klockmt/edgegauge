//! Lot B: decides what is wrong, and since when. The page and, later, the hub only show it.
//!
//! Contract with the agent:
//! - [`Judge::judge`] is called for every reading, sampled or live, in the order they were taken.
//!   It returns all problems of that moment; `api::State::of` turns them into the machine's state.
//! - `since_s` counts from the first call that saw the problem, using `now`, a clock that does not
//!   jump. A problem that went away and came back starts again.
//! - A problem is reported at the worst it was seen in the last 30 s, and has gone away once it
//!   was not seen for 30 s. So a value hovering around a threshold neither flickers nor restarts
//!   its `since_s`.
//! - A `None` figure is neither fine nor wrong: it raises no problem.
//! - Problems come first, then attention, each in the order disks, memory, services, plugins.
//!
//! Temperatures raise nothing here: only a plugin knows its device's limits.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::time::{Duration, Instant};

use crate::api::{
    Disk, Item, Level, Memory, Plugin, Problem, ProblemCode, Section, State, Unit, Value,
};
use crate::collect::Reading;
use crate::config::Thresholds;

/// Three samples.
const HOLD: Duration = Duration::from_secs(30);

/// What makes two sightings the same problem, in the order they are listed.
type Key = (u8, Option<String>, Option<String>);

#[derive(Debug)]
struct Open {
    problem: Problem,
    since: Instant,
    /// When `problem`, as it stands, was last seen.
    seen: Instant,
}

#[derive(Debug)]
pub struct Judge {
    thresholds: Thresholds,
    essential_services: Vec<String>,
    open: BTreeMap<Key, Open>,
}

impl Judge {
    pub fn new(thresholds: Thresholds, essential_services: Vec<String>) -> Judge {
        Judge {
            thresholds,
            essential_services,
            open: BTreeMap::new(),
        }
    }

    /// The problems of this reading and these plugins.
    pub fn judge(&mut self, reading: &Reading, plugins: &[Plugin], now: Instant) -> Vec<Problem> {
        for problem in self.found(reading, plugins) {
            self.note(problem, now);
        }
        let held = |seen: Instant| now.saturating_duration_since(seen) <= HOLD;
        self.open.retain(|_, open| held(open.seen));
        let report = |open: &Open| Problem {
            since_s: now.saturating_duration_since(open.since).as_secs(),
            ..open.problem.clone()
        };
        let mut problems: Vec<Problem> = self.open.values().map(report).collect();
        problems.sort_by_key(|p| p.level != Level::Problem);
        problems
    }

    fn found(&self, reading: &Reading, plugins: &[Plugin]) -> Vec<Problem> {
        let disks = reading.disks.iter().flatten();
        let units = reading.failed_services.iter().flatten();
        disks
            .filter_map(|disk| self.disk(disk))
            .chain(self.memory(&reading.memory))
            .chain(units.map(|unit| self.service(unit)))
            .chain(plugins.iter().flat_map(of_plugin))
            .collect()
    }

    fn note(&mut self, problem: Problem, now: Instant) {
        let key = (
            problem.code as u8,
            problem.plugin.clone(),
            problem.subject.clone(),
        );
        let new = Open {
            problem,
            since: now,
            seen: now,
        };
        match self.open.entry(key) {
            Entry::Vacant(entry) => {
                entry.insert(new);
            }
            Entry::Occupied(mut entry) => entry.get_mut().see(new),
        }
    }

    fn disk(&self, disk: &Disk) -> Option<Problem> {
        let used = disk.used_pct?;
        let level = if used >= f64::from(self.thresholds.disk_used_problem_pct) {
            Level::Problem
        } else if used >= f64::from(self.thresholds.disk_used_attention_pct) {
            Level::Attention
        } else {
            return None;
        };
        let mut problem = problem(level, ProblemCode::DiskUsed, Section::Disks);
        problem.subject = Some(disk.mount.clone());
        (problem.value, problem.unit) = (Some(used), Some(Unit::Pct));
        Some(problem)
    }

    fn memory(&self, memory: &Memory) -> Option<Problem> {
        let total = memory.total_bytes.filter(|total| *total > 0)?;
        let available = memory.available_bytes? as f64 * 100.0 / total as f64;
        let level = if available < f64::from(self.thresholds.memory_available_problem_pct) {
            Level::Problem
        } else if available < f64::from(self.thresholds.memory_available_attention_pct) {
            Level::Attention
        } else {
            return None;
        };
        let mut problem = problem(level, ProblemCode::MemoryAvailable, Section::Memory);
        (problem.value, problem.unit) = (Some(available), Some(Unit::Pct));
        Some(problem)
    }

    fn service(&self, unit: &str) -> Problem {
        let essential = self.essential_services.iter().any(|name| name == unit);
        let level = if essential {
            Level::Problem
        } else {
            Level::Attention
        };
        let mut problem = problem(level, ProblemCode::ServiceFailed, Section::Services);
        problem.subject = Some(unit.to_owned());
        problem
    }
}

impl Open {
    /// A milder sighting does not replace a worse one that is still fresh.
    fn see(&mut self, new: Open) {
        let milder = new.problem.level == Level::Attention && self.problem.level == Level::Problem;
        if milder && new.seen.saturating_duration_since(self.seen) <= HOLD {
            return;
        }
        self.problem = new.problem;
        self.seen = new.seen;
    }
}

fn problem(level: Level, code: ProblemCode, section: Section) -> Problem {
    Problem {
        level,
        code,
        section,
        subject: None,
        plugin: None,
        value: None,
        unit: None,
        since_s: 0,
    }
}

/// A plugin that could not report, and the items it says are not `ok`.
fn of_plugin(plugin: &Plugin) -> Vec<Problem> {
    let failed = plugin.failure.map(|_| {
        let level = Level::Attention;
        plugin_problem(plugin, level, ProblemCode::PluginFailed)
    });
    let items = plugin.items.iter().filter_map(|item| of_item(plugin, item));
    failed.into_iter().chain(items).collect()
}

fn of_item(plugin: &Plugin, item: &Item) -> Option<Problem> {
    let level = match item.state {
        State::Ok => return None,
        State::Attention => Level::Attention,
        State::Problem => Level::Problem,
    };
    let mut problem = plugin_problem(plugin, level, ProblemCode::PluginItem);
    problem.subject = Some(item.id.clone());
    if let Some(Value::Number { number, unit }) = item.value {
        (problem.value, problem.unit) = (Some(number), Some(unit));
    }
    Some(problem)
}

fn plugin_problem(plugin: &Plugin, level: Level, code: ProblemCode) -> Problem {
    let mut problem = problem(level, code, Section::Plugins);
    problem.plugin = Some(plugin.id.clone());
    problem
}

#[cfg(test)]
mod tests;
