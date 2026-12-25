use std::fs;
use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime};

use tokio::process::Command;

use super::testing::{chmod, dir, metrics, print_report, report, script, settings};
use super::*;
use crate::config::Config;
use crate::testing::TempDir;

/// The exec plugins of `dir`, given long enough that a busy machine does not time them out.
fn patient(dir: &TempDir) -> Plugins {
    let mut plugins = Plugins::new(&settings(&[dir.path()], &[]));
    plugins.limits.timeout = Duration::from_secs(60);
    plugins
}

#[tokio::test]
async fn reads_every_file_in_the_same_order_each_time() {
    let dir = dir("collect");
    metrics(&dir, "b.json", &report("alpha"));
    metrics(&dir, "a.json", "nonsense");
    let mut plugins = Plugins::new(&settings(&[], &[dir.path()]));
    for _ in 0..2 {
        let collected = plugins.collect(SystemTime::now()).await;
        let ids: Vec<&str> = collected.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["a", "alpha"]);
        assert_eq!(collected[0].report, Err(PluginFailure::Invalid));
    }
}

#[tokio::test]
async fn counts_the_ttl_against_the_time_it_is_given() {
    let dir = dir("given-time");
    metrics(&dir, "a.json", &report("a"));
    let mut plugins = Plugins::new(&settings(&[], &[dir.path()]));
    let later = SystemTime::now() + Duration::from_secs(120);
    let collected = plugins.collect(later).await;
    assert_eq!(collected[0].report, Err(PluginFailure::Stale));
}

#[tokio::test]
async fn says_once_that_a_directory_is_refused() {
    let dir = dir("refused");
    metrics(&dir, "a.json", &report("a"));
    chmod(dir.path(), 0o777);
    let mut plugins = Plugins::new(&settings(&[], &[dir.path()]));
    let (collected, lines) = plugins.round(SystemTime::now()).await;
    assert_eq!((collected.len(), lines.len()), (0, 1));
    assert_eq!(lines[0].event, "plugin_refused");
    assert_eq!(plugins.round(SystemTime::now()).await.1, []);
}

#[tokio::test]
async fn finds_no_plugin_where_there_is_none() {
    let dir = dir("none");
    let mut plugins = Plugins::new(&settings(&[dir.path()], &[dir.path()]));
    assert!(plugins.collect(SystemTime::now()).await.is_empty());
}

#[tokio::test]
async fn answers_the_programs_then_the_files_and_each_id_once() {
    let (exec, files) = (dir("both-exec"), dir("both-files"));
    script(
        &exec,
        "10-slow",
        &format!("sleep 0.3; {}", print_report("slow")),
    );
    script(&exec, "20-broken.sh", "exit 1");
    script(&exec, "30-twice", &print_report("phone"));
    metrics(&files, "phone.json", &report("phone"));
    metrics(&files, "zram.json", &report("zram"));
    let mut plugins = Plugins::new(&settings(&[exec.path()], &[files.path()]));
    plugins.limits.timeout = Duration::from_secs(60);
    let (collected, lines) = plugins.round(SystemTime::now()).await;
    let ids: Vec<&str> = collected.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["slow", "20-broken", "phone", "zram"]);
    assert_eq!(collected[1].report, Err(PluginFailure::ExitStatus));
    let events: Vec<&str> = lines.iter().map(|l| l.event).collect();
    assert_eq!(events, ["plugin_failed", "plugin_duplicate"]);
}

#[tokio::test]
async fn hanging_plugins_wait_together() {
    let dir = dir("together");
    for number in 0..5 {
        script(&dir, &number.to_string(), "sleep 60");
    }
    let mut plugins = patient(&dir);
    plugins.limits.timeout = Duration::from_secs(2);
    let started = Instant::now();
    let collected = plugins.collect(SystemTime::now()).await;
    // One after the other they would take 10 s.
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_secs(8), "{elapsed:?}");
    assert_eq!(collected.len(), 5);
    assert!(
        collected
            .iter()
            .all(|c| c.report == Err(PluginFailure::Timeout))
    );
}

#[tokio::test]
async fn starts_no_second_run_beside_one_that_did_not_end() {
    let dir = dir("stuck");
    let ran = format!("touch ${{0%/*}}/ran; {}", print_report("a"));
    let program = script(&dir, "a", &ran);
    let mut plugins = patient(&dir);
    // Stands for a killed process the kernel has not let go of.
    let mut sleep = Command::new("sleep");
    let child = sleep
        .arg("60")
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn();
    plugins.ledger.hold(&program, Some(child.unwrap()));
    let collected = plugins.collect(SystemTime::now()).await;
    assert_eq!(collected[0].report, Err(PluginFailure::Timeout));
    assert!(!dir.path().join("ran").exists());
    fs::remove_file(&program).unwrap();
    assert!(plugins.collect(SystemTime::now()).await.is_empty());
}

#[tokio::test]
async fn runs_again_once_the_stuck_process_has_ended() {
    let dir = dir("unstuck");
    let program = script(&dir, "a", &print_report("a"));
    let mut plugins = patient(&dir);
    let mut child = Command::new("true").spawn().unwrap();
    child.wait().await.unwrap();
    plugins.ledger.hold(&program, Some(child));
    assert!(plugins.collect(SystemTime::now()).await[0].report.is_ok());
}

#[test]
fn a_sample_is_over_well_before_the_next() {
    assert!(LIMITS.timeout + LIMITS.grace <= Duration::from_secs(5));
}

#[test]
fn its_future_can_move_between_threads() {
    fn send(_: &impl Send) {}
    let mut plugins = Plugins::new(&Config::default().plugins);
    send(&plugins.collect(SystemTime::now()));
}
