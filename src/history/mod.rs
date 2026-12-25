//! Lot C: the history file.
//!
//! Contract with the agent (the levels, limit and rollback rules are in `docs/DESIGN.md`):
//! - [`History::open`] takes the directory and the limit from the settings and creates what it
//!   needs. On an error the agent runs without history.
//! - [`History::append`] gets one sample every 10 s. A sample whose `clock_synchronised` is not
//!   `Some(true)` must never reach the file. Writing in blocks every 5 minutes is decided here.
//! - [`History::query`] and [`History::raw`] see every appended sample, written or not.
//! - [`History::flush`] is called once, before the agent stops.
//!
//! The methods are `async` so that file work can move off the single thread with
//! `tokio::task::spawn_blocking`; their futures must be `Send`.

#[allow(dead_code)] // until the history uses it
mod block;
#[allow(dead_code)] // until the history uses it
mod codec;
#[allow(dead_code)] // until the history uses it
mod segment;
#[allow(dead_code)] // until the history uses it
mod store;

use std::io;

use crate::api::{HistoryInfo, Range, Series};
use crate::config::HistorySettings;
use crate::series::SeriesId;

/// The figures of one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub unix_s: i64,
    pub clock_synchronised: Option<bool>,
    /// Only the figures that could be read.
    pub values: Vec<(SeriesId, f64)>,
}

#[derive(Debug)]
pub struct History {
    settings: HistorySettings,
}

impl History {
    pub fn open(settings: &HistorySettings) -> io::Result<History> {
        Ok(History {
            settings: settings.clone(),
        })
    }

    pub async fn append(&mut self, _sample: &Sample) -> io::Result<()> {
        Ok(())
    }

    pub async fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }

    /// One series per id, in the order asked, each with `range.points` values per column.
    pub async fn query(&self, ids: &[SeriesId], range: Range) -> io::Result<Vec<Series>> {
        let gaps = |id: &SeriesId| Series::gaps(id.clone(), range.points);
        Ok(ids.iter().map(gaps).collect())
    }

    /// The samples of one series with `from_unix_s <= time < to_unix_s`, oldest first, as
    /// recorded. The daily sums use it; it is only asked for the last two days.
    pub async fn raw(
        &self,
        _id: &SeriesId,
        _from_unix_s: i64,
        _to_unix_s: i64,
    ) -> io::Result<Vec<(i64, f64)>> {
        Ok(Vec::new())
    }

    pub fn info(&self) -> HistoryInfo {
        HistoryInfo {
            limit_bytes: self.settings.limit_bytes,
            used_bytes: None,
            oldest_unix_s: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[tokio::test]
    async fn keeps_nothing_yet() {
        let mut history = History::open(&Config::default().history).unwrap();
        let id = SeriesId::CpuUsagePct;
        let sample = Sample {
            unix_s: 100,
            clock_synchronised: Some(true),
            values: vec![(id.clone(), 5.0)],
        };
        history.append(&sample).await.unwrap();
        history.flush().await.unwrap();
        assert!(history.raw(&id, 0, 200).await.unwrap().is_empty());
        assert_eq!(history.info().limit_bytes, 1_000_000_000);
    }

    #[tokio::test]
    async fn answers_gaps_of_the_asked_length() {
        let history = History::open(&Config::default().history).unwrap();
        let range = Range {
            from_unix_s: 0,
            step_s: 10,
            points: 4,
        };
        let series = history.query(&[SeriesId::CpuLoad1m], range).await.unwrap();
        assert_eq!(series, [Series::gaps(SeriesId::CpuLoad1m, 4)]);
    }
}
