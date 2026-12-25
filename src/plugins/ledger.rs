//! What the agent remembers of each file from one sample to the next: the answer made of it, and
//! the log lines, written when a trouble starts and when it ends and not every 10 s.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use tokio::process::Child;

use super::budget::Budget;
use super::{Collected, Failed, Ran};
use crate::api::PluginFailure;
use crate::log;
use crate::plugin_format::Report;

const FAILED: &str = "plugin_failed";
const REFUSED: &str = "plugin_refused";
const DUPLICATE: &str = "plugin_duplicate";
const RECOVERED: &str = "plugin_recovered";
const LEFT: &str = "plugin_left_process";

/// Enough for the reason and the start of stderr.
const LOG_CHARS: usize = 300;

/// The event and what to say about it.
type Trouble = (&'static str, String);

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Line {
    pub event: &'static str,
    pub detail: String,
}

impl Line {
    pub fn log(&self) {
        match self.event {
            RECOVERED => log::info(self.event, &self.detail),
            _ => log::error(self.event, &self.detail),
        }
    }
}

#[derive(Debug, Default)]
struct Known {
    /// The id of the first report, kept for as long as the file is there: history and problems
    /// refer to it, and an id that changed at every sample would fill the history.
    id: Option<String>,
    /// The event last logged, while it lasts.
    trouble: Option<&'static str>,
    /// A run that did not end: no other is started meanwhile.
    stuck: Option<Child>,
}

#[derive(Debug, Default)]
pub(super) struct Ledger {
    known: BTreeMap<PathBuf, Known>,
    budget: Budget,
    /// Whether the last sample had processes to end, so that the log says it once.
    strays: bool,
}

impl Ledger {
    pub fn hold(&mut self, path: &Path, stuck: Option<Child>) {
        if stuck.is_some() {
            self.known.entry(path.to_owned()).or_default().stuck = stuck;
        }
    }

    /// The processes that were killed and have not ended.
    pub fn stuck(&self) -> BTreeSet<u32> {
        let stuck = self.known.values().filter_map(|known| known.stuck.as_ref());
        stuck.filter_map(Child::id).collect()
    }

    /// The line for the programs that were ended because a plugin left them behind. Which
    /// plugin did cannot be told: they are in no group of its runs any more.
    pub fn note_strays(&mut self, ended: &[String]) -> Option<Line> {
        let before = std::mem::replace(&mut self.strays, !ended.is_empty());
        if before || ended.is_empty() {
            return None;
        }
        let programs = ended.join(", ");
        let detail = format!("ended what a plugin left outside its process group: {programs}");
        Some(Line {
            event: LEFT,
            detail: one_line(&detail),
        })
    }

    pub fn still_running(&mut self, path: &Path) -> bool {
        let Some(known) = self.known.get_mut(path) else {
            return false;
        };
        let child = known.stuck.as_mut();
        let running = child.is_some_and(|child| matches!(child.try_wait(), Ok(None)));
        if !running {
            known.stuck = None;
        }
        running
    }

    /// The answer for one sample, in the order given. The first file to claim an id keeps it.
    pub fn settle(&mut self, outcomes: Vec<(PathBuf, Ran)>) -> (Vec<Collected>, Vec<Line>) {
        let present: BTreeSet<&PathBuf> = outcomes.iter().map(|(path, _)| path).collect();
        self.known.retain(|path, _| present.contains(path));
        let mut taken = BTreeSet::new();
        let mut answer = Vec::new();
        let mut lines = Vec::new();
        for (path, ran) in outcomes {
            let known = self.known.entry(path.clone()).or_default();
            let trouble = match ran {
                Ran::Gone => continue,
                Ran::Refused(why) => Some((REFUSED, why)),
                Ran::Reported(report) => {
                    let (collected, why) = known.identify(&path, report);
                    keep_unique(collected, why, &mut taken, &mut self.budget, &mut answer)
                }
            };
            lines.extend(known.note(&path, trouble));
        }
        (answer, lines)
    }
}

fn keep_unique(
    collected: Collected,
    why: Option<String>,
    taken: &mut BTreeSet<String>,
    budget: &mut Budget,
    answer: &mut Vec<Collected>,
) -> Option<Trouble> {
    if !taken.insert(collected.id.clone()) {
        let why = format!("id {:?} is taken by an earlier plugin", collected.id);
        return Some((DUPLICATE, why));
    }
    let (collected, why) = within(budget, collected, why);
    answer.push(collected);
    why.map(|why| (FAILED, why))
}

/// A report that would name more figures than allowed is a failure, never cut.
fn within(
    budget: &mut Budget,
    mut collected: Collected,
    why: Option<String>,
) -> (Collected, Option<String>) {
    let report = collected.report.as_ref();
    let Err(over) = report.map_or(Ok(()), |report| budget.admit(report)) else {
        return (collected, why);
    };
    collected.report = Err(PluginFailure::Invalid);
    (collected, Some(over))
}

impl Known {
    /// The plugin's entry in the answer, and why it failed if it did.
    fn identify(
        &mut self,
        path: &Path,
        report: Result<Report, Failed>,
    ) -> (Collected, Option<String>) {
        match report {
            Ok(report) => self.pinned(report),
            Err(failed) => {
                self.id = self.id.take().or(failed.id);
                let id = self.id.clone().unwrap_or_else(|| name_id(path));
                let report = Err(failed.failure);
                (Collected { id, report }, Some(failed.why))
            }
        }
    }

    fn pinned(&mut self, report: Report) -> (Collected, Option<String>) {
        let id = self.id.get_or_insert_with(|| report.id.clone()).clone();
        if report.id == id {
            let report = Ok(report);
            return (Collected { id, report }, None);
        }
        let why = format!(
            "id {:?}: expected {id:?}, as first reported by this file",
            report.id
        );
        let report = Err(PluginFailure::Invalid);
        (Collected { id, report }, Some(why))
    }

    fn note(&mut self, path: &Path, trouble: Option<Trouble>) -> Option<Line> {
        let path = path.display();
        let Some((event, why)) = trouble else {
            self.trouble.take()?;
            let detail = path.to_string();
            return Some(Line {
                event: RECOVERED,
                detail,
            });
        };
        if self.trouble.replace(event) == Some(event) {
            return None;
        }
        let detail = format!("{path}: {}", one_line(&why));
        Some(Line { event, detail })
    }
}

/// A plugin chooses part of what is logged about it, so it is flattened and cut.
fn one_line(text: &str) -> String {
    let breaks = |c: char| c.is_whitespace() || c.is_control();
    let words: Vec<&str> = text.split(breaks).filter(|word| !word.is_empty()).collect();
    words.join(" ").chars().take(LOG_CHARS).collect()
}

/// The id of a plugin that never reported one: its file name without extension, in the letters
/// an id may have.
fn name_id(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let fit = |c: char| match c.to_ascii_lowercase() {
        c @ ('a'..='z' | '0'..='9' | '_' | '-') => c,
        _ => '_',
    };
    stem.chars().map(fit).take(64).collect()
}

#[cfg(test)]
mod tests;
