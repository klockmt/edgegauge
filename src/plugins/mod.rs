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

mod budget;
mod exec;
mod file;
mod ledger;
mod orphans;
mod sources;
#[cfg(test)]
mod testing;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tokio::task::JoinSet;

use crate::api::PluginFailure;
use crate::config::PluginSettings;
use crate::plugin_format::Report;
use ledger::{Ledger, Line};
pub use orphans::adopt_orphans;
use sources::{Channel, Source};

/// Exec plugins run together, so a sample waits at most `timeout` and `grace` for all of them:
/// well within the 10 s between samples.
const LIMITS: Limits = Limits {
    timeout: Duration::from_secs(3),
    grace: Duration::from_secs(1),
    max_bytes: 64 * 1024,
};

#[derive(Debug, Clone, Copy)]
struct Limits {
    /// How long an exec plugin may run.
    timeout: Duration,
    /// How long a killed one may take to end.
    grace: Duration,
    /// The most one report may weigh, printed or in a file.
    max_bytes: usize,
}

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

    fn with_stderr(mut self, errors: &[u8]) -> Failed {
        if !errors.is_empty() {
            let errors = String::from_utf8_lossy(errors);
            self.why = format!("{}; stderr: {errors}", self.why);
        }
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
    limits: Limits,
    ledger: Ledger,
    /// Whether what plugins leave behind comes to this process ([`adopt_orphans`]).
    adopts: bool,
}

impl Plugins {
    pub fn new(settings: &PluginSettings) -> Plugins {
        Plugins {
            settings: settings.clone(),
            agent_uid: sources::agent_uid(),
            limits: LIMITS,
            ledger: Ledger::default(),
            adopts: orphans::adopts(),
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
        let mut outcomes = self.run_all(found.sources, now).await;
        let refused = found.refused.into_iter();
        outcomes.extend(refused.map(|r| (r.path, Ran::Refused(r.why))));
        let (collected, mut lines) = self.ledger.settle(outcomes);
        if self.adopts {
            // No plugin runs now: what is left is what one left behind.
            let ended = orphans::end_strays(&self.ledger.stuck()).await;
            lines.extend(self.ledger.note_strays(&ended));
        }
        (collected, lines)
    }

    /// Reads the files and runs the programs, all at once; the answers keep the sources' order.
    async fn run_all(&mut self, sources: Vec<Source>, now: SystemTime) -> Vec<(PathBuf, Ran)> {
        let mut running = JoinSet::new();
        let mut outcomes = Vec::new();
        for source in sources {
            let Source {
                path,
                target,
                channel,
            } = source;
            let ran = match channel {
                Channel::Exec => self.start(&path, target, outcomes.len(), &mut running),
                Channel::Metrics => file::read(&target, now, self.agent_uid, self.limits.max_bytes),
            };
            outcomes.push((path, ran));
        }
        while let Some(joined) = running.join_next().await {
            if let Ok((index, run)) = joined {
                let (path, ran): &mut (PathBuf, Ran) = &mut outcomes[index];
                self.ledger.hold(path, run.stuck);
                *ran = Ran::Reported(run.report);
            }
        }
        outcomes
    }

    /// Starts a run of `program` that will replace what is returned here at `index`.
    fn start(
        &mut self,
        path: &Path,
        program: PathBuf,
        index: usize,
        running: &mut JoinSet<(usize, exec::Run)>,
    ) -> Ran {
        if self.ledger.still_running(path) {
            let why = "its last run has not ended, though killed".to_owned();
            return Ran::failed(PluginFailure::Timeout, why);
        }
        let limits = self.limits;
        running.spawn(async move { (index, exec::run(program, limits).await) });
        Ran::failed(PluginFailure::ExitStatus, "the run was lost".to_owned())
    }
}

#[cfg(test)]
mod tests;
