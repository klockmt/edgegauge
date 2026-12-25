use std::fs;
use std::path::Path;

use super::fakes::{Fixture, T0, USAGE, value_at};
use super::*;
use crate::testing::TempDir;

#[tokio::test]
async fn sees_every_sample_written_or_not() {
    let fixture = Fixture::new("all");
    let mut history = fixture.open();
    fixture.feed(&mut history, T0, 100).await;
    assert_eq!(fixture.raw(&history).await, expected(T0, 100));
    // Three blocks of five minutes are on disk, the last ten samples are not.
    drop(history);
    assert_eq!(fixture.raw(&fixture.open()).await, expected(T0, 90));
}

fn expected(from: i64, samples: i64) -> Vec<(i64, f64)> {
    let times = (0..samples).map(|i| from + 10 * i);
    times.map(|t| (t, value_at(t))).collect()
}

#[tokio::test]
async fn keeps_all_after_a_flush_and_a_restart() {
    let fixture = Fixture::new("flush");
    let mut history = fixture.open();
    fixture.feed(&mut history, T0, 1_000).await;
    history.flush().await.unwrap();
    drop(history);
    let mut history = fixture.open();
    fixture.feed(&mut history, T0 + 10_000, 40).await;
    assert_eq!(fixture.raw(&history).await, expected(T0, 1_040));
    let info = history.info();
    assert_eq!(info.oldest_unix_s, Some(T0));
    assert!(info.used_bytes.unwrap() > 1_000);
}

#[tokio::test]
async fn says_nothing_of_times_without_samples() {
    let fixture = Fixture::new("empty");
    let mut history = fixture.open();
    let id = SeriesId::CpuLoad1m;
    let range = Range {
        from_unix_s: T0,
        step_s: 10,
        points: 4,
    };
    let series = history.query(std::slice::from_ref(&id), range).await;
    assert_eq!(series.unwrap(), [Series::gaps(id.clone(), 4)]);
    assert_eq!(history.info().oldest_unix_s, None);
    history.flush().await.unwrap();
    assert!(history.raw(&id, 0, i64::MAX).await.unwrap().is_empty());
}

#[tokio::test]
async fn never_writes_an_unsynchronised_sample_but_shows_it() {
    let fixture = Fixture::new("unsynced");
    let mut history = fixture.open();
    for i in 0..100 {
        let sample = fixture.sample(T0 + 10 * i, None);
        history.append(&sample).await.unwrap();
    }
    history.flush().await.unwrap();
    assert_eq!(fixture.raw(&history).await, expected(T0, 100));
    assert_eq!(history.info().oldest_unix_s, None);
    assert_eq!(fixture.files(), Vec::<String>::new());
    // The first synchronised sample ends their time.
    fixture.feed(&mut history, T0 + 5_000, 1).await;
    assert_eq!(fixture.raw(&history).await, expected(T0 + 5_000, 1));
}

#[tokio::test]
async fn drops_a_time_that_already_exists_or_is_a_little_behind() {
    let fixture = Fixture::new("duplicate");
    let mut history = fixture.open();
    fixture.feed(&mut history, T0, 60).await;
    for time in [T0 + 590, T0 + 400, T0 + 290] {
        let mut sample = fixture.sample(time, Some(true));
        sample.values[0].1 = 999.0;
        let error = history.append(&sample).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
    assert_eq!(fixture.raw(&history).await, expected(T0, 60));
}

async fn constant(fixture: &Fixture, history: &mut History, from: i64, samples: i64, value: f64) {
    for i in 0..samples {
        let mut sample = fixture.sample(from + 10 * i, Some(true));
        sample.values[0].1 = value;
        history.append(&sample).await.unwrap();
    }
}

#[tokio::test]
async fn lets_the_new_figures_win_after_the_clock_went_far_back() {
    let fixture = Fixture::new("rewind");
    let mut history = fixture.open();
    fixture.feed(&mut history, T0, 360).await;
    constant(&fixture, &mut history, T0 + 1_800, 100, 500.0).await;
    for reopened in [false, true] {
        if reopened {
            history.flush().await.unwrap();
            drop(history);
            history = fixture.open();
        }
        let raw = fixture.raw(&history).await;
        assert!(raw.windows(2).all(|w| w[0].0 < w[1].0), "no time twice");
        assert_eq!(raw.len(), 360);
        assert_eq!(raw[180], (T0 + 1_800, 500.0));
        // Where the new time line does not reach, the old figures stay.
        assert_eq!(raw[280], (T0 + 2_800, value_at(T0 + 2_800)));
        let minute = fixture.mean(&history, T0 + 2_400, 60).await;
        assert_eq!(minute, Some(500.0));
        // The hour was told twice and only the later telling counts, but for the known limit of a
        // restart soon after (docs/HISTORY.md).
        let hour = fixture.mean(&history, T0, 3_600).await;
        assert!(reopened || hour == Some(500.0), "{hour:?}");
    }
}

#[tokio::test]
async fn keeps_the_history_through_a_clock_that_was_wrong_for_a_while() {
    let fixture = Fixture::new("past");
    let mut history = fixture.open();
    fixture.feed(&mut history, T0, 100).await;
    // The clock is a day behind for a while.
    let yesterday = T0 - 86_400;
    fixture.feed(&mut history, yesterday, 100).await;
    fixture.feed(&mut history, T0 + 2_000, 100).await;
    let mut all = expected(yesterday, 100);
    all.extend(expected(T0, 100));
    all.extend(expected(T0 + 2_000, 100));
    assert_eq!(fixture.raw(&history).await, all);
}

/// A value with all its digits, different at every sample.
fn seventh(i: i64) -> f64 {
    (i + 1) as f64 / 7.0
}

#[tokio::test]
async fn gives_plugin_samples_back_as_they_were_appended() {
    let mut fixture = Fixture::new("exact");
    let power: SeriesId = "plugin.phone.power".parse().unwrap();
    fixture.series = vec![power.clone(), USAGE];
    let mut history = fixture.open();
    for i in 0..40 {
        let mut sample = fixture.sample(T0 + 10 * i, Some(true));
        sample.values.iter_mut().for_each(|v| v.1 = seventh(i));
        history.append(&sample).await.unwrap();
    }
    history.flush().await.unwrap();
    drop(history);
    let history = fixture.open();
    let watts = history.raw(&power, T0, T0 + 400).await.unwrap();
    let usage = history.raw(&USAGE, T0, T0 + 400).await.unwrap();
    for (i, (watts, usage)) in (0..).zip(watts.iter().zip(usage)) {
        assert_eq!(watts.1, seventh(i), "plugin figures keep every bit");
        assert!((usage.1 - seventh(i)).abs() <= 0.0005);
    }
}

#[tokio::test]
async fn reports_a_full_disk_and_writes_later() {
    let fixture = Fixture::new("full");
    let (disk, full) = fixture.full_disk();
    let mut history = History::open_on(&fixture.settings(), disk).unwrap();
    full.set(true);
    let mut errors = Vec::new();
    for i in 0..90 {
        let sample = fixture.sample(T0 + 10 * i, Some(true));
        if let Err(error) = history.append(&sample).await {
            errors.push((i, error.kind()));
        }
    }
    let full_at = |i| (i, io::ErrorKind::StorageFull);
    // Once per block of five minutes, not at every sample.
    assert_eq!(errors, [full_at(29), full_at(59), full_at(89)]);
    assert_eq!(fixture.raw(&history).await, expected(T0, 90));
    full.set(false);
    fixture.feed(&mut history, T0 + 900, 30).await;
    drop(history);
    assert_eq!(fixture.raw(&fixture.open()).await, expected(T0, 120));
}

#[tokio::test]
async fn bounds_the_memory_while_the_disk_stays_full() {
    let fixture = Fixture::new("stays-full");
    let (disk, full) = fixture.full_disk();
    full.set(true);
    let mut history = History::open_on(&fixture.settings(), disk).unwrap();
    for i in 0..2_000 {
        let _ = history
            .append(&fixture.sample(T0 + 10 * i, Some(true)))
            .await;
    }
    let held = history.memory.pending.times.len();
    assert!(held <= 390, "{held} rows held");
}

#[tokio::test]
async fn lets_only_one_agent_have_the_directory() {
    let fixture = Fixture::new("two");
    let first = fixture.open();
    let second = History::open(&fixture.settings()).unwrap_err();
    assert_eq!(second.kind(), io::ErrorKind::ResourceBusy);
    drop(first);
    History::open(&fixture.settings()).unwrap();
}

#[tokio::test]
async fn makes_files_only_the_owner_reads() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("mode");
    let fixture = Fixture::at(dir.path().join("state"));
    let mut history = fixture.open();
    fixture.feed(&mut history, T0, 30).await;
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&fixture.dir), 0o700);
    for name in fixture.files().iter().map(String::as_str).chain(["lock"]) {
        assert_eq!(mode(&fixture.dir.join(name)), 0o600, "{name}");
    }
    drop(dir);
}

#[test]
fn can_be_awaited_from_any_thread() {
    fn send<T: Send>(_: &T) {}
    let fixture = Fixture::new("send");
    let mut history = fixture.open();
    let sample = fixture.sample(T0, Some(true));
    send(&history.append(&sample));
    send(&history.flush());
    send(&history.raw(&USAGE, 0, 1));
    let range = Range {
        from_unix_s: 0,
        step_s: 10,
        points: 1,
    };
    send(&history.query(&[], range));
}

mod crash;
mod levels;
mod limit;
mod sim;
mod truth;
