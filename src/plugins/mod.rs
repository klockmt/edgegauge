//! Lot E: runs the exec plugins and reads the files of `metrics.d`.
//!
//! Contract with the agent:
//! - [`Plugins::collect`] is called once per sample, and must end well within the sample
//!   interval: each exec plugin has a timeout and a cap on its output, gets a clean environment,
//!   and nothing from a request.
//! - A report is only accepted through `plugin_format::Report::parse`; a file also needs `ttl_s`.
//! - A plugin that fails is returned with the reason, under its report's id or, when there is no
//!   report, under its file name without extension made to fit `is_plugin_id`.
//! - Ids are unique in the answer, and the order stays the same from call to call.
//! - The future must be `Send`.

mod file;
mod ledger;
mod sources;
#[cfg(test)]
mod testing;

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::api::PluginFailure;
use crate::config::PluginSettings;
use crate::plugin_format::Report;
use ledger::{Ledger, Line};

/// The most one report may weigh.
const MAX_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Collected {
    pub id: String,
    pub report: Result<Report, PluginFailure>,
}

/// Why a plugin has no report this time.
#[derive(Debug)]
struct Failed {
    failure: PluginFailure,
    /// For the log, never for the API.
    why: String,
    /// The id of the report that was refused, when it could be read.
    id: Option<String>,
}

impl Failed {
    fn new(failure: PluginFailure, why: String) -> Failed {
        Failed {
            failure,
            why,
            id: None,
        }
    }

    fn invalid(why: String) -> Failed {
        Failed::new(PluginFailure::Invalid, why)
    }

    fn of(mut self, report: &Report) -> Failed {
        self.id = Some(report.id.clone());
        self
    }
}

/// What became of one file.
#[derive(Debug)]
enum Ran {
    Reported(Result<Report, Failed>),
    /// Not a plugin to be trusted: left out of the answer.
    Refused(String),
    /// Removed after the directory was listed.
    Gone,
}

impl Ran {
    fn failed(failure: PluginFailure, why: String) -> Ran {
        Ran::Reported(Err(Failed::new(failure, why)))
    }
}

/// Every plugin of the configured directories.
///
/// ```no_run
/// # use std::time::SystemTime;
/// # use edgegauge::{config::Config, plugins::Plugins};
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// let mut plugins = Plugins::new(&Config::default().plugins);
/// for plugin in plugins.collect(SystemTime::now()).await {
///     println!("{}: {}", plugin.id, plugin.report.is_ok());
/// }
/// # }
/// ```
#[derive(Debug)]
pub struct Plugins {
    settings: PluginSettings,
    agent_uid: u32,
    ledger: Ledger,
}

impl Plugins {
    pub fn new(settings: &PluginSettings) -> Plugins {
        Plugins {
            settings: settings.clone(),
            agent_uid: sources::agent_uid(),
            ledger: Ledger::default(),
        }
    }

    /// Every plugin's report as of `now`, against which `ttl_s` is counted.
    pub async fn collect(&mut self, now: SystemTime) -> Vec<Collected> {
        let (collected, lines) = self.round(now).await;
        lines.iter().for_each(Line::log);
        collected
    }

    /// One sample, with the log lines it gives.
    async fn round(&mut self, now: SystemTime) -> (Vec<Collected>, Vec<Line>) {
        let found = sources::find(&self.settings, self.agent_uid);
        let read = |path: &Path| file::read(path, now, self.agent_uid, MAX_BYTES);
        let mut outcomes: Vec<(PathBuf, Ran)> = found
            .files
            .into_iter()
            .map(|path| {
                let ran = read(&path);
                (path, ran)
            })
            .collect();
        let refused = found.refused.into_iter();
        outcomes.extend(refused.map(|r| (r.path, Ran::Refused(r.why))));
        self.ledger.settle(outcomes)
    }
}

#[cfg(test)]
mod tests;
