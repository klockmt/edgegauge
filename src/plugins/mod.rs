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

use std::time::SystemTime;

use crate::api::PluginFailure;
use crate::config::PluginSettings;
use crate::plugin_format::Report;

#[derive(Debug, Clone, PartialEq)]
pub struct Collected {
    pub id: String,
    pub report: Result<Report, PluginFailure>,
}

#[derive(Debug)]
pub struct Plugins {
    #[expect(dead_code, reason = "the directories lot E reads")]
    settings: PluginSettings,
}

impl Plugins {
    pub fn new(settings: &PluginSettings) -> Plugins {
        Plugins {
            settings: settings.clone(),
        }
    }

    /// Every plugin's report as of `now`, against which `ttl_s` is counted.
    pub async fn collect(&mut self, _now: SystemTime) -> Vec<Collected> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[tokio::test]
    async fn finds_no_plugin_yet() {
        let mut plugins = Plugins::new(&Config::default().plugins);
        assert!(plugins.collect(SystemTime::now()).await.is_empty());
    }
}
