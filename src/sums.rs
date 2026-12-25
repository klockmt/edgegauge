//! The daily sums a plugin declares (`plugin_format::Sum`), computed from the history.
//!
//! Only measured time counts: a sample stands for the time until the next one, and across a gap
//! for one sample interval. So a day with holes adds up to less, never to a guess. A day without
//! any sample has no sum (`null`).

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::api::{Item, SAMPLE_INTERVAL_S, State, Unit, Value};
use crate::history::History;
use crate::plugin_format::Sum;
use crate::series::SeriesId;

/// Samples further apart than this have a gap between them: one and a half intervals.
const LONGEST_STEP_S: i64 = SAMPLE_INTERVAL_S as i64 * 3 / 2;

type Samples = [(i64, f64)];

/// The first second of the local day that `unix_s` is in.
pub fn local_day_start(unix_s: i64, zone: &TimeZone) -> Option<i64> {
    let now = Timestamp::from_second(unix_s)
        .ok()?
        .to_zoned_datetime(zone.clone());
    Some(now.start_of_day().ok()?.timestamp().as_second())
}

/// Each sample with the seconds it stands for.
fn weighted(samples: &Samples) -> impl Iterator<Item = (i64, f64, f64)> {
    samples.iter().enumerate().map(|(i, &(time, value))| {
        let step = samples.get(i + 1).map(|next| next.0 - time);
        let counted = step.filter(|s| (0..=LONGEST_STEP_S).contains(s));
        let seconds = counted.unwrap_or(i64::from(SAMPLE_INTERVAL_S));
        (time, value, seconds as f64)
    })
}

/// The integral of a power in watts, in watt-hours.
pub fn energy_wh(power: &Samples) -> Option<f64> {
    let joules: f64 = weighted(power).map(|(_, watts, s)| watts * s).sum();
    (!power.is_empty()).then_some(joules / 3600.0)
}

/// The seconds during which `item` was above `limit`, comparing the samples of the same moment.
pub fn time_above_s(item: &Samples, limit: &Samples) -> Option<f64> {
    let limit_at = |time| {
        let found = limit.binary_search_by_key(&time, |sample| sample.0).ok()?;
        Some(limit[found].1)
    };
    let both: Vec<_> = weighted(item)
        .filter_map(|(time, value, s)| Some((value > limit_at(time)?, s)))
        .collect();
    let above = both
        .iter()
        .filter(|(above, _)| *above)
        .map(|(_, s)| s)
        .sum();
    (!both.is_empty()).then_some(above)
}

/// Reads the series a sum names and adds them up.
async fn total(history: &History, plugin: &str, sum: &Sum, day: (i64, i64)) -> Option<f64> {
    let samples = async |item: &String| {
        let id = SeriesId::Plugin {
            plugin: plugin.to_owned(),
            item: item.clone(),
        };
        history.raw(&id, day.0, day.1).await.ok()
    };
    match sum {
        Sum::DailyEnergy { power, .. } => energy_wh(&samples(power).await?),
        Sum::DailyTimeAbove { item, limit, .. } => {
            time_above_s(&samples(item).await?, &samples(limit).await?)
        }
    }
}

/// One sum as an item of its plugin. `day` is `[start of the local day, now)`; it is `None` while
/// the clock is not synchronised, and then the value is `null`.
pub async fn item(
    history: Option<&History>,
    plugin: &str,
    sum: &Sum,
    day: Option<(i64, i64)>,
) -> Item {
    let number = match (history, day) {
        (Some(history), Some(day)) => total(history, plugin, sum, day).await,
        _ => None,
    };
    let unit = match sum {
        Sum::DailyEnergy { .. } => Unit::Wh,
        Sum::DailyTimeAbove { .. } => Unit::S,
    };
    Item {
        id: sum.id().to_owned(),
        label: sum.label().clone(),
        value: number.map(|number| Value::Number { number, unit }),
        state: State::Ok,
    }
}

#[cfg(test)]
mod tests {
    use jiff::tz;

    use super::*;
    use crate::api::Localized;
    use crate::config::Config;

    /// 2026-12-24 12:00:00 UTC.
    const NOON_UTC: i64 = 1_798_113_600;

    #[test]
    fn starts_the_day_at_local_midnight() {
        let zone = TimeZone::fixed(tz::offset(-3));
        assert_eq!(local_day_start(NOON_UTC, &zone), Some(NOON_UTC - 9 * 3600));
        assert_eq!(
            local_day_start(NOON_UTC, &TimeZone::UTC),
            Some(NOON_UTC - 12 * 3600)
        );
    }

    #[test]
    fn adds_up_power_into_watt_hours() {
        let hour: Vec<_> = (0..360).map(|i| (i * 10, 2.0)).collect();
        assert_eq!(energy_wh(&hour), Some(2.0));
        assert_eq!(energy_wh(&[]), None);
    }

    #[test]
    fn counts_only_the_measured_time() {
        // Three samples: a jittery step, then a gap of an hour.
        let samples = [(0, 360.0), (11, 360.0), (3611, 360.0)];
        assert_eq!(
            energy_wh(&samples),
            Some((11.0 + 10.0 + 10.0) * 360.0 / 3600.0)
        );
    }

    #[test]
    fn times_an_item_above_its_limit() {
        let charge = [(0, 79.0), (10, 81.0), (20, 82.0), (30, 80.0), (40, 90.0)];
        let limit = [(0, 80.0), (10, 80.0), (20, 80.0), (30, 80.0)];
        // Equal is not above, and a moment without a limit is not counted.
        assert_eq!(time_above_s(&charge, &limit), Some(20.0));
        assert_eq!(time_above_s(&charge[..1], &limit), Some(0.0));
        assert_eq!(time_above_s(&charge, &[]), None);
    }

    #[tokio::test]
    async fn makes_a_null_item_without_history_or_clock() {
        let label = Localized {
            en: "Energy".to_owned(),
            pt_br: "Energia".to_owned(),
        };
        let sum = Sum::DailyEnergy {
            id: "energy".to_owned(),
            label: label.clone(),
            power: "power".to_owned(),
        };
        let history = History::open(&Config::default().history).unwrap();
        for (history, day) in [
            (None, Some((0, 10))),
            (Some(&history), None),
            (Some(&history), Some((0, 10))),
        ] {
            let made = item(history, "phone", &sum, day).await;
            assert_eq!((made.id.as_str(), made.value), ("energy", None));
            assert_eq!(made.label, label);
        }
    }
}
