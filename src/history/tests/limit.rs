//! The limit, and files of a later version.

use std::fs::{self, File};
use std::io;
use std::time::{Duration, UNIX_EPOCH};

use crate::history::fakes::{Fixture, T0, USAGE, value_at};
use crate::history::{History, segment};
use crate::series::SeriesId;

fn wide(label: &str) -> Fixture {
    let mut fixture = Fixture::new(label);
    fixture.series = (0..60).map(SeriesId::CoreUsagePct).collect();
    fixture.series.push(USAGE);
    fixture
}

fn size(fixture: &Fixture) -> u64 {
    let entries = fs::read_dir(&fixture.dir).unwrap();
    entries.map(|e| e.unwrap().metadata().unwrap().len()).sum()
}

async fn hours(fixture: &Fixture, history: &mut History, from_hour: i64, hours: i64) {
    for hour in from_hour..from_hour + hours {
        fixture.feed(history, T0 + hour * 3_600, 360).await;
        assert!(size(fixture) <= fixture.limit.get(), "hour {hour}");
    }
}

#[tokio::test]
async fn stays_within_the_limit_by_removing_the_oldest() {
    let fixture = wide("limit");
    fixture.limit.set(300_000);
    let mut history = fixture.open();
    hours(&fixture, &mut history, 0, 48).await;
    let info = history.info();
    assert_eq!(info.used_bytes, Some(size(&fixture)));
    assert!(info.oldest_unix_s.unwrap() > T0, "the first hours are gone");
    let last_hour = history.raw(&USAGE, T0 + 47 * 3_600, i64::MAX).await;
    assert_eq!(last_hour.unwrap().len(), 360);
}

#[tokio::test]
async fn applies_a_lower_limit_at_the_next_open() {
    let fixture = wide("lowered");
    fixture.limit.set(4_000_000);
    let mut history = fixture.open();
    hours(&fixture, &mut history, 0, 24).await;
    let before = size(&fixture);
    drop(history);
    fixture.limit.set(before / 3);
    let history = fixture.open();
    assert!(size(&fixture) <= before / 3);
    let newest = fixture.raw(&history).await.pop().unwrap();
    let last = T0 + 24 * 3_600 - 10;
    // The last samples were not flushed.
    assert!(newest.0 > last - 300 && newest.1 == value_at(newest.0));
}

/// A file of version 2 that was last written at `changed`.
fn newer_file(fixture: &Fixture, length: usize, changed: i64) -> (std::path::PathBuf, Vec<u8>) {
    let mut bytes = segment::file_header(0).to_vec();
    bytes[4] = 2;
    bytes.resize(length, 0xAB);
    let path = fixture.dir.join("s0000000001-l0.egh");
    fs::write(&path, &bytes).unwrap();
    let when = UNIX_EPOCH + Duration::from_secs(changed as u64);
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(when)
        .unwrap();
    (path, bytes)
}

#[tokio::test]
async fn leaves_a_file_of_a_later_version_alone_and_counts_it() {
    let fixture = Fixture::new("newer");
    let (path, bytes) = newer_file(&fixture, 4_000, T0);
    let mut history = fixture.open();
    fixture.feed(&mut history, T0, 60).await;
    history.flush().await.unwrap();
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(history.info().used_bytes, Some(size(&fixture)));
    assert_eq!(fixture.files()[1], "s0000000002-l0.egh");
    assert_eq!(fixture.raw(&history).await.len(), 60);
}

#[tokio::test]
async fn removes_a_later_versions_file_only_when_it_holds_the_oldest_data() {
    for (changed, stays) in [(T0 - 1_000, false), (T0 + 1_000_000, true)] {
        let fixture = wide("newer-limit");
        let (path, _) = newer_file(&fixture, 100_000, changed);
        fixture.limit.set(300_000);
        let mut history = fixture.open();
        hours(&fixture, &mut history, 0, 24).await;
        assert_eq!(path.exists(), stays, "written at {changed}");
    }
}

#[tokio::test]
async fn removes_even_the_only_later_file_when_it_alone_is_over_the_limit() {
    let fixture = Fixture::new("newer-huge");
    let (path, _) = newer_file(&fixture, 2_000_000, T0 + 1_000_000);
    fixture.limit.set(1_000_000);
    fixture.open();
    assert!(!path.exists());
}

#[tokio::test]
async fn never_touches_a_file_that_is_not_the_historys() {
    let fixture = Fixture::new("foreign");
    let other = fixture.dir.join("notes.txt");
    fs::write(&other, vec![b'x'; 2_000_000]).unwrap();
    fixture.limit.set(1_000_000);
    let mut history = fixture.open();
    let mut failed = Vec::new();
    for i in 0..30 {
        let sample = fixture.sample(T0 + 10 * i, Some(true));
        failed.extend(history.append(&sample).await.err().map(|e| e.kind()));
    }
    assert_eq!(failed, [io::ErrorKind::StorageFull]);
    assert_eq!(fs::metadata(other).unwrap().len(), 2_000_000);
    assert_eq!(fixture.files(), Vec::<String>::new());
    assert_eq!(fixture.raw(&history).await.len(), 30);
}
