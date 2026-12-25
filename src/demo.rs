//! `serve --demo <dir>`: answers from the made-up figures of `fixtures/`, so that the page can be
//! built against a real server. `--demo-state <name>` picks `status-<name>.json`.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;

use serde::de::DeserializeOwned;

use crate::agent::Moment;
use crate::api::{
    BlockDevices, Capabilities, HistoryAnswer, HistoryInfo, Period, Range, Series, Status,
};
use crate::collect::Reading;
use crate::config::MAX_HISTORY_BYTES;
use crate::query::{HistoryQuery, Span};
use crate::series::{self, SeriesId};
use crate::server::Source;

#[derive(Debug)]
pub struct Demo {
    status: Status,
    /// The status's figures by series: where each curve has to end.
    figures: HashMap<SeriesId, f64>,
    histories: Vec<(Period, HistoryAnswer)>,
    blocks: BlockDevices,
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
        let status: Status = read(dir, &format!("status-{state}.json"))?;
        Ok(Demo {
            figures: figures(&status),
            status,
            blocks: read(dir, "block-devices.json")?,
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
            let figure = self.figures.get(id).copied();
            let recorded = self.column(query.span, id).zip(figure);
            recorded.map_or_else(gaps, |(series, figure)| ending_at(series.clone(), figure))
        });
        HistoryAnswer::new(range, series.collect())
    }
}

fn figures(status: &Status) -> HashMap<SeriesId, f64> {
    let reading = Reading {
        cpu: status.cpu.clone(),
        memory: status.memory.clone(),
        disks: status.disks.clone(),
        network: status.network.clone(),
        temperatures: status.temperatures.clone(),
        ..Reading::default()
    };
    series::points(&reading, &status.plugins)
        .into_iter()
        .collect()
}

/// The fixtures have one history for every state: its curve is moved to end at the state's figure.
fn ending_at(mut series: Series, figure: f64) -> Series {
    let Some(last) = series.mean.iter().rev().find_map(|value| *value) else {
        return series;
    };
    let percent = matches!(series.id, SeriesId::CpuUsagePct | SeriesId::CoreUsagePct(_));
    let ceiling = if percent { 100.0 } else { f64::MAX };
    let columns = [&mut series.mean, &mut series.min, &mut series.max];
    for value in columns.into_iter().flatten() {
        // Written so that the last point is exactly the figure.
        *value = value.map(|v| (figure - (last - v)).clamp(0.0, ceiling));
    }
    series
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

    async fn block_devices(&self) -> BlockDevices {
        self.blocks.clone()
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
        let answer = first.history(query("period=10min")).await.unwrap();
        assert!(answer.series[0].mean.iter().all(Option::is_none));
        assert!(first.capabilities().await.series.is_empty());
        assert_eq!(first.status().await.time.unix_s, 1000);
    }

    #[tokio::test]
    async fn ends_each_curve_at_the_figure_of_its_state() {
        for state in ["ok", "problem", "attention"] {
            let demo = demo(state);
            let status = demo.status().await;
            let interface = &status.network.as_ref().unwrap()[0];
            let disk = &status.disks.as_ref().unwrap()[0];
            let figures = [
                ("cpu.usage_pct", status.cpu.usage_pct),
                ("cpu.temperature_c", status.cpu.temperature_c),
                (
                    "memory.used_bytes",
                    status.memory.used_bytes.map(|b| b as f64),
                ),
                ("network.rx_bytes_per_s", interface.rx_bytes_per_s),
                ("network.tx_bytes_per_s", interface.tx_bytes_per_s),
                ("disks.used_bytes:/", disk.used_bytes.map(|b| b as f64)),
                ("disks.read_bytes_per_s:/", disk.read_bytes_per_s),
                ("disks.write_bytes_per_s:/", disk.write_bytes_per_s),
            ];
            for (id, figure) in figures {
                for period in Period::ALL {
                    check_end(&demo, id, period, figure).await;
                }
            }
        }
    }

    /// The last point is the figure, and the curve stays possible.
    async fn check_end(demo: &Demo, id: &str, period: Period, figure: Option<f64>) {
        let query = HistoryQuery {
            series: vec![id.parse().unwrap()],
            span: Span::Period(period),
        };
        let series = demo.history(query).await.unwrap().series.remove(0);
        let case = format!("{id} {}", period.name());
        assert_eq!(series.mean.iter().rev().find_map(|v| *v), figure, "{case}");
        let ceiling = if id.ends_with("_pct") {
            100.0
        } else {
            f64::MAX
        };
        for i in 0..series.mean.len() {
            if let (Some(min), Some(mean), Some(max)) =
                (series.min[i], series.mean[i], series.max[i])
            {
                assert!(
                    0.0 <= min && min <= mean && mean <= max && max <= ceiling,
                    "{case} {i}"
                );
            }
        }
    }

    #[tokio::test]
    async fn serves_the_status_it_was_given() {
        let problem = demo("problem").status().await;
        assert_eq!(problem.problems.len(), 2);
        assert!((problem.time.unix_s - Moment::now().unix_s()).abs() <= 1);
        let capabilities = demo("attention").capabilities().await;
        assert!(capabilities.containers);
        assert_eq!(capabilities.series.len(), 8);
    }

    #[test]
    fn names_the_fixture_it_cannot_read() {
        let error = Demo::load(Path::new("/nowhere"), "ok").unwrap_err();
        assert!(error.to_string().contains("status-ok.json"), "{error}");
    }
}
