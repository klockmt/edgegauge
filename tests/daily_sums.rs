//! The daily sums of the phone's plugin, through the sampler and the API. The machine is a
//! made-up tree, so whether the clock counts as synchronised does not depend on this one: the
//! built program always reads `/`, and cannot be given another.

mod common;

use std::fs;
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::body::{Body, to_bytes};
use axum::http::Request;
use edgegauge::agent::{Agent, Moment, Sampler};
use edgegauge::collect::Reading;
use edgegauge::config::Config;
use edgegauge::plugin_format::Report;
use edgegauge::plugins::Collected;
use edgegauge::server::{AllowedHosts, router};
use serde_json::Value;
use tower::ServiceExt;

/// What one sample of 2.9 W stands for, in Wh: the sample interval of 10 s.
const ONE_SAMPLE_WH: f64 = 2.9 * 10.0 / 3600.0;

/// `/api/v1/status` after two samples of the phone's plugin. Two, so that a sum has something to
/// show even where the history holds nothing yet and the total only follows the samples.
async fn status_after_two_samples(label: &str, synchronised: bool) -> Value {
    let dir = common::fresh_dir(label);
    let (root, plugins) = (dir.join("root"), dir.join("plugins.d"));
    // The marker of systemd-timesyncd, which the clock's reader trusts.
    let marker = root.join("run/systemd/timesync");
    fs::create_dir_all(&marker).unwrap();
    if synchronised {
        fs::write(marker.join("synchronized"), "").unwrap();
    }
    fs::create_dir(&plugins).unwrap();
    common::phone_plugin(&plugins);
    let mut config = Config::default();
    config.history.dir = dir.join("history");
    config.plugins.exec_dirs = vec![plugins];
    config.plugins.metrics_dirs = Vec::new();
    let (agent, mut sampler) = Agent::new(config, &root);
    sampler.sample(&agent).await;
    sampler.sample(&agent).await;
    status(agent).await
}

async fn status(agent: Arc<Agent>) -> Value {
    let hosts = AllowedHosts::new(Ipv4Addr::LOCALHOST.into(), None);
    let request = Request::get("/api/v1/status")
        .header("host", "localhost")
        .body(Body::empty())
        .unwrap();
    let response = router(agent, hosts).oneshot(request).await.unwrap();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

/// The value of one item of the only plugin.
fn value<'a>(status: &'a Value, id: &str) -> &'a Value {
    let items = status["plugins"][0]["items"].as_array().unwrap();
    let item = items.iter().find(|item| item["id"] == id);
    &item.unwrap_or_else(|| panic!("no item {id}: {status}"))["value"]
}

#[tokio::test]
async fn adds_up_the_day_once_the_clock_is_synchronised() {
    let started = Instant::now();
    let status = status_after_two_samples("sums", true).await;
    let apart_s = started.elapsed().as_secs_f64().ceil();
    assert_eq!(status["time"]["clock_synchronised"], true);
    let energy = value(&status, "energy_today");
    assert_eq!(energy["unit"], "wh");
    // One sample's worth, plus the time between the two where the history counts it.
    let watt_hours = energy["number"].as_f64().unwrap();
    let most = ONE_SAMPLE_WH + 2.9 * apart_s / 3600.0;
    assert!(
        (ONE_SAMPLE_WH - 1e-9..=most + 1e-9).contains(&watt_hours),
        "{watt_hours}"
    );
    // 78 % is under the limit of 80 %.
    assert_eq!(value(&status, "above_limit_today")["number"], 0.0);
}

#[tokio::test]
async fn has_no_sum_while_the_clock_is_not_synchronised() {
    let status = status_after_two_samples("no-sums", false).await;
    assert_ne!(status["time"]["clock_synchronised"], true);
    assert_eq!(value(&status, "power")["number"], 2.9);
    assert_eq!(value(&status, "energy_today"), &Value::Null);
    assert_eq!(value(&status, "above_limit_today"), &Value::Null);
}

/// An agent with its history under `dir` and no plugin of its own: samples are handed to it.
fn agent(dir: &Path) -> (Arc<Agent>, Sampler) {
    let mut config = Config::default();
    config.history.dir = dir.join("history");
    config.plugins.exec_dirs = Vec::new();
    config.plugins.metrics_dirs = Vec::new();
    Agent::new(config, &dir.join("root"))
}

/// A time a few minutes from now at seven past a quarter of an hour: no local midnight falls in
/// the minute after it, whatever the time zone.
fn seven_past() -> SystemTime {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    UNIX_EPOCH + Duration::from_secs(now.as_secs() / 900 * 900 + 7 * 60)
}

/// The phone's report with its battery at 82 %, above the limit of 80 %.
fn above_the_limit(charging: Option<bool>) -> Vec<Collected> {
    let fixture = include_str!("../fixtures/plugin-phone.json");
    let mut report: Value = serde_json::from_str(fixture).unwrap();
    report["items"][0]["value"]["number"] = 82.into();
    report["items"][2]["value"] = match charging {
        Some(charging) => serde_json::json!({"type": "boolean", "boolean": charging}),
        None => Value::Null,
    };
    let report = Report::parse(report.to_string().as_bytes()).unwrap();
    vec![Collected {
        id: report.id.clone(),
        report: Ok(report),
    }]
}

/// Records one sample per entry, 10 s apart from `from`.
async fn record(agent: &Arc<Agent>, from: SystemTime, charging: &[Option<bool>]) {
    for (after, charging) in (0..).step_by(10).zip(charging) {
        let now = Moment {
            instant: Instant::now(),
            wall: from + Duration::from_secs(after),
        };
        let reading = Reading {
            clock_synchronised: Some(true),
            ..Reading::default()
        };
        agent.record(reading, above_the_limit(*charging), now).await;
    }
}

/// Asked once per agent: for a second after, it would answer the same again.
async fn seconds_above(agent: Arc<Agent>) -> f64 {
    let status = status(agent).await;
    let value = value(&status, "above_limit_today");
    value["number"]
        .as_f64()
        .unwrap_or_else(|| panic!("{value}"))
}

#[tokio::test]
async fn counts_time_above_the_limit_only_while_charging_also_after_a_restart() {
    let dir = common::fresh_dir("sums-while");
    let start = seven_past();
    let (before, sampler) = agent(&dir);
    // Resting above the limit, then charging above it for two samples.
    record(
        &before,
        start,
        &[Some(false), Some(false), Some(true), Some(true)],
    )
    .await;
    before.flush().await;
    drop((before, sampler));
    // A new agent knows only what the history kept: which moments were spent charging.
    let (after, _sampler) = agent(&dir);
    let again = start + Duration::from_secs(40);
    record(&after, again, &[None, Some(true), Some(false)]).await;
    assert_eq!(seconds_above(after).await, 30.0);
}
