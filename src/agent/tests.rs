use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};

use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::*;
use crate::api::{MachineKind, PluginFailure, Unit, Value};
use crate::history::fakes::held;
use crate::plugin_format::Report;
use crate::testing::TempDir;

/// A configuration that finds no plugin or history under its temporary root.
fn config(dir: &TempDir, toml: &str) -> Config {
    let mut config = Config::parse(toml).unwrap();
    config.history.dir = dir.path().join("history");
    config.plugins.exec_dirs = Vec::new();
    config.plugins.metrics_dirs = Vec::new();
    config
}

/// An agent that finds no machine, plugin or history under its temporary root.
fn agent(dir: &TempDir, toml: &str) -> (Arc<Agent>, Sampler) {
    Agent::new(config(dir, toml), dir.path())
}

fn after(start: Moment, seconds: u64) -> Moment {
    let pause = Duration::from_secs(seconds);
    Moment {
        instant: start.instant + pause,
        wall: start.wall + pause,
    }
}

fn reading(used_bytes: u64) -> Reading {
    let mut reading = Reading {
        clock_synchronised: Some(true),
        ..Reading::default()
    };
    reading.memory.used_bytes = Some(used_bytes);
    reading.machine.name = Some("read".to_owned());
    reading
}

fn phone_plugin() -> Vec<Collected> {
    let report = Report::parse(
        br#"{"schema":"edgegauge.plugin/v1","id":"phone","title":{"en":"Phone","pt-BR":"Celular"},
        "items":[{"id":"power","label":{"en":"Power","pt-BR":"Potencia"},
                  "value":{"type":"number","number":2.5,"unit":"w"},"state":"ok"}],
        "sums":[{"kind":"daily_energy","id":"energy_today",
                 "label":{"en":"Energy","pt-BR":"Energia"},"power":"power"}]}"#,
    )
    .unwrap();
    vec![
        Collected {
            id: "phone".to_owned(),
            report: Ok(report),
        },
        Collected {
            id: "broken".to_owned(),
            report: Err(PluginFailure::Timeout),
        },
    ]
}

#[tokio::test]
async fn answers_with_the_latest_sample_and_the_configured_machine() {
    let dir = TempDir::new("agent");
    let (agent, _) = agent(&dir, "[machine]\nkind = \"phone\"\nname = \"given\"");
    let now = Moment::now();
    agent.record(reading(5), phone_plugin(), now).await;
    let status = agent.status_at(now).await;
    assert_eq!(status.memory.used_bytes, Some(5));
    assert_eq!(status.machine.kind, MachineKind::Phone);
    assert_eq!(status.machine.name.as_deref(), Some("given"));
    assert_eq!(status.time.unix_s, now.unix_s());
    // Of the plugin that timed out.
    assert_eq!(status.state, State::Attention);
    assert_eq!(status.agent_version, env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn adds_the_sums_after_the_reported_items() {
    let dir = TempDir::new("agent");
    let (agent, _) = agent(&dir, "");
    let now = Moment::now();
    // With no synchronised clock the day's sum is unknown, whatever the history holds.
    let unsynchronised = Reading {
        clock_synchronised: None,
        ..reading(5)
    };
    agent.record(unsynchronised, phone_plugin(), now).await;
    let plugins = agent.status_at(now).await.plugins;
    let ids: Vec<&str> = plugins[0].items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["power", "energy_today"]);
    assert_eq!(plugins[0].items[1].value, None::<Value>);
    assert_eq!(plugins[1].failure, Some(PluginFailure::Timeout));
    assert!(plugins[1].items.is_empty());
}

#[tokio::test]
async fn lists_the_recorded_series_without_the_sums() {
    let dir = TempDir::new("agent");
    let (agent, _) = agent(&dir, "");
    agent
        .record(reading(5), phone_plugin(), Moment::now())
        .await;
    let capabilities = agent.capabilities().await;
    let ids: Vec<String> = capabilities
        .series
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(ids, ["memory.used_bytes", "plugin.phone.power"]);
    assert_eq!(capabilities.history.unwrap().limit_bytes, 1_000_000_000);
    assert!(!capabilities.containers);
    agent.flush().await;
}

#[tokio::test]
async fn shares_a_reading_between_close_requests_then_reads_again() {
    let dir = TempDir::new("agent");
    let (agent, _) = agent(&dir, "");
    let start = Moment::now();
    agent.record(reading(5), Vec::new(), start).await;
    // The first request answers the sample, and one right after it gets the same answer.
    assert_eq!(agent.status_at(start).await.memory.used_bytes, Some(5));
    agent.record(reading(6), Vec::new(), start).await;
    assert_eq!(agent.status_at(start).await.memory.used_bytes, Some(5));
    // A second later the live collector is read, which finds nothing in an empty root.
    assert_eq!(
        agent.status_at(after(start, 1)).await.memory.used_bytes,
        None
    );
    // After a long pause the latest sample is answered again.
    assert_eq!(
        agent.status_at(after(start, 60)).await.memory.used_bytes,
        Some(6)
    );
}

#[tokio::test]
async fn answers_history_for_the_period_that_ends_now() {
    let dir = TempDir::new("agent");
    let (agent, _) = agent(&dir, "");
    let pair = |k: &str, v: &str| (k.to_owned(), v.to_owned());
    let pairs = [pair("series", "cpu.usage_pct"), pair("period", "10min")];
    let query = HistoryQuery::parse(&pairs).unwrap();
    let answer = agent.history(query).await.unwrap();
    assert_eq!((answer.step_s, answer.points), (10, 60));
    assert_eq!(answer.series[0].mean.len(), 60);
}

#[tokio::test]
async fn trusts_the_day_only_with_a_synchronised_clock() {
    let dir = TempDir::new("agent");
    let (agent, _) = agent(&dir, "");
    let now = Moment::now();
    let (start, end) = agent.today(&reading(0), now).unwrap();
    assert!(start < end && end - start <= 26 * 3600);
    assert_eq!(agent.today(&Reading::default(), now), None);
}

#[test]
fn counts_seconds_on_both_sides_of_1970() {
    let at = |wall| Moment {
        instant: Instant::now(),
        wall,
    };
    assert_eq!(at(UNIX_EPOCH + Duration::from_secs(5)).unix_s(), 5);
    assert_eq!(at(UNIX_EPOCH - Duration::from_secs(5)).unix_s(), -5);
}

#[tokio::test(start_paused = true)]
async fn samples_on_its_own() {
    let dir = TempDir::new("agent");
    let (agent, sampler) = agent(&dir, "");
    let task = tokio::spawn(sample_forever(agent.clone(), sampler));
    tokio::time::sleep(Duration::from_secs(25)).await;
    assert!(agent.core.lock().await.sampled.is_some());
    task.abort();
}

/// The start of sample `i`, from nine in the morning UTC: no time zone has its midnight within
/// the minutes that follow.
fn morning(start: Instant, i: u64) -> Moment {
    let wall = UNIX_EPOCH + Duration::from_secs(19_675 * 86_400 + 9 * 3_600);
    after(
        Moment {
            instant: start,
            wall,
        },
        10 * i,
    )
}

/// Records sample `i` as the sampler does, without waiting for it to end.
fn record_aside(agent: &Arc<Agent>, start: Instant, i: u64) -> JoinHandle<()> {
    let agent = agent.clone();
    let now = morning(start, i);
    tokio::spawn(async move { agent.record(reading(i), phone_plugin(), now).await })
}

async fn heard(entered: Receiver<()>) {
    let wait = move || entered.recv_timeout(Duration::from_secs(5));
    tokio::task::spawn_blocking(wait).await.unwrap().unwrap();
}

/// The day's energy of the phone's 2.5 W over `samples` samples.
fn energy(samples: u64) -> Option<Value> {
    let number = 2.5 * 10.0 * samples as f64 / 3600.0;
    Some(Value::Number {
        number,
        unit: Unit::Wh,
    })
}

async fn recorded_power(config: &Config, start: Instant) -> usize {
    let history = History::open(&config.history).unwrap();
    let power = "plugin.phone.power".parse().unwrap();
    let from = morning(start, 0).unix_s();
    history.raw(&power, from, from + 3_600).await.unwrap().len()
}

/// An agent whose history hangs on its thirtieth sample, the first that completes a block, with
/// one more sample waiting behind it.
struct Stuck {
    agent: Arc<Agent>,
    release: Sender<()>,
    samples: [JoinHandle<()>; 2],
}

async fn stuck(dir: &TempDir, start: Instant) -> Stuck {
    let (history, disk) = held(&config(dir, "").history);
    let (agent, _) = Agent::with_history(config(dir, ""), dir.path(), Some(history));
    for i in 0..29 {
        record_aside(&agent, start, i).await.unwrap();
    }
    let hanging = record_aside(&agent, start, 29);
    heard(disk.entered).await;
    let samples = [hanging, record_aside(&agent, start, 30)];
    Stuck {
        agent,
        release: disk.release,
        samples,
    }
}

#[tokio::test]
async fn answers_at_once_while_the_history_hangs_on_the_disk() {
    let dir = TempDir::new("agent");
    let (start, soon) = (Instant::now(), Duration::from_secs(1));
    let stuck = stuck(&dir, start).await;
    let status = timeout(soon, stuck.agent.status_at(morning(start, 29))).await;
    let status = status.expect("a status request does not wait for the disk");
    assert_eq!(status.memory.used_bytes, Some(28));
    assert_eq!(status.plugins[0].items[1].value, energy(29));
    let capabilities = timeout(soon, stuck.agent.capabilities()).await;
    capabilities.expect("nor does this one");
    assert!(stuck.samples.iter().all(|s| !s.is_finished()));
    drop(stuck.release);
    for sample in stuck.samples {
        sample.await.unwrap();
    }
    // Nothing was lost or counted twice.
    let status = stuck.agent.status_at(morning(start, 32)).await;
    assert_eq!(status.memory.used_bytes, Some(30));
    assert_eq!(status.plugins[0].items[1].value, energy(31));
    stuck.agent.flush().await;
    drop(stuck.agent);
    assert_eq!(recorded_power(&config(&dir, ""), start).await, 31);
}

/// A history request of its own task, which counts itself when answered.
fn ask_aside(agent: &Arc<Agent>, answered: &Arc<AtomicUsize>) -> JoinHandle<()> {
    let (agent, answered) = (agent.clone(), answered.clone());
    tokio::spawn(async move {
        let pairs = [("series", "cpu.usage_pct"), ("period", "7d")];
        let pairs = pairs.map(|(k, v)| (k.to_owned(), v.to_owned()));
        let query = HistoryQuery::parse(&pairs).unwrap();
        assert!(agent.history_at(query, Moment::now()).await.is_some());
        answered.fetch_add(1, Ordering::SeqCst);
    })
}

#[tokio::test]
async fn lets_one_history_question_at_most_stand_before_the_sample() {
    let dir = TempDir::new("agent");
    let (agent, _) = agent(&dir, "");
    let answered = Arc::new(AtomicUsize::new(0));
    let kept = agent.kept.lock().await;
    let asking: Vec<_> = (0..5).map(|_| ask_aside(&agent, &answered)).collect();
    tokio::task::yield_now().await;
    let (sampler, seen) = (agent.clone(), answered.clone());
    let sample = tokio::spawn(async move {
        let _kept = sampler.kept.lock().await;
        seen.load(Ordering::SeqCst)
    });
    tokio::task::yield_now().await;
    drop(kept);
    let before_the_sample = sample.await.unwrap();
    assert!(
        before_the_sample <= 1,
        "{before_the_sample} questions first"
    );
    for asked in asking {
        asked.await.unwrap();
    }
    assert_eq!(answered.load(Ordering::SeqCst), 5);
}

#[tokio::test]
async fn keeps_the_turn_until_the_files_are_read_though_the_client_left() {
    let dir = TempDir::new("agent");
    let (agent, _) = agent(&dir, "");
    let answered = Arc::new(AtomicUsize::new(0));
    let asked = ask_aside(&agent, &answered);
    // Once for the request, which starts the task that reads.
    tokio::task::yield_now().await;
    asked.abort();
    assert!(asked.await.unwrap_err().is_cancelled());
    assert_eq!(agent.questions.available_permits(), 0, "still reading");
    let next = timeout(Duration::from_secs(5), agent.questions.acquire()).await;
    assert!(next.unwrap().is_ok(), "and the turn comes back");
}

#[tokio::test]
async fn reads_the_block_devices_again_only_after_a_while() {
    let dir = TempDir::new("agent");
    let (agent, _) = agent(&dir, "");
    let start = Instant::now();
    let first = agent.block_devices_at(start).await;
    let class = agent.root.join("sys/class/block/sda");
    std::fs::create_dir_all(&class).unwrap();
    std::fs::write(class.join("size"), "8\n").unwrap();
    std::fs::write(class.join("dev"), "8:0\n").unwrap();
    assert_eq!(agent.block_devices_at(start).await, first);
    let later = agent.block_devices_at(start + SAMPLE_INTERVAL).await;
    assert_eq!(later.devices.unwrap()[0].name, "sda");
}
