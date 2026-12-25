use super::*;
use crate::api::{MachineKind, PluginFailure, Value};
use crate::plugin_format::Report;
use crate::testing::TempDir;

/// An agent that finds no machine, plugin or history under its temporary root.
fn agent(dir: &TempDir, toml: &str) -> (Arc<Agent>, Sampler) {
    let mut config = Config::parse(toml).unwrap();
    config.history.dir = dir.path().join("history");
    config.plugins.exec_dirs = Vec::new();
    config.plugins.metrics_dirs = Vec::new();
    Agent::new(config, dir.path())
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
    let pairs = [pair("series", "cpu.usage_pct"), pair("period", "15min")];
    let query = HistoryQuery::parse(&pairs).unwrap();
    let answer = agent.history(query).await.unwrap();
    assert_eq!((answer.step_s, answer.points), (10, 90));
    assert_eq!(answer.series[0].mean.len(), 90);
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
