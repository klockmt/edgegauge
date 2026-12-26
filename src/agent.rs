//! Wires the parts together: samples the machine every 10 s, and answers the server.
//!
//! The reader (`collect`), the judge (`state`), the history and the plugins are used only through
//! the functions documented in their modules, so filling those in needs no change here.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jiff::tz::TimeZone;
use tokio::sync::{Mutex, OwnedMutexGuard, OwnedSemaphorePermit, Semaphore};
use tokio::time::MissedTickBehavior;

use crate::api::{
    BlockDevices, Capabilities, HistoryAnswer, HistoryInfo, Plugin, SAMPLE_INTERVAL_S, State,
    Status, Time,
};
use crate::collect::{Collector, Reading, blocks};
use crate::config::Config;
use crate::history::{History, Sample};
use crate::hub::Remote;
use crate::log;
use crate::plugins::{Collected, Plugins};
use crate::query::HistoryQuery;
use crate::series::{self, SeriesId};
use crate::server::Source;
use crate::state::Judge;
use crate::sums::{self, Totals};

const SAMPLE_INTERVAL: Duration = Duration::from_secs(SAMPLE_INTERVAL_S as u64);
/// Requests closer together than this share one reading: the page asks every second.
const FRESH: Duration = Duration::from_millis(900);

/// One moment on both clocks: the one that does not jump, and the one that tells the time.
#[derive(Debug, Clone, Copy)]
pub struct Moment {
    pub instant: Instant,
    pub wall: SystemTime,
}

impl Moment {
    pub fn now() -> Moment {
        Moment {
            instant: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    pub fn unix_s(&self) -> i64 {
        match self.wall.duration_since(UNIX_EPOCH) {
            Ok(since) => since.as_secs() as i64,
            Err(before) => -(before.duration().as_secs() as i64),
        }
    }
}

/// What only the sampling loop uses, so that a slow plugin never holds up a request.
#[derive(Debug)]
pub struct Sampler {
    collector: Collector,
    plugins: Plugins,
}

#[derive(Debug)]
pub struct Agent {
    config: Config,
    zone: TimeZone,
    core: Mutex<Core>,
    kept: Arc<Mutex<Kept>>,
    /// One history question is answered at a time: each weighs memory, and the sample waits for
    /// `kept` behind it.
    questions: Arc<Semaphore>,
    root: PathBuf,
    /// The last list of block devices and when it was read: it hardly changes, and a phone has
    /// more than a hundred.
    blocks: Mutex<Option<(Instant, BlockDevices)>>,
    /// The machines it follows as a hub.
    others: Vec<Arc<Remote>>,
}

/// What goes to the disk and comes back, apart from [`Core`] so that a status request never waits
/// for the disk. It is locked before `core`, never while `core` is held.
#[derive(Debug)]
struct Kept {
    history: Option<History>,
    totals: Totals,
}

#[derive(Debug)]
struct Core {
    /// Reads for requests, apart from the sampler, so that a poll never shortens a sample's rates.
    live: Collector,
    /// The last answer and when it was read.
    answer: Option<(Instant, Status)>,
    judge: Judge,
    /// As the history was at the latest sample.
    history_info: Option<HistoryInfo>,
    /// The latest sample, its plugins with their sums, and the series it recorded.
    sampled: Option<Reading>,
    plugins: Vec<Plugin>,
    series: Vec<SeriesId>,
}

impl Agent {
    /// The agent and its sampler, reading the machine below `root` (`/`).
    pub fn new(config: Config, root: &Path) -> (Arc<Agent>, Sampler) {
        let history = History::open(&config.history)
            .inspect_err(|e| log::error("history_unavailable", e))
            .ok();
        Agent::with_history(config, root, history)
    }

    fn with_history(
        config: Config,
        root: &Path,
        history: Option<History>,
    ) -> (Arc<Agent>, Sampler) {
        let sampler = Sampler {
            collector: Collector::new(root),
            plugins: Plugins::new(&config.plugins),
        };
        let core = Core::new(&config, root, history.as_ref().map(History::info));
        let kept = Kept {
            history,
            totals: Totals::default(),
        };
        let dir = &config.history.dir;
        let remote = |machine| Arc::new(Remote::new(machine, dir));
        let others = config.machines.iter().map(remote).collect();
        let agent = Agent {
            config,
            zone: TimeZone::system(),
            core: Mutex::new(core),
            kept: Arc::new(Mutex::new(kept)),
            questions: Arc::new(Semaphore::new(1)),
            root: root.to_owned(),
            blocks: Mutex::new(None),
            others,
        };
        (Arc::new(agent), sampler)
    }

    /// Takes in one sample: records it, adds up the plugins' sums and judges it.
    pub async fn record(&self, reading: Reading, collected: Vec<Collected>, now: Moment) {
        let mut plugins: Vec<Plugin> = collected.iter().map(reported).collect();
        let sample = sample_of(&reading, &plugins, now);
        let day = self.today(&reading, now);
        let mut kept = self.kept.lock().await;
        kept.keep(&sample).await;
        kept.add_sums(&mut plugins, &collected, day).await;
        let info = kept.history.as_ref().map(History::info);
        // Still holding `kept`, so that samples reach `core` in the order the history got them.
        let mut core = self.core.lock().await;
        core.series = sample.values.into_iter().map(|(id, _)| id).collect();
        core.history_info = info;
        core.judge.judge(&reading, &plugins, now.instant);
        core.plugins = plugins;
        core.sampled = Some(reading);
    }

    /// `[local midnight, now]`, only while the clock can be trusted.
    fn today(&self, reading: &Reading, now: Moment) -> Option<(i64, i64)> {
        if reading.clock_synchronised != Some(true) {
            return None;
        }
        let start = sums::local_day_start(now.unix_s(), &self.zone)?;
        Some((start, now.unix_s() + 1))
    }

    async fn status_at(&self, now: Moment) -> Status {
        let mut core = self.core.lock().await;
        if let Some((at, status)) = &core.answer
            && now.instant.duration_since(*at) < FRESH
        {
            return status.clone();
        }
        let reading = core.read_live(now.instant).await;
        let core = &mut *core;
        let problems = core.judge.judge(&reading, &core.plugins, now.instant);
        let mut status = status_of(&self.config, reading, now);
        status.state = State::of(&problems);
        status.problems = problems;
        status.plugins = core.plugins.clone();
        core.answer = Some((now.instant, status.clone()));
        status
    }

    async fn history_at(&self, query: HistoryQuery, now: Moment) -> Option<HistoryAnswer> {
        let turn = self.questions.clone().acquire_owned().await.ok()?;
        let kept = self.kept.clone().lock_owned().await;
        // A task of its own: a client that leaves must not let the next question start while the
        // files are still being read for this one.
        let answering = tokio::spawn(answer_history(kept, turn, query, now));
        answering.await.ok()?
    }

    async fn block_devices_at(&self, now: Instant) -> BlockDevices {
        let mut blocks = self.blocks.lock().await;
        if let Some((at, answer)) = &*blocks
            && now.duration_since(*at) < SAMPLE_INTERVAL
        {
            return answer.clone();
        }
        let answer = BlockDevices::new(blocks::read(&self.root));
        *blocks = Some((now, answer.clone()));
        answer
    }

    /// Writes what the history still holds in memory. Called before stopping.
    pub async fn flush(&self) {
        let mut kept = self.kept.lock().await;
        if let Some(history) = &mut kept.history
            && let Err(error) = history.flush().await
        {
            log::error("history_flush_failed", &error);
        }
        drop(kept);
        for other in &self.others {
            other.flush().await;
        }
    }
}

async fn answer_history(
    kept: OwnedMutexGuard<Kept>,
    _turn: OwnedSemaphorePermit,
    query: HistoryQuery,
    now: Moment,
) -> Option<HistoryAnswer> {
    let range = query.range(now.unix_s());
    let series = kept.history.as_ref()?.query(&query.series, range).await;
    let series = series
        .inspect_err(|e| log::error("history_query_failed", e))
        .ok()?;
    Some(HistoryAnswer::new(range, series))
}

impl Core {
    fn new(config: &Config, root: &Path, history_info: Option<HistoryInfo>) -> Core {
        Core {
            live: Collector::new(root),
            answer: None,
            judge: Judge::new(config.thresholds, config.essential_services.clone()),
            history_info,
            sampled: None,
            plugins: Vec::new(),
            series: Vec::new(),
        }
    }

    /// A collector that sat idle would average its rates over the whole pause, so the latest sample
    /// is answered while it catches up.
    async fn read_live(&mut self, now: Instant) -> Reading {
        let reading = self.live.read().await;
        let idle = self
            .answer
            .as_ref()
            .is_none_or(|(at, _)| now.duration_since(*at) > SAMPLE_INTERVAL);
        match &self.sampled {
            Some(sample) if idle => sample.clone(),
            _ => reading,
        }
    }
}

impl Kept {
    /// Records a sample, and lets the daily totals follow it.
    async fn keep(&mut self, sample: &Sample) {
        let mut recorded = false;
        if let Some(history) = &mut self.history {
            let appended = history.append(sample).await;
            recorded = appended
                .inspect_err(|e| log::error("history_append_failed", e))
                .is_ok();
        }
        self.totals.follow(sample, recorded);
    }

    /// Adds each plugin's sums after the items it reported.
    async fn add_sums(
        &mut self,
        plugins: &mut [Plugin],
        collected: &[Collected],
        day: Option<(i64, i64)>,
    ) {
        for (plugin, collected) in plugins.iter_mut().zip(collected) {
            let Ok(report) = &collected.report else {
                continue;
            };
            for sum in &report.sums {
                let history = self.history.as_ref();
                let item = self.totals.item(history, &plugin.id, sum, day).await;
                plugin.items.push(item);
            }
        }
    }
}

/// A plugin as it reported, without sums yet.
fn reported(collected: &Collected) -> Plugin {
    let report = collected.report.as_ref();
    Plugin {
        id: collected.id.clone(),
        title: report.ok().map(|r| r.title.clone()),
        failure: report.err().copied(),
        items: report.map(|r| r.items.clone()).unwrap_or_default(),
    }
}

/// What the history gets of one sample.
fn sample_of(reading: &Reading, plugins: &[Plugin], now: Moment) -> Sample {
    Sample {
        unix_s: now.unix_s(),
        clock_synchronised: reading.clock_synchronised,
        values: series::points(reading, plugins),
    }
}

/// The answer for one reading, before its problems and plugins.
fn status_of(config: &Config, reading: Reading, now: Moment) -> Status {
    let mut machine = reading.machine;
    machine.kind = config.machine.kind.unwrap_or(machine.kind);
    machine.name = config.machine.name.clone().or(machine.name);
    Status {
        agent_version: env!("CARGO_PKG_VERSION").to_owned(),
        machine,
        time: Time {
            unix_s: now.unix_s(),
            clock_synchronised: reading.clock_synchronised,
        },
        cpu: reading.cpu,
        memory: reading.memory,
        disks: reading.disks,
        network: reading.network,
        temperatures: reading.temperatures,
        processes: reading.processes,
        failed_services: reading.failed_services,
        containers: reading.containers,
        ..Status::default()
    }
}

impl Source for Agent {
    fn others(&self) -> &[Arc<Remote>] {
        &self.others
    }

    async fn status(&self) -> Status {
        self.status_at(Moment::now()).await
    }

    async fn history(&self, query: HistoryQuery) -> Option<HistoryAnswer> {
        self.history_at(query, Moment::now()).await
    }

    async fn capabilities(&self) -> Capabilities {
        let core = self.core.lock().await;
        let containers = core
            .sampled
            .as_ref()
            .is_some_and(|r| r.containers.is_some());
        Capabilities::new(core.series.clone(), core.history_info.clone(), containers)
    }

    async fn block_devices(&self) -> BlockDevices {
        self.block_devices_at(Instant::now()).await
    }
}

impl Sampler {
    /// Reads the machine and the plugins once and hands both to the agent.
    pub async fn sample(&mut self, agent: &Agent) {
        let reading = self.collector.read().await;
        let collected = self.plugins.collect(SystemTime::now()).await;
        agent.record(reading, collected, Moment::now()).await;
    }
}

/// Samples every 10 s, with or without a page open.
pub async fn sample_forever(agent: Arc<Agent>, mut sampler: Sampler) {
    let mut ticks = tokio::time::interval(SAMPLE_INTERVAL);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        sampler.sample(&agent).await;
    }
}

#[cfg(test)]
mod tests;
