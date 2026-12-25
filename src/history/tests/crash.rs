//! Power cuts and damaged bytes.

use std::fs;

use crate::history::History;
use crate::history::fakes::{Fixture, Journal, T0, USAGE, value_at};
use crate::series::SeriesId;

const BLOCK: usize = 30;

fn expected(samples: usize) -> Vec<(i64, f64)> {
    let times = (0..samples).map(|i| T0 + 10 * i as i64);
    times.map(|t| (t, value_at(t))).collect()
}

fn series() -> Vec<SeriesId> {
    vec![USAGE, "plugin.phone.power".parse().unwrap()]
}

/// Every append made while `samples` were recorded.
async fn journal(samples: i64) -> Journal {
    let mut fixture = Fixture::new("journal");
    fixture.series = series();
    let (disk, journal) = fixture.recording_disk();
    let mut history = History::open_on(&fixture.settings(), disk).unwrap();
    fixture.feed(&mut history, T0, samples).await;
    journal
}

/// The directory as a power cut leaves it after `bytes` bytes of the appends, and the samples
/// whose blocks had been written whole. `zeros` were added to the torn file.
fn cut(journal: &Journal, bytes: usize, zeros: usize) -> (Fixture, usize) {
    let mut fixture = Fixture::new("cut");
    fixture.series = series();
    let (mut left, mut whole) = (bytes, 0);
    for (name, data) in journal.lock().unwrap().iter() {
        let written = left.min(data.len());
        let path = fixture.dir.join(name);
        let mut file = fs::read(&path).unwrap_or_default();
        file.extend_from_slice(&data[..written]);
        left -= written;
        if written < data.len() {
            file.extend(std::iter::repeat_n(0, zeros));
            fs::write(&path, file).unwrap();
            break;
        }
        fs::write(&path, file).unwrap();
        whole += if name.ends_with("-l0.egh") { BLOCK } else { 0 };
    }
    (fixture, whole)
}

/// After a cut: every whole block is there, nothing wrong is, and recording goes on.
async fn survives(journal: &Journal, bytes: usize, zeros: usize) {
    let (fixture, whole) = cut(journal, bytes, zeros);
    let mut history = fixture.open();
    let raw = fixture.raw(&history).await;
    assert_eq!(raw, expected(whole), "cut at byte {bytes}");
    fixture.feed(&mut history, T0 + 90_000, 30).await;
    drop(history);
    let after = fixture.raw(&fixture.open()).await;
    assert_eq!(after.len(), whole + 30, "cut at byte {bytes}");
    assert_eq!(after[..whole], expected(whole)[..]);
}

fn total(journal: &Journal) -> usize {
    journal.lock().unwrap().iter().map(|(_, b)| b.len()).sum()
}

#[tokio::test]
async fn loses_at_most_the_last_block_at_any_byte_of_a_power_cut() {
    let journal = journal(120).await;
    for bytes in 0..=total(&journal) {
        survives(&journal, bytes, 0).await;
    }
}

#[tokio::test]
async fn survives_a_cut_that_leaves_zeros_behind() {
    let journal = journal(120).await;
    for bytes in (0..total(&journal)).step_by(17) {
        survives(&journal, bytes, 512).await;
    }
}

/// The means of every point of a level over the first seven hours.
async fn means(fixture: &Fixture, history: &History, step_s: u32) -> Vec<Option<f64>> {
    let range = crate::api::Range {
        from_unix_s: T0,
        step_s,
        points: 25_200 / step_s,
    };
    let series = history.query(&fixture.series[..1], range).await.unwrap();
    series[0].mean.clone()
}

/// The mean the first `whole` samples give one point of `step_s` seconds.
fn right_mean(whole: usize, step_s: u32, point: usize) -> Option<f64> {
    let samples = step_s as usize / 10;
    let from = (point * samples).min(whole);
    let inside = &expected(whole)[from..(from + samples).min(whole)];
    let sum: f64 = inside.iter().map(|s| s.1).sum();
    (!inside.is_empty()).then(|| sum / inside.len() as f64)
}

fn close(found: Option<f64>, right: Option<f64>) -> bool {
    match (found, right) {
        (Some(a), Some(b)) => (a - b).abs() < 0.001,
        (a, b) => a == b,
    }
}

/// The byte at which each append ends.
fn ends(journal: &Journal) -> Vec<usize> {
    let mut end = 0;
    let journal = journal.lock().unwrap();
    let each = journal.iter().map(|(_, bytes)| {
        end += bytes.len();
        end
    });
    each.collect()
}

#[tokio::test]
async fn rebuilds_the_coarser_points_after_a_cut() {
    let journal = journal(2_520).await;
    // Around the end of every append, where one level is written and the next is not.
    for end in ends(&journal) {
        let (fixture, whole) = cut(&journal, end - 1, 0);
        let history = fixture.open();
        for step_s in [60, 900, 3_600] {
            let found = means(&fixture, &history, step_s).await;
            for (point, mean) in found.into_iter().enumerate() {
                let right = right_mean(whole, step_s, point);
                let label = format!("cut {end}, step {step_s}, point {point}");
                assert!(close(mean, right), "{label}: {mean:?} {right:?}");
            }
        }
    }
}

/// Every sample given is one that was recorded, and every minute given has its right mean.
async fn gives_nothing_wrong(fixture: &Fixture, whole: usize, label: &str) -> usize {
    let history = fixture.open();
    let raw = fixture.raw(&history).await;
    let right = expected(whole);
    assert!(raw.iter().all(|s| right.contains(s)), "{label}");
    // Before the oldest sample left, a coarser level answers.
    let oldest = raw.first().map_or(i64::MAX, |s| s.0);
    let minutes = means(fixture, &history, 60).await.into_iter().enumerate();
    for (point, mean) in minutes.filter(|(p, _)| T0 + 60 * *p as i64 >= oldest) {
        if mean.is_some() {
            assert!(close(mean, right_mean(whole, 60, point)), "{label}");
        }
    }
    raw.len()
}

#[tokio::test]
async fn never_gives_a_wrong_figure_for_a_flipped_byte() {
    let journal = journal(360).await;
    let (fixture, whole) = cut(&journal, total(&journal), 0);
    for name in fixture.files() {
        let path = fixture.dir.join(&name);
        let good = fs::read(&path).unwrap();
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] ^= 1 << (at % 8);
            fs::write(&path, &bad).unwrap();
            let label = format!("{name} byte {at}");
            let left = gives_nothing_wrong(&fixture, whole, &label).await;
            // A level 0 file whose header is hit is given up; else at most one block.
            let given_up = at < 8 && name.ends_with("-l0.egh");
            assert!(given_up || left >= whole - BLOCK, "{label}: {left}");
        }
        fs::write(&path, &good).unwrap();
    }
}
