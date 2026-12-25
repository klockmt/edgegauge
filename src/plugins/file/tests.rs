use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use super::*;
use crate::plugins::sources::agent_uid;
use crate::plugins::testing::{chmod, dir, metrics, report};
use crate::testing::TempDir;

const CAP: usize = 4096;

fn read_now(path: &Path) -> Ran {
    read(path, SystemTime::now(), agent_uid(), CAP)
}

fn failure(ran: Ran) -> (PluginFailure, String) {
    match ran {
        Ran::Reported(Err(failed)) => (failed.failure, failed.why),
        other => panic!("{other:?}: expected a failure"),
    }
}

/// The report's state when read `apart_s` after (negative: before) it was written.
fn read_after(path: &Path, apart_s: i64) -> Ran {
    let modified = fs::metadata(path).unwrap().modified().unwrap();
    let apart = Duration::from_secs(apart_s.unsigned_abs());
    let now = if apart_s < 0 {
        modified - apart
    } else {
        modified + apart
    };
    read(path, now, agent_uid(), CAP)
}

#[test]
fn reads_a_fresh_report() {
    let dir = dir("fresh");
    let ran = read_now(&metrics(&dir, "a.json", &report("phone")));
    assert!(matches!(ran, Ran::Reported(Ok(r)) if r.id == "phone"));
}

#[test]
fn a_report_older_than_its_ttl_is_stale() {
    let dir = dir("stale");
    let path = metrics(&dir, "a.json", &report("phone"));
    assert!(matches!(read_after(&path, 60), Ran::Reported(Ok(_))));
    let (why_failed, why) = failure(read_after(&path, 61));
    assert_eq!(why_failed, PluginFailure::Stale);
    assert_eq!(why, "written 61 s from now: ttl_s is 60");
}

#[test]
fn a_time_of_writing_in_the_future_does_not_stay_fresh() {
    let dir = dir("future");
    let path = metrics(&dir, "a.json", &report("phone"));
    let year = 365 * 24 * 3600;
    let ahead = SystemTime::now() + Duration::from_secs(year);
    let file = File::options().write(true).open(&path).unwrap();
    file.set_modified(ahead).unwrap();
    assert_eq!(failure(read_now(&path)).0, PluginFailure::Stale);
    assert!(matches!(read_after(&path, -60), Ran::Reported(Ok(_))));
    assert_eq!(failure(read_after(&path, -61)).0, PluginFailure::Stale);
}

#[test]
fn a_file_needs_a_ttl_and_keeps_its_id_when_refused() {
    let dir = dir("no-ttl");
    let text = report("phone").replace(r#""ttl_s":60,"#, "");
    let ran = read_now(&metrics(&dir, "a.json", &text));
    let Ran::Reported(Err(failed)) = ran else {
        panic!("{ran:?}: expected a failure");
    };
    assert_eq!(failed.failure, PluginFailure::Invalid);
    assert_eq!(failed.id.as_deref(), Some("phone"));
}

#[test]
fn refuses_what_is_not_a_report() {
    let dir = dir("invalid");
    let other_schema = report("a").replace("plugin/v1", "plugin/v2");
    for text in ["", "{", "[1]", &other_schema, &report("Not Valid")] {
        let ran = read_now(&metrics(&dir, "a.json", text));
        assert_eq!(failure(ran).0, PluginFailure::Invalid, "{text}");
    }
    fs::write(dir.path().join("a.json"), b"{\"schema\":\"\xff\xfe\"}").unwrap();
    let ran = read_now(&dir.path().join("a.json"));
    assert_eq!(failure(ran).0, PluginFailure::Invalid);
}

#[test]
fn stops_reading_a_file_over_the_cap() {
    let dir = dir("oversize");
    let text = report("a") + &" ".repeat(CAP);
    let ran = read_now(&metrics(&dir, "a.json", &text));
    assert_eq!(failure(ran).0, PluginFailure::OutputTooLarge);
    let ran = read_now(Path::new("/dev/zero"));
    assert!(matches!(ran, Ran::Refused(_)), "{ran:?}");
}

#[test]
fn does_not_wait_for_a_fifo() {
    let dir = dir("fifo");
    let path = dir.path().join("a.json");
    assert!(
        Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let (send, answer) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(read_now(&path));
    });
    let ran = answer
        .recv_timeout(Duration::from_secs(20))
        .expect("an answer");
    assert!(matches!(ran, Ran::Refused(why) if why == "not a regular file"));
}

#[test]
fn refuses_a_file_others_can_write_to() {
    let dir = dir("writable");
    let path = metrics(&dir, "a.json", &report("a"));
    for mode in [0o664, 0o646] {
        chmod(&path, mode);
        assert!(matches!(read_now(&path), Ran::Refused(_)), "{mode:o}");
    }
}

#[test]
fn a_file_it_may_not_read_is_a_failure() {
    let dir = dir("unreadable");
    let path = metrics(&dir, "a.json", &report("a"));
    chmod(&path, 0o000);
    // Root reads it anyway.
    if agent_uid() != 0 {
        let (why_failed, why) = failure(read_now(&path));
        assert_eq!(why_failed, PluginFailure::Invalid);
        assert!(why.starts_with("cannot open"), "{why}");
    }
}

#[test]
fn a_removed_file_is_gone() {
    let dir = dir("gone");
    assert!(matches!(read_now(&dir.path().join("a.json")), Ran::Gone));
}

/// Replaces `path` atomically with one text after the other until told to stop.
fn keep_replacing(dir: &TempDir, path: &Path, texts: [&str; 2], stop: &AtomicBool) {
    for text in texts.iter().cycle() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        fs::rename(metrics(dir, ".a.json.tmp", text), path).unwrap();
    }
}

#[test]
fn reads_one_whole_version_of_a_file_being_replaced() {
    let dir = dir("replaced");
    let short = report("a");
    // Longer inside the object, so that any part of it is not a report.
    let long = short.replace("[]", &format!("[{}]", " ".repeat(2000)));
    let path = metrics(&dir, "a.json", &short);
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| keep_replacing(&dir, &path, [&long, &short], &stop));
        let whole = |ran: &Ran| matches!(ran, Ran::Reported(Ok(r)) if r.id == "a");
        let bad = (0..500).map(|_| read_now(&path)).find(|ran| !whole(ran));
        stop.store(true, Ordering::Relaxed);
        assert!(bad.is_none(), "{bad:?}");
    });
}
