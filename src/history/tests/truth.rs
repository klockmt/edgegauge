//! A step is filled when, and only when, something was recorded for the time it covers. The
//! history is compared with a model that keeps every sample.

use std::collections::BTreeMap;

use crate::api::{Period, Range};
use crate::history::fakes::{Fixture, T0, USAGE};
use crate::history::{History, Sample};
use crate::query::HistoryQuery;
use crate::series::SeriesId;

const HOUR: i64 = 3_600;
const DAY: i64 = 86_400;
const HEAT: SeriesId = SeriesId::CpuTemperatureC;

/// Every sample recorded, kept as it is.
#[derive(Default)]
struct Model(BTreeMap<SeriesId, BTreeMap<i64, f64>>);

impl Model {
    fn inside(&self, id: &SeriesId, from: i64, to: i64) -> Vec<f64> {
        let samples = self.0.get(id).into_iter();
        let inside = samples.flat_map(|s| s.range(from..to));
        inside.map(|(_, value)| *value).collect()
    }
}

struct Recording {
    fixture: Fixture,
    history: History,
    model: Model,
    /// The time of the next sample.
    time: i64,
    seed: u64,
}

impl Recording {
    fn new(label: &str, start: i64) -> Recording {
        let fixture = Fixture::new(label);
        let history = fixture.open();
        Recording {
            fixture,
            history,
            model: Model::default(),
            time: start,
            seed: 0x2545_F491_4F6C_DD1D,
        }
    }

    fn roll(&mut self, choices: u64) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed % choices
    }

    /// Records samples 10 s apart. The temperature cannot be read now and then.
    async fn run(&mut self, samples: u64) {
        for _ in 0..samples {
            let mut values = vec![(USAGE, self.roll(1_000) as f64 / 10.0)];
            if self.roll(7) > 0 {
                values.push((HEAT, 30.0 + self.roll(500) as f64 / 10.0));
            }
            for (id, value) in &values {
                let samples = self.model.0.entry(id.clone()).or_default();
                samples.insert(self.time, *value);
            }
            let sample = Sample {
                unix_s: self.time,
                clock_synchronised: Some(true),
                values,
            };
            self.history.append(&sample).await.unwrap();
            self.time += 10;
        }
    }

    fn pause(&mut self, seconds: i64) {
        self.time += seconds;
    }

    /// Stops the agent and starts it again.
    async fn restart(mut self) -> Recording {
        self.history.flush().await.unwrap();
        drop(self.history);
        self.history = self.fixture.open();
        self
    }

    /// Each point is null exactly when the model has no sample in it. From `exact_from` on its
    /// figures are those of the samples in it; before, a coarser point may stand in, and they are
    /// within what was recorded in the hours around.
    async fn check(&self, range: Range, exact_from: i64) {
        let series = self.history.query(&[USAGE, HEAT], range).await.unwrap();
        let step = i64::from(range.step_s);
        for one in series {
            for point in 0..range.points as usize {
                let from = range.from_unix_s + point as i64 * step;
                let right = self.model.inside(&one.id, from, from + step);
                let label = format!("{} at {} in {range:?}", one.id, from - T0);
                assert_eq!(one.mean[point].is_some(), !right.is_empty(), "{label}");
                if right.is_empty() {
                    continue;
                }
                let found = [one.mean[point], one.min[point], one.max[point]];
                let exact = from >= exact_from;
                let around = self.model.inside(&one.id, from - HOUR, from + step + HOUR);
                figures(found, if exact { &right } else { &around }, exact, &label);
            }
        }
    }

    /// The four periods of the page, asked at the time of the newest sample.
    async fn check_periods(&self) {
        for period in Period::ALL {
            let pair = |k: &str, v: &str| (k.to_owned(), v.to_owned());
            let pairs = [
                pair("series", "cpu.usage_pct"),
                pair("period", period.name()),
            ];
            let range = HistoryQuery::parse(&pairs).unwrap().range(self.time - 10);
            self.check(range, range.from_unix_s).await;
        }
    }
}

fn figures(found: [Option<f64>; 3], samples: &[f64], exact: bool, label: &str) {
    let [mean, min, max] = found.map(|f| f.unwrap());
    let least = samples.iter().copied().fold(f64::MAX, f64::min);
    let most = samples.iter().copied().fold(f64::MIN, f64::max);
    if exact {
        let right = samples.iter().sum::<f64>() / samples.len() as f64;
        assert!((mean - right).abs() < 0.001, "{label}: {mean} {right}");
        assert!(
            (min - least).abs() < 0.001 && (max - most).abs() < 0.001,
            "{label}"
        );
    } else {
        assert!(mean >= least - 0.001 && mean <= most + 0.001, "{label}");
        assert!(min >= least - 0.001 && max <= most + 0.001, "{label}");
    }
}

fn range(from_unix_s: i64, step_s: u32, points: u32) -> Range {
    Range {
        from_unix_s,
        step_s,
        points,
    }
}

#[tokio::test]
async fn fills_nothing_before_a_first_start_in_the_middle_of_an_hour() {
    let start = T0 + 10 * HOUR + 37 * 60 + 20;
    let mut recording = Recording::new("fresh", start);
    for samples in [4, 21, 40] {
        recording.run(samples).await;
        recording.check_periods().await;
    }
    recording = recording.restart().await;
    recording.check_periods().await;
}

#[tokio::test]
async fn leaves_the_pauses_of_the_agent_empty() {
    for (label, pause) in [("7min", 420), ("3h", 3 * HOUR), ("2d", 2 * DAY)] {
        let start = T0 + 10 * HOUR + 37 * 60;
        let mut recording = Recording::new(label, start);
        recording.run(100).await;
        recording.pause(pause);
        recording = recording.restart().await;
        recording.run(100).await;
        recording.check_periods().await;
        for step in [10, 60, 420, 900, 3_600] {
            let points = ((recording.time - start) / i64::from(step) + 3).min(10_000);
            let from = recording.time + 600 - points * i64::from(step);
            let aligned = from - from.rem_euclid(i64::from(step));
            let points = points as u32;
            recording.check(range(aligned, step, points), aligned).await;
            // Off the step's own marks only what is empty is certain.
            recording
                .check(range(from + 7, step, points), i64::MAX)
                .await;
        }
    }
}

/// Ten seconds are kept for seven days: a range that starts before that and ends inside it.
#[tokio::test]
async fn stands_a_coarser_level_in_only_for_what_has_aged_out() {
    let mut recording = Recording::new("aged", T0 + 600);
    recording.run(200).await;
    recording.pause(180);
    recording.run(200).await;
    recording.pause(DAY);
    let kept_from = recording.time;
    recording.run(400).await;
    recording.pause(6 * DAY + 12 * HOUR);
    recording.run(100).await;
    let first = recording.history.raw(&USAGE, 0, kept_from).await;
    assert!(first.unwrap().is_empty(), "the first day has aged out");
    let points = (kept_from + 2 * HOUR - T0) / 10;
    recording
        .check(range(T0, 10, points as u32), kept_from)
        .await;
    recording = recording.restart().await;
    recording
        .check(range(T0, 10, points as u32), kept_from)
        .await;
}

/// Bursts of samples and pauses of all lengths over some weeks, with a restart now and then.
async fn random_recording() -> Recording {
    let mut recording = Recording::new("random", T0);
    for burst in 0..60 {
        let samples = 1 + recording.roll(90);
        recording.run(samples).await;
        let pauses = [0, 10, 40, 420, 2_400, 3 * HOUR, DAY, 2 * DAY];
        let pause = pauses[recording.roll(pauses.len() as u64) as usize];
        recording.pause(pause);
        if burst % 17 == 9 {
            recording = recording.restart().await;
        }
    }
    recording
}

#[tokio::test]
async fn agrees_with_a_model_that_keeps_every_sample() {
    let mut recording = random_recording().await;
    let span = (recording.time - T0) as u64;
    let recent = recording.time - 6 * DAY;
    for _ in 0..150 {
        let steps = [10, 30, 60, 90, 420, 900, 1_000, 3_600, 7_200];
        let step = steps[recording.roll(steps.len() as u64) as usize];
        let points = 1 + recording.roll(400) as u32;
        let from = T0 - HOUR + recording.roll(span) as i64;
        // Figures are exact for what every level still holds, at a step on the minutes' marks.
        let aligned = from - from.rem_euclid(i64::from(step));
        let marks = step % 60 == 0 || step < 60;
        let exact = if marks { recent } else { i64::MAX };
        recording.check(range(aligned, step, points), exact).await;
        // Off the step's own marks only what is empty is certain.
        recording.check(range(from, step, points), i64::MAX).await;
    }
}
