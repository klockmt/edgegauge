//! The query of `GET /api/v1/history`:
//! `series=<id>` (repeated, at most 16, each once) with either `period=15min|1h|24h|7d`
//! or `from=<unix_s>&to=<unix_s>&points=<n>`, `n` at most 1000.

use std::collections::{BTreeMap, BTreeSet};

use crate::api::{MAX_POINTS, MAX_SERIES, Period, Range, SAMPLE_INTERVAL_S};
use crate::series::SeriesId;

/// The year 2100: later times are a mistake, and this keeps the arithmetic in range.
const LAST_UNIX_S: i64 = 4_102_444_800;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryQuery {
    pub series: Vec<SeriesId>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    /// A period that ends now.
    Period(Period),
    Exact {
        from_unix_s: i64,
        to_unix_s: i64,
        points: u32,
    },
}

/// Any query that is not of the form above. It carries nothing of the input, so it cannot echo it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadQuery;

impl HistoryQuery {
    /// Reads the decoded `name=value` pairs of the query.
    ///
    /// ```
    /// # use edgegauge::query::HistoryQuery;
    /// let pair = |k: &str, v: &str| (k.to_owned(), v.to_owned());
    /// let pairs = [pair("series", "cpu.usage_pct"), pair("period", "1h")];
    /// assert_eq!(HistoryQuery::parse(&pairs).unwrap().range(7200).points, 60);
    /// ```
    pub fn parse(pairs: &[(String, String)]) -> Result<HistoryQuery, BadQuery> {
        let mut series = Vec::new();
        let mut rest = BTreeMap::new();
        for (name, value) in pairs {
            if name == "series" {
                series.push(value.parse().map_err(|_| BadQuery)?);
            } else if rest.insert(name.as_str(), value.as_str()).is_some() {
                return Err(BadQuery);
            }
        }
        if series.is_empty() || series.len() > MAX_SERIES || repeats(&series) {
            return Err(BadQuery);
        }
        Ok(HistoryQuery {
            series,
            span: span(&rest)?,
        })
    }

    /// The time axis of the answer, for a request made at `now_unix_s`.
    pub fn range(&self, now_unix_s: i64) -> Range {
        match self.span {
            Span::Period(period) => ending_at(period, now_unix_s),
            Span::Exact {
                from_unix_s,
                to_unix_s,
                points,
            } => exact(from_unix_s, (to_unix_s - from_unix_s) as u32, points),
        }
    }
}

/// A series asked for twice would be answered twice: size for nothing.
fn repeats(series: &[SeriesId]) -> bool {
    let mut seen = BTreeSet::new();
    !series.iter().all(|id| seen.insert(id))
}

/// Ends at the next step boundary, so that the points stay put from one poll to the next.
fn ending_at(period: Period, now_unix_s: i64) -> Range {
    let step = i64::from(period.step_s());
    let end = (now_unix_s.div_euclid(step) + 1) * step;
    Range {
        from_unix_s: end - step * i64::from(period.points()),
        step_s: period.step_s(),
        points: period.points(),
    }
}

/// At most `points` points, none finer than a sample.
fn exact(from_unix_s: i64, length_s: u32, points: u32) -> Range {
    let step_s = length_s.div_ceil(points).max(SAMPLE_INTERVAL_S);
    Range {
        from_unix_s,
        step_s,
        points: length_s.div_ceil(step_s),
    }
}

fn number(text: &str) -> Result<i64, BadQuery> {
    let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let value = digits.then(|| text.parse().ok()).flatten();
    value.filter(|n| *n <= LAST_UNIX_S).ok_or(BadQuery)
}

fn span(rest: &BTreeMap<&str, &str>) -> Result<Span, BadQuery> {
    let names: Vec<&str> = rest.keys().copied().collect();
    match names.as_slice() {
        ["period"] => Period::ALL
            .into_iter()
            .find(|period| period.name() == rest["period"])
            .map(Span::Period)
            .ok_or(BadQuery),
        ["from", "points", "to"] => exact_span(rest),
        _ => Err(BadQuery),
    }
}

fn exact_span(rest: &BTreeMap<&str, &str>) -> Result<Span, BadQuery> {
    let from_unix_s = number(rest["from"])?;
    let to_unix_s = number(rest["to"])?;
    let points = u32::try_from(number(rest["points"])?).map_err(|_| BadQuery)?;
    if to_unix_s <= from_unix_s || !(1..=MAX_POINTS).contains(&points) {
        return Err(BadQuery);
    }
    Ok(Span::Exact {
        from_unix_s,
        to_unix_s,
        points,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses `a=1&b=2`, already decoded.
    fn parse(query: &str) -> Result<HistoryQuery, BadQuery> {
        let pair = |part: &str| {
            let (name, value) = part.split_once('=').unwrap_or((part, ""));
            (name.to_owned(), value.to_owned())
        };
        HistoryQuery::parse(&query.split('&').map(pair).collect::<Vec<_>>())
    }

    #[test]
    fn reads_several_series_and_a_period() {
        let query = parse("series=cpu.usage_pct&period=24h&series=disks.used_bytes:/").unwrap();
        assert_eq!(query.series.len(), 2);
        assert_eq!(query.span, Span::Period(Period::Day));
    }

    #[test]
    fn ends_a_period_at_the_next_step() {
        let range = parse("series=cpu.usage_pct&period=1h")
            .unwrap()
            .range(7_201);
        assert_eq!(range.step_s, 60);
        assert_eq!(range.from_unix_s + 60 * 60, 7_260);
    }

    #[test]
    fn keeps_an_exact_range_within_the_points_and_the_sample_interval() {
        let fine = parse("series=cpu.load_1m&from=1000&to=1095&points=90").unwrap();
        assert_eq!((fine.range(0).step_s, fine.range(0).points), (10, 10));
        let coarse = parse("series=cpu.load_1m&from=0&to=1001&points=10").unwrap();
        assert_eq!((coarse.range(0).step_s, coarse.range(0).points), (101, 10));
    }

    #[test]
    fn refuses_unknown_missing_and_malformed_input() {
        let seventeen = "series=cpu.usage_pct&".repeat(17) + "period=1h";
        let bad = [
            "period=1h",
            "series=nothing&period=1h",
            "series=cpu.usage_pct",
            "series=cpu.usage_pct&period=2h",
            "series=cpu.usage_pct&period=1h&period=1h",
            "series=cpu.usage_pct&period=1h&from=1",
            "series=cpu.usage_pct&period=1h&other=1",
            "series=cpu.usage_pct&from=1&to=2",
            "series=cpu.usage_pct&from=2&to=1&points=1",
            "series=cpu.usage_pct&from=-1&to=1&points=1",
            "series=cpu.usage_pct&from=+1&to=2&points=1",
            "series=cpu.usage_pct&from=1&to=99999999999&points=1",
            "series=cpu.usage_pct&from=1&to=2&points=0",
            "series=cpu.usage_pct&from=1&to=2&points=1001",
            "series=cpu.usage_pct&series=cpu.load_1m&series=cpu.usage_pct&period=1h",
            seventeen.as_str(),
        ];
        for query in bad {
            assert_eq!(parse(query), Err(BadQuery), "{query}");
        }
    }
}
