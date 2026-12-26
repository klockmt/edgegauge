//! The hub: an agent that also follows other machines, keeps a copy of their history and answers
//! for them. Each machine goes on keeping its own history, so what the hub missed while it was
//! away is fetched afterwards.
//!
//! What another machine says is believed about that machine only: it fills its own directory, up to
//! its own limit, and its clock must agree with this one's to be recorded.

pub mod fetch;

use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex as Shared, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use tokio::sync::Mutex;
use tokio::time::MissedTickBehavior;

use crate::agent::Moment;
use crate::api::{
    BlockDevices, Capabilities, HistoryAnswer, MAX_POINTS, MAX_SERIES, MachineSummary,
    SAMPLE_INTERVAL_S, Status,
};
use crate::collect::Reading;
use crate::config::{HistorySettings, HubMachine};
use crate::history::{History, Sample};
use crate::log;
use crate::query::HistoryQuery;
use crate::series::{self, SeriesId};
use fetch::{Fetch, Http};

const STEP_S: i64 = SAMPLE_INTERVAL_S as i64;
const INTERVAL: Duration = Duration::from_secs(SAMPLE_INTERVAL_S as u64);
/// A machine is asked again for its status only after this long.
const FRESH: Duration = Duration::from_millis(900);
/// After no answer, a page that asks every second must not wait for the next one each time.
const RETRY: Duration = Duration::from_secs(5);
/// More than this between two samples was an outage, and its figures are fetched.
const GAP_S: i64 = 3 * STEP_S;
/// How long a machine keeps its samples of 10 s.
const REACH_S: i64 = 7 * 24 * 3600;
/// A clock further from this machine's is wrong, on one side or the other.
const CLOCK_AGREES_S: i64 = 120;

/// Another machine, as the hub knows it.
#[derive(Debug)]
pub struct Remote {
    id: String,
    agent: Box<dyn Fetch>,
    heard: Shared<Heard>,
    /// Held while it is asked for its status, so that several pages ask once.
    asking: Mutex<()>,
    blocks: Mutex<Option<(Instant, BlockDevices)>>,
    kept: Arc<Mutex<Option<History>>>,
    /// Up to where its figures were fetched or recorded.
    reached: Mutex<Option<i64>>,
}

#[derive(Debug, Default)]
struct Heard {
    status: Option<(Instant, Status)>,
    failed: Option<Instant>,
}

impl Heard {
    fn is_due(&self) -> bool {
        let within = |at: Option<Instant>, time| at.is_some_and(|at| at.elapsed() < time);
        let answered = self.status.as_ref().map(|(at, _)| *at);
        !within(answered, FRESH) && !within(self.failed, RETRY)
    }
}

/// The figures and the time since they were true.
pub struct Known {
    pub status: Status,
    pub age_s: u64,
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> io::Result<T> {
    serde_json::from_slice(body).map_err(io::Error::other)
}

impl Remote {
    /// `dir` is the hub's own history directory: each machine has one of its own under it.
    pub fn new(machine: &HubMachine, dir: &Path) -> Remote {
        let agent = Box::new(Http(machine.address));
        Remote::asking(&machine.id, agent, machine.limit_bytes, dir)
    }

    fn asking(id: &str, agent: Box<dyn Fetch>, limit_bytes: u64, dir: &Path) -> Remote {
        let settings = HistorySettings {
            limit_bytes,
            dir: dir.join("machines").join(id),
        };
        let history = History::open(&settings)
            .inspect_err(|e| log::error("machine_history_unavailable", &format!("{id}: {e}")))
            .ok();
        Remote {
            id: id.to_owned(),
            agent,
            heard: Shared::default(),
            asking: Mutex::default(),
            blocks: Mutex::default(),
            reached: Mutex::new(history.as_ref().and_then(History::newest_unix_s)),
            kept: Arc::new(Mutex::new(history)),
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    async fn ask<T: DeserializeOwned>(&self, path: &str) -> io::Result<T> {
        parse(&self.agent.get(path).await?)
    }

    /// Its figures now, or the last ones it gave. `None`: it has not answered since the hub started.
    pub async fn status(&self) -> Option<Known> {
        let asking = self.asking.lock().await;
        if self.heard().is_due() {
            let answer = self.ask("/api/v1/status").await;
            self.hear(answer);
        }
        drop(asking);
        let heard = self.heard();
        let (at, status) = heard.status.as_ref()?;
        Some(Known {
            status: status.clone(),
            age_s: at.elapsed().as_secs(),
        })
    }

    fn heard(&self) -> MutexGuard<'_, Heard> {
        self.heard.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn hear(&self, answer: io::Result<Status>) {
        let mut heard = self.heard();
        match answer {
            Ok(mut status) => {
                // The name it is listed by, so that the page and the list agree.
                status.machine.name = Some(self.id.clone());
                if heard.failed.take().is_some() {
                    log::info("machine_answers", &self.id);
                }
                heard.status = Some((Instant::now(), status));
            }
            Err(error) => {
                if heard.failed.replace(Instant::now()).is_none() {
                    log::error("machine_silent", &format!("{}: {error}", self.id));
                }
            }
        }
    }

    /// What the list of machines says of it, without asking it.
    pub fn summary(&self) -> MachineSummary {
        let heard = self.heard();
        let known = heard.status.as_ref();
        MachineSummary {
            id: Some(self.id.clone()),
            name: Some(self.id.clone()),
            kind: known.map(|(_, status)| status.machine.kind),
            state: known.map(|(_, status)| status.state),
            age_s: known.map(|(at, _)| at.elapsed().as_secs()),
        }
    }

    /// From the hub's copy, so that it answers for a machine that is off.
    pub async fn history(&self, query: HistoryQuery) -> Option<HistoryAnswer> {
        let kept = self.kept.clone().lock_owned().await;
        let range = query.range(Moment::now().unix_s());
        // A task of its own, as in the agent: a client that leaves must not start the next reading.
        let answering = tokio::spawn(async move {
            let series = kept.as_ref()?.query(&query.series, range).await;
            series
                .inspect_err(|e| log::error("history_query_failed", e))
                .ok()
        });
        Some(HistoryAnswer::new(range, answering.await.ok()??))
    }

    /// Its disks and partitions now, or the last ones it gave.
    pub async fn block_devices(&self) -> Option<BlockDevices> {
        let mut blocks = self.blocks.lock().await;
        if !blocks
            .as_ref()
            .is_some_and(|(at, _)| at.elapsed() < INTERVAL)
            && let Ok(answer) = self.ask("/api/v1/block-devices").await
        {
            *blocks = Some((Instant::now(), answer));
        }
        blocks.as_ref().map(|(_, answer)| answer.clone())
    }

    /// Records what it says now, after what it recorded by itself while nobody asked.
    pub async fn follow(&self, now: Moment) {
        let Some(known) = self.status().await.filter(|known| known.age_s == 0) else {
            return;
        };
        let sample = sample_of(known.status);
        let agrees = (sample.unix_s - now.unix_s()).abs() <= CLOCK_AGREES_S;
        if !agrees || sample.clock_synchronised != Some(true) {
            return;
        }
        if let Err(error) = self.catch_up(sample.unix_s).await {
            // Without what is missing the sample waits too: the history only goes forward.
            log::error("machine_history_missing", &format!("{}: {error}", self.id));
            return;
        }
        self.record(&[sample]).await;
    }

    async fn catch_up(&self, until: i64) -> io::Result<()> {
        let oldest = until - REACH_S;
        let mut from = self.reached.lock().await.unwrap_or(oldest).max(oldest);
        if until - from <= GAP_S {
            return Ok(());
        }
        let known = self.ask::<Capabilities>("/api/v1/capabilities").await?;
        let Some(oldest) = known.history.and_then(|h| h.oldest_unix_s) else {
            return Ok(());
        };
        from = from.max(oldest - 1);
        loop {
            // Whole steps only: what is left over is the sample that asked for this.
            let points = ((until - from - 1) / STEP_S).min(i64::from(MAX_POINTS));
            if points < 1 {
                break;
            }
            let missed = self.missed(&known.series, from + 1, points).await?;
            self.record(&missed).await;
            from += points * STEP_S;
            *self.reached.lock().await = Some(from);
        }
        Ok(())
    }

    /// The samples it recorded in this many steps from `from` on, oldest first.
    async fn missed(&self, ids: &[SeriesId], from: i64, points: i64) -> io::Result<Vec<Sample>> {
        let mut samples: Vec<Sample> = (0..points)
            .map(|at| Sample {
                // The end of the step: from one sample on, the next is there.
                unix_s: from + (at + 1) * STEP_S - 1,
                clock_synchronised: Some(true),
                values: Vec::new(),
            })
            .collect();
        for some in ids.chunks(MAX_SERIES) {
            let path = history_path(some, from, points);
            let answer: HistoryAnswer = self.ask(&path).await?;
            for series in answer.series.into_iter().filter(|s| some.contains(&s.id)) {
                for (sample, value) in samples.iter_mut().zip(series.mean) {
                    let value = value.filter(|v| v.is_finite());
                    sample.values.extend(value.map(|v| (series.id.clone(), v)));
                }
            }
        }
        samples.retain(|sample| !sample.values.is_empty());
        Ok(samples)
    }

    async fn record(&self, samples: &[Sample]) {
        let mut reached = self.reached.lock().await;
        let mut kept = self.kept.lock().await;
        let Some(history) = kept.as_mut() else {
            return;
        };
        for sample in samples {
            // The same moment again, from an answer the machine held for a page.
            if reached.is_some_and(|reached| sample.unix_s <= reached) {
                continue;
            }
            if let Err(error) = history.append(sample).await {
                log::error("history_append_failed", &format!("{}: {error}", self.id));
            }
            *reached = Some(sample.unix_s);
        }
    }

    /// Before the hub stops.
    pub async fn flush(&self) {
        if let Some(history) = self.kept.lock().await.as_mut()
            && let Err(error) = history.flush().await
        {
            log::error("history_flush_failed", &format!("{}: {error}", self.id));
        }
    }
}

fn sample_of(status: Status) -> Sample {
    let time = status.time;
    let reading = Reading {
        machine: status.machine,
        clock_synchronised: time.clock_synchronised,
        cpu: status.cpu,
        memory: status.memory,
        disks: status.disks,
        network: status.network,
        temperatures: status.temperatures,
        ..Reading::default()
    };
    Sample {
        unix_s: time.unix_s,
        clock_synchronised: time.clock_synchronised,
        values: series::points(&reading, &status.plugins),
    }
}

/// Everything but letters, digits and `-_.` is written as `%XX`.
fn escaped(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.".contains(&b);
    let write = |b: u8| match plain(b) {
        true => char::from(b).to_string(),
        false => format!("%{b:02X}"),
    };
    text.bytes().map(write).collect()
}

fn history_path(ids: &[SeriesId], from: i64, points: i64) -> String {
    let to = from + points * STEP_S;
    let series = |id: &SeriesId| format!("&series={}", escaped(&id.to_string()));
    let series: String = ids.iter().map(series).collect();
    format!("/api/v1/history?from={from}&to={to}&points={points}{series}")
}

/// Asks a machine every 10 s, with or without a page open.
pub async fn follow_forever(remote: Arc<Remote>) {
    let mut ticks = tokio::time::interval(INTERVAL);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        remote.follow(Moment::now()).await;
    }
}

#[cfg(test)]
mod tests;
