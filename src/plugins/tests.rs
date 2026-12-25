use std::time::{Duration, SystemTime};

use super::testing::{chmod, dir, metrics, report, settings};
use super::*;
use crate::config::Config;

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

#[test]
fn its_future_can_move_between_threads() {
    fn send(_: &impl Send) {}
    let mut plugins = Plugins::new(&Config::default().plugins);
    send(&plugins.collect(SystemTime::now()));
}
