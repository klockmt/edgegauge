//! The daily sums a plugin declares (`plugin_format::Sum`).
//!
//! Only measured time counts: a sample stands for the time until the next one, and across a gap
//! for one sample interval. So a day with holes adds up to less, never to a guess. A day without
//! any sample has no sum (`null`).
//!
//! A time above a limit may count only while a boolean item is true (`while`): a moment at which
//! it was false counts as zero, one at which it could not be read as nothing recorded.
//!
//! Reading a whole day every 10 s is too much for a phone, so each sum is read from the history
//! once and then follows the samples. It is read again on a new local day, when the plugin declares
//! it differently, and when the samples do not simply move forward: the clock was set back, or a
//! sample could not be recorded.

use std::collections::HashMap;
use std::future::Future;
use std::io;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::api::{Item, SAMPLE_INTERVAL_S, State, Unit, Value};
use crate::history::{History, Sample};
use crate::plugin_format::Sum;
use crate::series::SeriesId;

/// Samples further apart than this have a gap between them: one and a half intervals.
const LONGEST_STEP_S: i64 = SAMPLE_INTERVAL_S as i64 * 3 / 2;
/// How far past local midnight a sum reads: once the clock is set back, samples lie ahead of now.
const LOOK_AHEAD_S: i64 = 2 * 86_400;

/// Where a day's samples are read from: the history, or a fake in tests.
pub trait Recorded {
    /// As [`History::raw`].
    fn raw(
        &self,
        id: &SeriesId,
        from_unix_s: i64,
        to_unix_s: i64,
    ) -> impl Future<Output = io::Result<Vec<(i64, f64)>>> + Send;
}

impl Recorded for History {
    async fn raw(&self, id: &SeriesId, from: i64, to: i64) -> io::Result<Vec<(i64, f64)>> {
        History::raw(self, id, from, to).await
    }
}

/// The first second of the local day that `unix_s` is in.
pub fn local_day_start(unix_s: i64, zone: &TimeZone) -> Option<i64> {
    let now = Timestamp::from_second(unix_s)
        .ok()?
        .to_zoned_datetime(zone.clone());
    Some(now.start_of_day().ok()?.timestamp().as_second())
}

/// The seconds a sample stands for when the next one comes `step_s` later.
fn seconds(step_s: i64) -> f64 {
    let counted = (0..=LONGEST_STEP_S).contains(&step_s);
    let interval = i64::from(SAMPLE_INTERVAL_S);
    (if counted { step_s } else { interval }) as f64
}

fn plus(total: Option<f64>, rate: Option<f64>, seconds: f64) -> Option<f64> {
    let added = rate.map(|rate| total.unwrap_or(0.0) + rate * seconds);
    added.or(total)
}

/// A rate integrated over the samples so far. The newest one stands for one interval until the
/// next one says how long it lasted.
#[derive(Debug, Default)]
struct Integral {
    /// Of every sample but the newest; `None` while none of them had a rate.
    closed: Option<f64>,
    newest: Option<(i64, Option<f64>)>,
}

impl Integral {
    fn push(&mut self, time: i64, rate: Option<f64>) {
        if let Some((before, rate)) = self.newest.replace((time, rate)) {
            self.closed = plus(self.closed, rate, seconds(time - before));
        }
    }

    fn total(&self) -> Option<f64> {
        let rate = self.newest.and_then(|(_, rate)| rate);
        plus(self.closed, rate, f64::from(SAMPLE_INTERVAL_S))
    }
}

/// The series one sum reads.
#[derive(Debug, PartialEq)]
struct Reads {
    value: SeriesId,
    limit: Option<SeriesId>,
    only_while: Option<SeriesId>,
}

/// What the other series of a sum held at the moment of a value.
#[derive(Debug, Clone, Copy)]
struct Beside {
    limit: Option<f64>,
    /// The `while` item: 1 for true.
    flag: Option<f64>,
}

impl Reads {
    fn of(plugin: &str, sum: &Sum) -> Reads {
        let series = |item: &String| SeriesId::Plugin {
            plugin: plugin.to_owned(),
            item: item.clone(),
        };
        let (value, limit, only_while) = match sum {
            Sum::DailyEnergy { power, .. } => (power, None, None),
            Sum::DailyTimeAbove {
                item,
                limit,
                only_while,
                ..
            } => (item, Some(limit), only_while.as_ref()),
        };
        Reads {
            value: series(value),
            limit: limit.map(series),
            only_while: only_while.map(series),
        }
    }

    /// What a sample adds per second: its watts for energy; 1 or 0 for the time above a limit, and
    /// nothing at a moment without the limit or, where one is named, without the `while` item.
    fn rate(&self, value: f64, beside: Beside) -> Option<f64> {
        if self.limit.is_none() {
            return Some(value);
        }
        let counts = match self.only_while {
            None => true,
            Some(_) => beside.flag? == 1.0,
        };
        let above = value > beside.limit?;
        Some(f64::from(u8::from(counts && above)))
    }
}

/// A series the sum compares with, by the time of its samples; empty where there is none.
async fn by_time(
    history: &impl Recorded,
    id: Option<&SeriesId>,
    (start, end): (i64, i64),
) -> io::Result<HashMap<i64, f64>> {
    match id {
        Some(id) => Ok(history.raw(id, start, end).await?.into_iter().collect()),
        None => Ok(HashMap::new()),
    }
}

/// A sum that names other items than before is read anew only this long after the last time.
const CHANGED_EVERY_S: i64 = 300;

/// One sum of one local day.
#[derive(Debug)]
struct Total {
    reads: Reads,
    day_start: i64,
    /// When the history was read for it.
    read_at: i64,
    /// The time of the newest sample seen.
    latest: i64,
    /// `false` while the history holds samples later than the ones counted.
    whole: bool,
    integral: Integral,
}

impl Total {
    fn empty(reads: Reads, (day_start, read_at): (i64, i64)) -> Total {
        Total {
            reads,
            day_start,
            read_at,
            latest: i64::MIN,
            whole: true,
            integral: Integral::default(),
        }
    }

    /// Reads `day`, which is `[local midnight, now]` with the end excluded.
    async fn load(history: &impl Recorded, reads: Reads, day: (i64, i64)) -> io::Result<Total> {
        let (start, end) = day;
        let values = history.raw(&reads.value, start, start + LOOK_AHEAD_S);
        let values = values.await?;
        let limits = by_time(history, reads.limit.as_ref(), day).await?;
        let flags = by_time(history, reads.only_while.as_ref(), day).await?;
        let mut total = Total::empty(reads, day);
        for (time, value) in values {
            total.latest = total.latest.max(time);
            if time < end {
                let beside = Beside {
                    limit: limits.get(&time).copied(),
                    flag: flags.get(&time).copied(),
                };
                total.count(time, value, beside);
            } else {
                total.whole = false;
            }
        }
        Ok(total)
    }

    fn count(&mut self, time: i64, value: f64, beside: Beside) {
        self.integral.push(time, self.reads.rate(value, beside));
    }

    /// Takes in a new sample; `false` when the total cannot be carried on and must be read again.
    fn follow(&mut self, sample: &Sample) -> bool {
        if !self.whole || sample.unix_s <= self.latest {
            return false;
        }
        self.latest = sample.unix_s;
        let find = |wanted: &SeriesId| {
            let found = sample.values.iter().find(|(id, _)| id == wanted);
            found.map(|&(_, value)| value)
        };
        if let Some(value) = find(&self.reads.value) {
            let beside = Beside {
                limit: self.reads.limit.as_ref().and_then(find),
                flag: self.reads.only_while.as_ref().and_then(find),
            };
            self.count(sample.unix_s, value, beside);
        }
        true
    }
}

/// The running totals of the day, by plugin and sum id.
#[derive(Debug, Default)]
pub struct Totals(HashMap<(String, String), Total>);

impl Totals {
    /// Takes in a sample after the history was asked to keep it; `recorded` is `false` when that
    /// failed. Call it before asking for the items of this sample.
    pub fn follow(&mut self, sample: &Sample, recorded: bool) {
        // An unsynchronised sample never reaches the history, so it is part of no day.
        if sample.clock_synchronised != Some(true) {
            return;
        }
        if !recorded {
            self.0.clear();
            return;
        }
        self.0.retain(|_, total| total.follow(sample));
    }

    /// One sum as an item of its plugin. `day` is `[start of the local day, now]` with the end
    /// excluded; it is `None` while the clock is not synchronised, and then the value is `null`.
    pub async fn item(
        &mut self,
        history: Option<&impl Recorded>,
        plugin: &str,
        sum: &Sum,
        day: Option<(i64, i64)>,
    ) -> Item {
        let total = match (history, day) {
            (Some(history), Some(day)) => self.total(history, plugin, sum, day).await,
            _ => None,
        };
        let (number, unit) = match sum {
            Sum::DailyEnergy { .. } => (total.map(|joules| joules / 3600.0), Unit::Wh),
            Sum::DailyTimeAbove { .. } => (total, Unit::S),
        };
        Item {
            id: sum.id().to_owned(),
            label: sum.label().clone(),
            value: number.map(|number| Value::Number { number, unit }),
            state: State::Ok,
        }
    }

    /// The kept total, read from the history first when it is missing or out of date.
    async fn total(
        &mut self,
        history: &impl Recorded,
        plugin: &str,
        sum: &Sum,
        day: (i64, i64),
    ) -> Option<f64> {
        let reads = Reads::of(plugin, sum);
        let key = (plugin.to_owned(), sum.id().to_owned());
        let kept = self.0.get(&key);
        let kept = kept.filter(|total| total.day_start == day.0);
        let recent = |total: &Total| (0..CHANGED_EVERY_S).contains(&(day.1 - total.read_at));
        if kept.is_some_and(|total| total.reads != reads && recent(total)) {
            return None;
        }
        if kept.is_none_or(|total| total.reads != reads) {
            // A failed read is not kept, so that the next sample tries again.
            let loaded = Total::load(history, reads, day).await.ok()?;
            self.0.insert(key.clone(), loaded);
        }
        self.0.get(&key)?.integral.total()
    }
}

#[cfg(test)]
mod tests;
