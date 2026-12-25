//! `serve --demo <dir>`: answers from the made-up figures of `fixtures/`, so that the page can be
//! built against a real server. `--demo-state <name>` picks `status-<name>.json`.

use std::fmt;
use std::path::Path;

use serde::de::DeserializeOwned;

use crate::agent::Moment;
use crate::api::{Capabilities, HistoryAnswer, HistoryInfo, Period, Range, Series, Status};
use crate::config::MAX_HISTORY_BYTES;
use crate::query::{HistoryQuery, Span};
use crate::series::SeriesId;
use crate::server::Source;

#[derive(Debug)]
pub struct Demo {
    status: Status,
    histories: Vec<(Period, HistoryAnswer)>,
}

/// A fixture that could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoError(pub String);

impl fmt::Display for DemoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DemoError {}

fn read<T: DeserializeOwned>(dir: &Path, name: &str) -> Result<T, DemoError> {
    let path = dir.join(name);
    let fail = |cause: String| DemoError(format!("fixture {}: {cause}", path.display()));
    let text = std::fs::read(&path).map_err(|e| fail(e.to_string()))?;
    serde_json::from_slice(&text).map_err(|e| fail(e.to_string()))
}

impl Demo {
    pub fn load(dir: &Path, state: &str) -> Result<Demo, DemoError> {
        let history = |period: Period| {
            let name = format!("history-{}.json", period.name());
            Ok((period, read(dir, &name)?))
        };
        Ok(Demo {
            status: read(dir, &format!("status-{state}.json"))?,
            histories: Period::ALL
                .map(history)
                .into_iter()
                .collect::<Result<_, _>>()?,
        })
    }

    /// As with the agent, there is no history while the clock is not synchronised: that is how the
    /// first run and the all-null situations look.
    fn has_history(&self) -> bool {
        self.status.time.clock_synchronised == Some(true)
    }

    /// The recorded columns of one series, when the fixtures have them for this request.
    fn column(&self, span: Span, id: &SeriesId) -> Option<&Series> {
        let Span::Period(period) = span else {
            return None;
        };
        let (_, answer) = self.histories.iter().find(|(p, _)| *p == period)?;
        answer
            .series
            .iter()
            .find(|series| series.id == *id && self.has_history())
    }

    fn answer(&self, query: &HistoryQuery, range: Range) -> HistoryAnswer {
        let series = query.series.iter().map(|id| {
            let gaps = || Series::gaps(id.clone(), range.points);
            self.column(query.span, id).cloned().unwrap_or_else(gaps)
        });
        HistoryAnswer::new(range, series.collect())
    }
}

impl Source for Demo {
    async fn status(&self) -> Status {
        let mut status = self.status.clone();
        if self.has_history() {
            status.time.unix_s = Moment::now().unix_s();
        }
        status
    }

    async fn history(&self, query: HistoryQuery) -> Option<HistoryAnswer> {
        let range = query.range(Moment::now().unix_s());
        Some(self.answer(&query, range))
    }

    async fn capabilities(&self) -> Capabilities {
        let recorded = self.histories.iter().flat_map(|(_, a)| &a.series);
        let mut series: Vec<SeriesId> = recorded.map(|s| s.id.clone()).collect();
        series.sort();
        series.dedup();
        series.retain(|_| self.has_history());
        let history = HistoryInfo {
            limit_bytes: MAX_HISTORY_BYTES,
            used_bytes: None,
            oldest_unix_s: None,
        };
        Capabilities::new(series, Some(history), self.status.containers.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo(state: &str) -> Demo {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        Demo::load(&dir, state).unwrap()
    }

    fn query(rest: &str) -> HistoryQuery {
        let pair = |part: &str| {
            let (name, value) = part.split_once('=').unwrap();
            (name.to_owned(), value.to_owned())
        };
        let text = format!("series=cpu.usage_pct&series=cpu.load_1m&{rest}");
        HistoryQuery::parse(&text.split('&').map(pair).collect::<Vec<_>>()).unwrap()
    }

    #[tokio::test]
    async fn answers_the_fixture_of_a_period_at_the_present_time() {
        let answer = demo("ok").history(query("period=1h")).await.unwrap();
        assert!(answer.from_unix_s + 3600 >= Moment::now().unix_s());
        assert_eq!(answer.series[0].mean.len(), 60);
        assert!(answer.series[0].mean.iter().all(Option::is_some));
        // The fixtures have no load: gaps, as for anything never recorded.
        assert!(answer.series[1].mean.iter().all(Option::is_none));
    }

    #[tokio::test]
    async fn has_no_history_in_a_range_or_without_a_clock() {
        let range = demo("ok")
            .history(query("from=0&to=100&points=10"))
            .await
            .unwrap();
        assert!(range.series[0].mean.iter().all(Option::is_none));
        let first = demo("first-run");
        let answer = first.history(query("period=15min")).await.unwrap();
        assert!(answer.series[0].mean.iter().all(Option::is_none));
        assert!(first.capabilities().await.series.is_empty());
        assert_eq!(first.status().await.time.unix_s, 1000);
    }

    #[tokio::test]
    async fn serves_the_status_it_was_given() {
        let problem = demo("problem").status().await;
        assert_eq!(problem.problems.len(), 2);
        assert!((problem.time.unix_s - Moment::now().unix_s()).abs() <= 1);
        let capabilities = demo("attention").capabilities().await;
        assert!(capabilities.containers);
        assert_eq!(capabilities.series.len(), 5);
    }

    #[test]
    fn names_the_fixture_it_cannot_read() {
        let error = Demo::load(Path::new("/nowhere"), "ok").unwrap_err();
        assert!(error.to_string().contains("status-ok.json"), "{error}");
    }
}
