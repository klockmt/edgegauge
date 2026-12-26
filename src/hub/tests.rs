use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use crate::api::{HistoryInfo, Series, Time};
use crate::config::MAX_HISTORY_BYTES;
use crate::testing::TempDir;

use super::fetch::Answer;
use super::*;

/// Longer than two questions hold.
const AWAY_S: i64 = 25_000;

/// What the fake agent has been recording: its load is the time, from `since` on, every 10 s.
#[derive(Debug, Default)]
struct Agent {
    now: AtomicI64,
    since: AtomicI64,
    down: AtomicBool,
    asked: Shared<Vec<String>>,
}

#[derive(Debug)]
struct FakeAgent(Arc<Agent>);

impl Agent {
    fn status(&self) -> Status {
        let mut status = Status {
            time: Time {
                unix_s: self.now.load(Ordering::Relaxed),
                clock_synchronised: Some(true),
            },
            ..Status::default()
        };
        status.machine.name = Some("its own name".to_owned());
        status.cpu.load_1m = Some(status.time.unix_s as f64);
        status
    }

    fn capabilities(&self) -> Capabilities {
        let info = HistoryInfo {
            limit_bytes: MAX_HISTORY_BYTES,
            used_bytes: None,
            oldest_unix_s: Some(self.since.load(Ordering::Relaxed)),
        };
        let ids = vec![
            SeriesId::CpuLoad1m,
            SeriesId::DiskUsedBytes("/a b&c".into()),
        ];
        Capabilities::new(ids, Some(info), false)
    }

    fn history(&self, query: &str) -> HistoryAnswer {
        let decoded = query.replace("%3A", ":").replace("%2F", "/");
        let decoded = decoded.replace("%20", " ").replace("%26", "\0");
        let pair = |part: &str| {
            let (name, value) = part.split_once('=').unwrap();
            (name.to_owned(), value.replace('\0', "&"))
        };
        let pairs: Vec<_> = decoded.split('&').map(pair).collect();
        let query = HistoryQuery::parse(&pairs).expect("a query the agent takes");
        let range = query.range(0);
        let mut load = Series::gaps(SeriesId::CpuLoad1m, range.points);
        let kept = self.since.load(Ordering::Relaxed)..=self.now.load(Ordering::Relaxed);
        for (at, value) in load.mean.iter_mut().enumerate() {
            let time = range.from_unix_s + at as i64 * i64::from(range.step_s);
            *value = kept.contains(&time).then_some(time as f64);
        }
        HistoryAnswer::new(range, vec![load])
    }
}

impl Fetch for FakeAgent {
    fn get<'a>(&'a self, path: &'a str) -> Answer<'a> {
        self.0.asked.lock().unwrap().push(path.to_owned());
        let agent = &self.0;
        let body = match path.split_once('?') {
            _ if agent.down.load(Ordering::Relaxed) => Err(io::Error::other("down")),
            Some((_, query)) => Ok(serde_json::to_vec(&agent.history(query)).unwrap()),
            None if path.ends_with("/status") => Ok(serde_json::to_vec(&agent.status()).unwrap()),
            None => Ok(serde_json::to_vec(&agent.capabilities()).unwrap()),
        };
        Box::pin(async move { body })
    }
}

struct Hub {
    agent: Arc<Agent>,
    remote: Remote,
    start: i64,
}

impl Hub {
    fn new(dir: &TempDir) -> Hub {
        let start = Moment::now().unix_s();
        let agent = Arc::new(Agent::default());
        agent.since.store(start, Ordering::Relaxed);
        let remote = Remote::asking(
            "phone",
            Box::new(FakeAgent(agent.clone())),
            MAX_HISTORY_BYTES,
            dir.path(),
        );
        Hub {
            agent,
            remote,
            start,
        }
    }

    /// Asks the machine for its figures this long after the start, as if no time had to pass.
    async fn follow_at(&self, seconds: i64) {
        self.agent
            .now
            .store(self.start + seconds, Ordering::Relaxed);
        *self.remote.heard() = Heard::default();
        let mut now = Moment::now();
        now.wall = std::time::UNIX_EPOCH + Duration::from_secs((self.start + seconds) as u64);
        self.remote.follow(now).await;
    }

    async fn loads(&self) -> Vec<i64> {
        let kept = self.remote.kept.lock().await;
        let history = kept.as_ref().unwrap();
        let samples = history.raw(&SeriesId::CpuLoad1m, 0, i64::MAX).await;
        samples.unwrap().iter().map(|s| s.0 - self.start).collect()
    }

    fn asked(&self, what: &str) -> usize {
        let asked = self.agent.asked.lock().unwrap();
        asked.iter().filter(|path| path.contains(what)).count()
    }
}

#[tokio::test]
async fn records_what_a_machine_says_once() {
    let dir = TempDir::new("hub");
    let hub = Hub::new(&dir);
    for seconds in [0, 10, 10, 20] {
        hub.follow_at(seconds).await;
    }
    assert_eq!(hub.loads().await, [0, 10, 20]);
    assert_eq!(hub.asked("/history"), 0);
}

#[tokio::test]
async fn fetches_what_the_machine_recorded_while_the_hub_was_away() {
    let dir = TempDir::new("hub");
    let hub = Hub::new(&dir);
    hub.follow_at(0).await;
    hub.follow_at(AWAY_S).await;
    let loads = hub.loads().await;
    assert_eq!(hub.asked("/history"), 3);
    assert_eq!(loads.last(), Some(&AWAY_S));
    assert!(loads.windows(2).all(|w| w[1] - w[0] == STEP_S));
    assert_eq!(loads.len() as i64, AWAY_S / STEP_S + 1);
}

#[tokio::test]
async fn goes_on_after_a_restart_from_where_it_was() {
    let dir = TempDir::new("hub");
    let first = Hub::new(&dir);
    first.follow_at(0).await;
    first.remote.flush().await;
    let (agent, start) = (first.agent.clone(), first.start);
    drop(first);
    let remote = Remote::asking(
        "phone",
        Box::new(FakeAgent(agent.clone())),
        MAX_HISTORY_BYTES,
        dir.path(),
    );
    let hub = Hub {
        agent,
        remote,
        start,
    };
    hub.follow_at(100).await;
    let loads = hub.loads().await;
    assert_eq!((loads[0], loads.last(), loads.len()), (0, Some(&100), 11));
}

#[tokio::test]
async fn waits_for_the_missing_figures_before_the_new_ones() {
    let dir = TempDir::new("hub");
    let hub = Hub::new(&dir);
    hub.follow_at(0).await;
    // It answers its status and nothing else.
    let status = hub.agent.status();
    hub.agent.down.store(true, Ordering::Relaxed);
    let mut late = status;
    late.time.unix_s += 500;
    *hub.remote.heard() = Heard {
        status: Some((Instant::now(), late)),
        failed: None,
    };
    let mut now = Moment::now();
    now.wall += Duration::from_secs(500);
    hub.remote.follow(now).await;
    assert_eq!(hub.loads().await, [0]);
}

#[tokio::test]
async fn does_not_record_with_a_clock_that_disagrees() {
    let dir = TempDir::new("hub");
    let hub = Hub::new(&dir);
    hub.agent
        .now
        .store(hub.start + 400 * 24 * 3600, Ordering::Relaxed);
    hub.remote.follow(Moment::now()).await;
    assert!(hub.loads().await.is_empty());
}

#[tokio::test]
async fn keeps_the_last_figures_of_a_machine_that_is_off() {
    let dir = TempDir::new("hub");
    let hub = Hub::new(&dir);
    hub.agent.down.store(true, Ordering::Relaxed);
    assert!(hub.remote.status().await.is_none());
    // A page asks every second: the machine is left alone for a while.
    assert!(hub.remote.status().await.is_none());
    assert_eq!(hub.asked("/status"), 1);
    assert_eq!(hub.remote.summary().state, None);

    let long_ago = Instant::now() - Duration::from_secs(60);
    *hub.remote.heard() = Heard {
        status: Some((long_ago, hub.agent.status())),
        failed: None,
    };
    let known = hub.remote.status().await.unwrap();
    assert_eq!((known.age_s, hub.remote.summary().age_s), (60, Some(60)));
}

#[tokio::test]
async fn names_a_machine_as_the_list_does() {
    let dir = TempDir::new("hub");
    let hub = Hub::new(&dir);
    let known = hub.remote.status().await.unwrap();
    assert_eq!(known.status.machine.name.as_deref(), Some("phone"));
}
