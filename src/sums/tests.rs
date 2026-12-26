use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use jiff::tz;

use super::*;
use crate::api::Localized;

/// 2026-12-24 12:00:00 UTC.
const NOON_UTC: i64 = 1_798_113_600;
const MIDNIGHT_UTC: i64 = NOON_UTC - 12 * 3600;

/// Keeps what a history would: every sample of a synchronised clock.
#[derive(Default)]
struct FakeHistory {
    recorded: Vec<Sample>,
    /// Whether `raw` sorts by time or keeps the order of recording: both read as "oldest first".
    sorted: bool,
    broken: bool,
    reads: AtomicUsize,
}

impl FakeHistory {
    fn append(&mut self, sample: &Sample) {
        if sample.clock_synchronised == Some(true) {
            self.recorded.push(sample.clone());
        }
    }

    fn samples(&self, id: &SeriesId, from: i64, to: i64) -> Vec<(i64, f64)> {
        let inside = self
            .recorded
            .iter()
            .filter(|s| (from..to).contains(&s.unix_s));
        let mut found: Vec<(i64, f64)> = inside
            .flat_map(|s| {
                s.values
                    .iter()
                    .filter(|(i, _)| i == id)
                    .map(|v| (s.unix_s, v.1))
            })
            .collect();
        if self.sorted {
            found.sort_by_key(|sample| sample.0);
        }
        found
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::Relaxed)
    }
}

impl Recorded for FakeHistory {
    async fn raw(&self, id: &SeriesId, from: i64, to: i64) -> io::Result<Vec<(i64, f64)>> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        if self.broken {
            return Err(io::Error::other("broken"));
        }
        Ok(self.samples(id, from, to))
    }
}

fn label() -> Localized {
    Localized {
        en: "A sum".to_owned(),
        pt_br: "Uma soma".to_owned(),
    }
}

fn energy(power: &str) -> Sum {
    Sum::DailyEnergy {
        id: "energy".to_owned(),
        label: label(),
        power: power.to_owned(),
    }
}

fn above() -> Sum {
    Sum::DailyTimeAbove {
        id: "above".to_owned(),
        label: label(),
        item: "charge".to_owned(),
        limit: "limit".to_owned(),
        only_while: None,
    }
}

/// As `above`, counting only while the plugin says it is charging.
fn above_while_charging() -> Sum {
    Sum::DailyTimeAbove {
        id: "above_charging".to_owned(),
        label: label(),
        item: "charge".to_owned(),
        limit: "limit".to_owned(),
        only_while: Some("charging".to_owned()),
    }
}

/// A synchronised sample of the plugin `p`, `after` seconds past midnight.
fn sample(after: i64, items: &[(&str, f64)]) -> Sample {
    let series = |&(item, value): &(&str, f64)| {
        let id = SeriesId::Plugin {
            plugin: "p".to_owned(),
            item: item.to_owned(),
        };
        (id, value)
    };
    Sample {
        unix_s: MIDNIGHT_UTC + after,
        clock_synchronised: Some(true),
        values: items.iter().map(series).collect(),
    }
}

/// What the agent does with one sample, then what it shows for `sum`.
async fn step(
    totals: &mut Totals,
    history: &mut FakeHistory,
    sample: &Sample,
    sum: &Sum,
) -> Option<f64> {
    history.append(sample);
    totals.follow(sample, true);
    number(totals, history, sum, sample.unix_s).await
}

async fn number(totals: &mut Totals, history: &FakeHistory, sum: &Sum, now: i64) -> Option<f64> {
    let start = local_day_start(now, &TimeZone::UTC).unwrap();
    let day = Some((start, now + 1));
    match totals.item(Some(history), "p", sum, day).await.value {
        Some(Value::Number { number, .. }) => Some(number),
        _ => None,
    }
}

/// The sum of samples that are already in the history, as after a restart.
async fn of_day(samples: &[Sample], sum: &Sum) -> Option<f64> {
    let mut history = FakeHistory::default();
    samples.iter().for_each(|sample| history.append(sample));
    let now = samples.last().map_or(MIDNIGHT_UTC, |s| s.unix_s);
    number(&mut Totals::default(), &history, sum, now).await
}

#[test]
fn starts_the_day_at_local_midnight() {
    let zone = TimeZone::fixed(tz::offset(-3));
    assert_eq!(local_day_start(NOON_UTC, &zone), Some(NOON_UTC - 9 * 3600));
    assert_eq!(
        local_day_start(NOON_UTC, &TimeZone::UTC),
        Some(MIDNIGHT_UTC)
    );
}

#[tokio::test]
async fn adds_up_power_into_watt_hours() {
    let hour: Vec<_> = (0..360).map(|i| sample(i * 10, &[("w", 2.0)])).collect();
    assert_eq!(of_day(&hour, &energy("w")).await, Some(2.0));
    assert_eq!(of_day(&[], &energy("w")).await, None);
}

#[tokio::test]
async fn counts_only_the_measured_time() {
    // Three samples: a jittery step, then a gap of an hour.
    let samples = [0, 11, 3611].map(|t| sample(t, &[("w", 360.0)]));
    let wanted = (11.0 + 10.0 + 10.0) * 360.0 / 3600.0;
    assert_eq!(of_day(&samples, &energy("w")).await, Some(wanted));
}

#[tokio::test]
async fn times_an_item_above_its_limit() {
    let at = |t, charge| sample(t, &[("charge", charge), ("limit", 80.0)]);
    let mut samples = vec![at(0, 79.0), at(10, 81.0), at(20, 82.0), at(30, 80.0)];
    samples.push(sample(40, &[("charge", 90.0)]));
    // Equal is not above, and a moment without a limit is not counted.
    assert_eq!(of_day(&samples, &above()).await, Some(20.0));
    assert_eq!(of_day(&samples[..1], &above()).await, Some(0.0));
    assert_eq!(of_day(&samples[4..], &above()).await, None);
}

/// A charge above its limit at `t`; `charging` is 0, 1 or unread.
fn charge_at(t: i64, charging: Option<f64>) -> Sample {
    let mut items = vec![("charge", 82.0), ("limit", 80.0)];
    items.extend(charging.map(|flag| ("charging", flag)));
    sample(t, &items)
}

#[tokio::test]
async fn counts_only_the_moments_at_which_the_while_item_is_true() {
    let flags = [Some(0.0), Some(1.0), Some(1.0), None, Some(0.0), Some(1.0)];
    let samples: Vec<_> = (0..)
        .zip(flags)
        .map(|(i, f)| charge_at(i * 10, f))
        .collect();
    let sum = above_while_charging();
    assert_eq!(of_day(&samples, &sum).await, Some(30.0));
    // Known not to charge is zero seconds; never known is no figure at all.
    assert_eq!(of_day(&samples[..1], &sum).await, Some(0.0));
    assert_eq!(of_day(&samples[3..4], &sum).await, None);
    // The same moments without `while` count every one of them.
    assert_eq!(of_day(&samples, &above()).await, Some(60.0));
}

#[tokio::test]
async fn follows_the_while_item_as_it_changes_and_reads_the_day_once() {
    let mut history = FakeHistory::default();
    let mut totals = Totals::default();
    let sum = above_while_charging();
    let steps = [
        (Some(1.0), 10.0),
        (Some(1.0), 20.0),
        (Some(0.0), 20.0),
        (None, 20.0),
        (Some(1.0), 30.0),
    ];
    for (i, (flag, wanted)) in (0..).zip(steps) {
        let next = charge_at(i * 10, flag);
        let total = step(&mut totals, &mut history, &next, &sum).await;
        assert_eq!(total, Some(wanted), "sample {i}");
    }
    // One read for each of the three series the sum compares.
    assert_eq!(history.reads(), 3);
}

#[tokio::test]
async fn makes_a_null_item_without_history_or_clock() {
    let history = FakeHistory::default();
    let day = Some((0, 10));
    for (history, day) in [(None, day), (Some(&history), None), (Some(&history), day)] {
        let made = Totals::default()
            .item(history, "p", &energy("w"), day)
            .await;
        assert_eq!((made.id.as_str(), made.value), ("energy", None));
        assert_eq!(made.label, label());
    }
}

#[tokio::test]
async fn reads_the_history_once_while_the_samples_move_forward() {
    let mut history = FakeHistory::default();
    let mut totals = Totals::default();
    for i in 0..100 {
        let next = sample(i * 10, &[("w", 36.0)]);
        let total = step(&mut totals, &mut history, &next, &energy("w")).await;
        assert_eq!(total, Some((i + 1) as f64 / 10.0), "sample {i}");
    }
    assert_eq!(history.reads(), 1);
}

#[tokio::test]
async fn reads_again_on_a_new_day_or_a_new_declaration() {
    let mut history = FakeHistory::default();
    let mut totals = Totals::default();
    let both = |t| sample(t, &[("w", 360.0), ("v", 720.0)]);
    step(&mut totals, &mut history, &both(86_080), &energy("w")).await;
    let changed = step(&mut totals, &mut history, &both(86_390), &energy("v")).await;
    assert_eq!((changed, history.reads()), (Some(4.0), 2));
    let next_day = step(&mut totals, &mut history, &both(86_400), &energy("v")).await;
    assert_eq!((next_day, history.reads()), (Some(2.0), 3));
}

/// A report that names another item at every sample must not have the day read each time.
#[tokio::test]
async fn reads_a_changing_declaration_only_so_often() {
    let mut history = FakeHistory::default();
    let mut totals = Totals::default();
    for turn in 0..30 {
        let sum = energy(["power", "other"][turn % 2]);
        let sample = sample(turn as i64 * 10, &[("power", 1.0), ("other", 1.0)]);
        history.append(&sample);
        totals.follow(&sample, true);
        number(&mut totals, &history, &sum, sample.unix_s + 1).await;
    }
    assert_eq!(history.reads(), 1);
    let later = MIDNIGHT_UTC + CHANGED_EVERY_S + 1;
    assert!(
        number(&mut totals, &history, &energy("other"), later)
            .await
            .is_some()
    );
}

#[tokio::test]
async fn reads_again_while_the_clock_is_behind_what_was_recorded() {
    let mut history = FakeHistory::default();
    let mut totals = Totals::default();
    let at = |t| sample(t, &[("w", 360.0)]);
    for t in [100, 110, 120] {
        step(&mut totals, &mut history, &at(t), &energy("w")).await;
    }
    // Set back: what was recorded later than now is left out until its time comes again.
    let back = step(&mut totals, &mut history, &at(55), &energy("w")).await;
    assert_eq!(back, Some(1.0));
    let caught_up = step(&mut totals, &mut history, &at(115), &energy("w")).await;
    assert_eq!(
        caught_up,
        recomputed(&history, &energy("w"), at(115).unix_s)
    );
    let reads = history.reads();
    step(&mut totals, &mut history, &at(130), &energy("w")).await;
    step(&mut totals, &mut history, &at(140), &energy("w")).await;
    assert_eq!(history.reads(), reads + 1, "read once more, then followed");
}

#[tokio::test]
async fn reads_again_after_a_sample_that_was_not_recorded_or_a_failed_read() {
    let mut history = FakeHistory::default();
    let mut totals = Totals::default();
    let at = |t| sample(t, &[("w", 360.0)]);
    step(&mut totals, &mut history, &at(0), &energy("w")).await;
    totals.follow(&at(10), false);
    history.broken = true;
    assert_eq!(
        step(&mut totals, &mut history, &at(20), &energy("w")).await,
        None
    );
    history.broken = false;
    let total = step(&mut totals, &mut history, &at(30), &energy("w")).await;
    assert_eq!(total, recomputed(&history, &energy("w"), at(30).unix_s));
}

/// The sum worked out again from the whole day: what a running total must always equal.
fn recomputed(history: &FakeHistory, sum: &Sum, now: i64) -> Option<f64> {
    let start = local_day_start(now, &TimeZone::UTC).unwrap();
    let day = |item: &str| {
        let id = sample(0, &[(item, 0.0)]).values[0].0.clone();
        history.samples(&id, start, now + 1)
    };
    let by_time = |item: &str| day(item).into_iter().collect::<BTreeMap<_, _>>();
    let (values, limits, flags) = match sum {
        Sum::DailyEnergy { power, .. } => (day(power), None, None),
        Sum::DailyTimeAbove {
            item,
            limit,
            only_while,
            ..
        } => {
            let flags = only_while.as_ref().map(|flag| by_time(flag));
            (day(item), Some(by_time(limit)), flags)
        }
    };
    let mut total = None;
    for (i, &(time, value)) in values.iter().enumerate() {
        let step = values.get(i + 1).map(|next| next.0 - time);
        let held = step.filter(|s| (0..=15).contains(s)).unwrap_or(10) as f64;
        let rate = match &limits {
            None => Some(value),
            Some(limits) => limits
                .get(&time)
                .map(|&limit| if value > limit { 1.0 } else { 0.0 }),
        };
        let rate = match &flags {
            None => rate,
            Some(flags) => flags
                .get(&time)
                .and_then(|&flag| rate.map(|r| if flag == 1.0 { r } else { 0.0 })),
        };
        total = rate.map(|r| total.unwrap_or(0.0) + r * held).or(total);
    }
    match sum {
        Sum::DailyEnergy { .. } => total.map(|joules| joules / 3600.0),
        Sum::DailyTimeAbove { .. } => total,
    }
}

/// The same seed gives the same day.
struct Dice {
    state: u64,
    charging: bool,
    /// While set, the charging item cannot be read at all.
    mute: bool,
}

impl Dice {
    fn below(&mut self, limit: u64) -> i64 {
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((self.state >> 33) % limit) as i64
    }

    fn one_in(&mut self, chances: u64) -> bool {
        self.below(chances) == 0
    }

    /// The time from one sample to the next: mostly the interval, sometimes a gap or a jump.
    fn step(&mut self) -> i64 {
        match self.below(400) {
            0 => -self.below(600),
            1 => self.below(7_200),
            2..=10 => 15 + self.below(300),
            _ => 9 + self.below(3),
        }
    }

    fn sample(&mut self, after: i64) -> Sample {
        let mut items = Vec::new();
        if !self.one_in(10) {
            items.push(("w", self.below(2_000) as f64 / 100.0 - 5.0));
        }
        if !self.one_in(20) {
            items.push(("charge", 70.0 + self.below(20) as f64));
        }
        if !self.one_in(20) {
            items.push(("limit", 80.0));
        }
        // Charging holds for a while, then turns; now and then it is unread for a long stretch.
        self.charging ^= self.one_in(30);
        self.mute ^= self.one_in(if self.mute { 60 } else { 150 });
        if !self.mute && !self.one_in(20) {
            items.push(("charging", f64::from(u8::from(self.charging))));
        }
        let mut made = sample(after, &items);
        if self.one_in(40) {
            made.clock_synchronised = Some(false);
        }
        made
    }
}

/// Runs a random day, over a midnight, with restarts and samples that fail to be recorded.
async fn random_day(seed: u64, sorted: bool) {
    let mut dice = Dice {
        state: seed,
        charging: false,
        mute: seed.is_multiple_of(2),
    };
    let mut history = FakeHistory {
        sorted,
        ..FakeHistory::default()
    };
    let mut totals = Totals::default();
    let mut after = 86_400 - 3600;
    for i in 0..600 {
        after += dice.step();
        let next = dice.sample(after);
        if dice.one_in(200) {
            totals = Totals::default();
        }
        let recorded = !dice.one_in(200);
        if recorded {
            history.append(&next);
        }
        totals.follow(&next, recorded);
        for sum in [energy("w"), above(), above_while_charging()] {
            if next.clock_synchronised == Some(true) {
                let running = number(&mut totals, &history, &sum, next.unix_s).await;
                let wanted = recomputed(&history, &sum, next.unix_s);
                assert_eq!(running, wanted, "seed {seed}, sample {i}, {}", sum.id());
            }
        }
    }
}

#[tokio::test]
async fn equals_a_full_recomputation_over_random_days() {
    for seed in 1..=4 {
        random_day(seed, true).await;
        random_day(seed, false).await;
    }
}
