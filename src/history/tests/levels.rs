//! The levels: ageing, falling back to a coarser one, gaps and the file format kept.

use std::fs;

use crate::api::Range;
use crate::history::History;
use crate::history::fakes::{Fixture, T0, USAGE, value_at};

const DAY: i64 = 86_400;

fn range(from_unix_s: i64, step_s: u32, points: u32) -> Range {
    Range {
        from_unix_s,
        step_s,
        points,
    }
}

async fn column(history: &History, range: Range) -> [Vec<Option<f64>>; 3] {
    let mut series = history.query(&[USAGE], range).await.unwrap();
    let one = series.remove(0);
    [one.mean, one.min, one.max]
}

/// Mean, minimum and maximum of the samples of `[from, from + seconds)`.
fn right(from: i64, seconds: i64) -> [f64; 3] {
    let values: Vec<f64> = (from..from + seconds).step_by(10).map(value_at).collect();
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let least = values.iter().copied().fold(f64::MAX, f64::min);
    let most = values.iter().copied().fold(f64::MIN, f64::max);
    [mean, least, most]
}

fn close(found: &[Vec<Option<f64>>; 3], point: usize, right: [f64; 3]) {
    for (column, value) in found.iter().zip(right) {
        let got = column[point].unwrap_or(f64::NAN);
        assert!((got - value).abs() < 0.001, "point {point}: {got} {value}");
    }
}

#[tokio::test]
async fn keeps_mean_minimum_and_maximum_at_every_level() {
    let fixture = Fixture::new("levels");
    let mut history = fixture.open();
    fixture.feed(&mut history, T0, 8 * 360 + 5).await;
    for (step_s, points) in [(10, 30), (60, 480), (900, 32), (3_600, 8), (7_200, 4)] {
        let found = column(&history, range(T0, step_s, points)).await;
        for point in 0..points as usize {
            let from = T0 + point as i64 * i64::from(step_s);
            close(&found, point, right(from, i64::from(step_s)));
        }
    }
}

#[tokio::test]
async fn weighs_a_mean_of_means_by_the_samples_it_has() {
    let fixture = Fixture::new("weights");
    let mut history = fixture.open();
    // A full minute of one value, then a single sample of another.
    for (time, value) in (0..6).map(|i| (T0 + 10 * i, 1.0)).chain([(T0 + 60, 8.0)]) {
        let mut sample = fixture.sample(time, Some(true));
        sample.values[0].1 = value;
        history.append(&sample).await.unwrap();
    }
    for reopened in [false, true] {
        if reopened {
            history.flush().await.unwrap();
            drop(history);
            history = fixture.open();
        }
        let found = column(&history, range(T0, 120, 1)).await;
        assert_eq!(found[0], [Some(2.0)]);
        assert_eq!((found[1][0], found[2][0]), (Some(1.0), Some(8.0)));
    }
}

#[tokio::test]
async fn falls_back_to_a_coarser_level_for_what_is_too_old_for_the_finer() {
    let fixture = Fixture::new("fallback");
    let mut history = fixture.open();
    fixture.feed(&mut history, T0, 360 * 26).await;
    fixture.feed(&mut history, T0 + 40 * DAY, 360).await;
    history.flush().await.unwrap();
    // Ten seconds and one minute have aged out; a quarter of an hour is still there.
    assert!(history.raw(&USAGE, T0, T0 + DAY).await.unwrap().is_empty());
    let found = column(&history, range(T0, 60, 15)).await;
    for point in 0..15 {
        close(&found, point, right(T0, 900));
    }
    // Asked for both times at once, each comes from the level that has it.
    let points = (40 * DAY + 3_600) / 3_600;
    let found = column(&history, range(T0, 3_600, points as u32)).await;
    close(&found, 0, right(T0, 3_600));
    close(&found, points as usize - 1, right(T0 + 40 * DAY, 3_600));
    assert_eq!(found[0][100], None);
}

#[tokio::test]
async fn keeps_the_hours_beyond_a_year() {
    let fixture = Fixture::new("year");
    let mut history = fixture.open();
    fixture.feed(&mut history, T0, 360 * 2).await;
    fixture.feed(&mut history, T0 + 400 * DAY, 360).await;
    history.flush().await.unwrap();
    let found = column(&history, range(T0, 60, 120)).await;
    close(&found, 0, right(T0, 3_600));
    close(&found, 119, right(T0 + 3_600, 3_600));
}

#[tokio::test]
async fn answers_the_same_series_asked_twice_and_partial_hours() {
    let fixture = Fixture::new("twice");
    let mut history = fixture.open();
    fixture.feed(&mut history, T0, 90).await;
    let ids = [USAGE, USAGE];
    let series = history.query(&ids, range(T0, 3_600, 2)).await.unwrap();
    assert_eq!(series[0], series[1]);
    assert_eq!(series[0].mean[1], None);
    let mean = series[0].mean[0].unwrap();
    assert!((mean - right(T0, 900)[0]).abs() < 0.001);
}

/// One file of version 1 as first written: a level 0 file with two series and three samples.
const VERSION_1: &str = include_str!("version1.hex");

#[tokio::test]
async fn reads_a_version_1_file() {
    let fixture = Fixture::new("version1");
    let hex: String = VERSION_1.split_whitespace().collect();
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    fs::write(fixture.dir.join("s0000000001-l0.egh"), bytes).unwrap();
    let history = fixture.open();
    let usage = history.raw(&USAGE, 0, i64::MAX).await.unwrap();
    assert_eq!(usage, [(T0, 1.5), (T0 + 10, 2.25), (T0 + 20, 100.0)]);
    let power = "plugin.phone.power".parse().unwrap();
    let power = history.raw(&power, 0, i64::MAX).await.unwrap();
    assert_eq!(power, [(T0, 1.0 / 3.0), (T0 + 20, 3.875)]);
}
