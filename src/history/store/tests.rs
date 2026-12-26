use std::io;

use super::*;
use crate::history::block::Stat;
use crate::testing::TempDir;

const MUCH: u64 = 1_000_000_000;
/// The start of a day.
const T0: i64 = 19_675 * 86_400;
const USAGE: SeriesId = SeriesId::CpuUsagePct;

/// The names of the history's files, in order.
fn files(dir: &TempDir) -> Vec<String> {
    let entries = fs::read_dir(dir.path()).unwrap();
    let names = entries.map(|e| e.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<String> = names.filter(|n| n.ends_with(".egh")).collect();
    names.sort();
    names
}

fn block(times: &[i64]) -> Block {
    let mut block = Block::default();
    for &time in times {
        block.push(time, [(&USAGE, Stat::of(1.0))]);
    }
    block
}

fn open(dir: &TempDir) -> Store {
    Store::open(dir.path(), MUCH, Box::new(RealDisk)).unwrap()
}

fn spans(store: &Store, level: usize) -> Vec<(i64, i64)> {
    store.written(level).iter().map(|w| w.span).collect()
}

#[test]
fn reads_only_its_own_names() {
    assert_eq!(parse_name(&file_name(7, 2)), Some((7, 2)));
    for name in ["lock", "s1.egh", "x1-l0.egh", "s1-l0.bak", "sa-l0.egh"] {
        assert_eq!(parse_name(name), None, "{name}");
    }
}

#[test]
fn continues_a_file_while_time_moves_on() {
    let dir = TempDir::new("continue");
    let mut store = open(&dir);
    store.write(0, &block(&[T0, T0 + 10])).unwrap();
    store.write(0, &block(&[T0 + 20])).unwrap();
    drop(store);
    let mut store = open(&dir);
    store.write(0, &block(&[T0 + 30])).unwrap();
    assert_eq!(files(&dir).len(), 1);
    assert_eq!(spans(&store, 0), [(T0, T0 + 30)]);
}

#[test]
fn starts_a_file_after_a_gap_a_day_or_a_step_back() {
    let dir = TempDir::new("rotate");
    let mut store = open(&dir);
    store.write(0, &block(&[T0, T0 + 1_000])).unwrap();
    store.write(0, &block(&[T0 + 500])).unwrap();
    store.write(0, &block(&[T0 + 90_000])).unwrap();
    // The first block is split at its gap, so that no file holds one.
    let newest_first = [90_000, 500, 1_000, 0].map(|t| (T0 + t, T0 + t));
    assert_eq!(spans(&store, 0), newest_first);
}

#[test]
fn starts_a_file_after_a_torn_one() {
    let dir = TempDir::new("torn");
    let mut store = open(&dir);
    store.write(0, &block(&[T0])).unwrap();
    drop(store);
    let path = dir.path().join(file_name(1, 0));
    let mut bytes = fs::read(&path).unwrap();
    bytes.extend([0; 9]);
    fs::write(&path, &bytes).unwrap();
    let mut store = open(&dir);
    store.write(0, &block(&[T0 + 10])).unwrap();
    assert_eq!(files(&dir), [file_name(1, 0), file_name(2, 0)]);
    assert_eq!(fs::read(path).unwrap(), bytes);
}

/// A name this version cannot read, such as one of a later version, has a number too: numbering on
/// from the names that were read would give that number to another series.
#[test]
fn starts_a_file_after_one_with_a_name_it_cannot_read() {
    let dir = TempDir::new("unread-name");
    let mut store = open(&dir);
    let mut odd = Block::default();
    let unreadable = SeriesId::DiskUsedBytes("a\nb".to_owned());
    odd.push(T0, [(&unreadable, Stat::of(1.0)), (&USAGE, Stat::of(2.0))]);
    store.write(0, &odd).unwrap();
    drop(store);
    let mut store = open(&dir);
    store.write(0, &block(&[T0 + 10])).unwrap();
    assert_eq!(files(&dir), [file_name(1, 0), file_name(2, 0)]);
}

#[test]
fn ages_files_out_by_their_level() {
    let dir = TempDir::new("age");
    let mut store = open(&dir);
    for level in 0..4 {
        store.write(level, &block(&[T0])).unwrap();
    }
    let day = 86_400;
    for (days, left) in [(6, 4), (8, 3), (31, 2), (366, 1), (4_000, 1)] {
        store.expire(T0 + days * day).unwrap();
        assert_eq!(files(&dir).len(), left, "after {days} days");
    }
}

#[test]
fn makes_room_by_the_end_of_the_data_the_finer_first() {
    let dir = TempDir::new("room");
    let mut store = open(&dir);
    store.write(1, &block(&[T0])).unwrap();
    store.write(0, &block(&[T0])).unwrap();
    store.write(2, &block(&[T0 + 5_000])).unwrap();
    store.limit = store.used_bytes() - 1;
    assert!(store.make_room(0).unwrap());
    assert_eq!(files(&dir), [file_name(1, 1), file_name(3, 2)]);
    assert!(!store.make_room(0).unwrap());
    store.limit = 10;
    let error = store.write(0, &block(&[T0 + 6_000])).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::StorageFull);
    assert_eq!(store.used_bytes(), 0);
    assert_eq!(store.oldest_unix_s(), None);
}

#[test]
fn leaves_a_file_as_it_was_when_an_append_fails() {
    let dir = TempDir::new("append");
    let path = dir.path().join("file");
    RealDisk.append(&path, b"one", true).unwrap();
    RealDisk.append(&path, b"two", false).unwrap();
    assert_eq!(
        RealDisk.append(&path, b"new", true).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&path).unwrap(), b"onetwo");
}

fn pipe(path: &Path) {
    let _ = fs::remove_file(path);
    let made = std::process::Command::new("mkfifo").arg(path).status();
    assert!(made.unwrap().success());
}

/// What `work` gives, or a panic when it waits for ever as an opened pipe does.
fn in_time<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (done, result) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(work()));
    let limit = std::time::Duration::from_secs(5);
    result.recv_timeout(limit).expect("an end in time")
}

#[test]
fn does_not_wait_on_a_pipe_in_place_of_a_file() {
    let dir = TempDir::new("pipe");
    let lock = dir.path().join(LOCK_NAME);
    pipe(&lock);
    let path = dir.path().to_owned();
    let opened = in_time(move || Store::open(&path, MUCH, Box::new(RealDisk)).is_ok());
    assert!(!opened, "without the lock");
    fs::remove_file(lock).unwrap();
    let mut store = open(&dir);
    store.write(0, &block(&[T0])).unwrap();
    pipe(&dir.path().join(file_name(1, 0)));
    assert!(in_time(move || store.write(0, &block(&[T0 + 10])).is_err()));
    open(&dir);
    assert_eq!(files(&dir), [""; 0], "removed at the start");
}

#[test]
fn removes_a_file_larger_than_it_makes_and_keeps_the_others() {
    let dir = TempDir::new("oversized");
    let mut store = open(&dir);
    store.write(0, &block(&[T0])).unwrap();
    drop(store);
    // It has no blocks on the disk.
    let huge = File::create(dir.path().join(file_name(2, 0))).unwrap();
    huge.set_len(1 << 40).unwrap();
    let store = open(&dir);
    assert_eq!(files(&dir), [file_name(1, 0)]);
    assert_eq!(spans(&store, 0), [(T0, T0)]);
}

#[test]
fn is_free_at_once_while_a_child_still_has_a_copy_of_the_lock() {
    let dir = TempDir::new("copy");
    let store = open(&dir);
    // What a child being started holds until it execs: the same open file, a second time.
    let copy = store._lock.0.try_clone().unwrap();
    drop(store);
    open(&dir);
    drop(copy);
}
