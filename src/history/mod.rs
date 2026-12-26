//! Lot C: the history file.
//!
//! Contract with the agent (the levels, limit and rollback rules are in `docs/DESIGN.md`):
//! - [`History::open`] takes the directory and the limit from the settings and creates what it
//!   needs. On an error the agent runs without history.
//! - [`History::append`] gets one sample every 10 s. A sample whose `clock_synchronised` is not
//!   `Some(true)` must never reach the file. Writing in blocks every 5 minutes is decided here.
//! - [`History::query`] and [`History::raw`] see every appended sample, written or not.
//! - [`History::flush`] is called once, before the agent stops.
//!
//! The methods are `async` so that file work can move off the single thread with
//! `tokio::task::spawn_blocking`; their futures must be `Send`.
//!
//! The file format, recovery and the clock rules are in `docs/HISTORY.md`.

mod admitted;
mod block;
mod codec;
mod memory;
mod plain;
mod read;
mod segment;
mod store;

use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::api::{HistoryInfo, Range, SAMPLE_INTERVAL_S, Series};
use crate::config::HistorySettings;
use crate::series::SeriesId;
use admitted::Admitted;
use block::{Block, LEVELS};
use memory::Memory;
use read::View;
use store::{Disk, RealDisk, Store};

/// A sample this far behind the newest one, or less, is dropped. Further behind, the clock was
/// wrong and was set right: recording goes on, and the new figures win over the old ones.
const DROPPED_BEHIND_S: i64 = 300;

/// The figures of one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub unix_s: i64,
    pub clock_synchronised: Option<bool>,
    /// Only the figures that could be read.
    pub values: Vec<(SeriesId, f64)>,
}

#[derive(Debug)]
pub struct History {
    settings: HistorySettings,
    store: Arc<Mutex<Store>>,
    memory: Memory,
    admitted: Admitted,
    /// After a write failed, no other is tried before this time.
    retry_at: i64,
}

fn lock(store: &Mutex<Store>) -> MutexGuard<'_, Store> {
    // The store is consistent after every step, so a panic elsewhere does not spoil it.
    store.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs file work away from the only thread of the agent.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> io::Result<T> {
    let done = tokio::task::spawn_blocking(work).await;
    done.map_err(io::Error::other)
}

fn not_recorded(time: i64, newest: i64) -> io::Error {
    let message = format!("sample at {time} not recorded: not after the newest one, at {newest}");
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

/// Writes the blocks in order, and gives back those from the first failure on.
fn write_blocks(store: &mut Store, mut blocks: [Block; 4]) -> (io::Result<()>, [Block; 4]) {
    let now = blocks[0].span().map(|span| span.1);
    for level in 0..LEVELS.len() {
        if let Err(error) = store.write(level, &blocks[level]) {
            return (Err(error), blocks);
        }
        blocks[level] = Block::default();
    }
    let expired = now.map_or(Ok(()), |now| store.expire(now));
    (expired, blocks)
}

impl History {
    pub fn open(settings: &HistorySettings) -> io::Result<History> {
        History::open_on(settings, Box::new(RealDisk))
    }

    fn open_on(settings: &HistorySettings, disk: Box<dyn Disk>) -> io::Result<History> {
        let store = Store::open(&settings.dir, settings.limit_bytes, disk)?;
        let mut memory = Memory::new();
        memory.recover(&store)?;
        Ok(History {
            settings: settings.clone(),
            store: Arc::new(Mutex::new(store)),
            memory,
            admitted: Admitted::default(),
            retry_at: i64::MIN,
        })
    }

    /// Takes one sample. An error means that a synchronised sample was not kept, or that the file
    /// could not be written; then the sample is kept in memory and written by a later call.
    pub async fn append(&mut self, sample: &Sample) -> io::Result<()> {
        let time = sample.unix_s;
        let values = self.admitted.only(&sample.values);
        if sample.clock_synchronised != Some(true) {
            self.memory.hold(time, &values);
            return Ok(());
        }
        self.memory.unsynced = Block::default();
        let anew = if self.went_back(time)? {
            self.start_anew().await
        } else {
            Ok(())
        };
        self.memory.record(time, &values);
        let waited = self.memory.pending.span().map(|(first, _)| time - first);
        let next = |w| w + i64::from(SAMPLE_INTERVAL_S) >= LEVELS[0].write_every_s;
        if waited.is_some_and(next) && time >= self.retry_at {
            self.write(false).await?;
        }
        anew
    }

    /// Says if the clock was set back since the newest sample. An error for a sample that is
    /// not to be recorded: its time is taken, or only just behind.
    fn went_back(&self, time: i64) -> io::Result<bool> {
        match self.memory.newest.filter(|newest| time <= *newest) {
            Some(newest) if newest - time <= DROPPED_BEHIND_S => Err(not_recorded(time, newest)),
            behind => Ok(behind.is_some()),
        }
    }

    /// Writes what is of the old time, so that the new one starts with nothing in memory.
    async fn start_anew(&mut self) -> io::Result<()> {
        self.memory.close_all();
        let written = self.write(true).await;
        // What could not be written cannot precede the new time.
        self.memory.take_due(true);
        self.retry_at = i64::MIN;
        written
    }

    async fn write(&mut self, everything: bool) -> io::Result<()> {
        let blocks = self.memory.take_due(everything);
        if blocks.iter().all(|block| block.span().is_none()) {
            return Ok(());
        }
        let store = Arc::clone(&self.store);
        let (result, rest) = blocking(move || write_blocks(&mut lock(&store), blocks)).await?;
        self.memory.put_back(rest);
        if result.is_err() {
            let newest = self.memory.newest.unwrap_or(0);
            self.retry_at = newest.saturating_add(LEVELS[0].write_every_s);
        }
        result
    }

    pub async fn flush(&mut self) -> io::Result<()> {
        self.write(true).await
    }

    /// The files and the points in memory of these series, at this moment.
    fn view(&self, ids: &[SeriesId]) -> View {
        let store = lock(&self.store);
        let mut view = View {
            files: std::array::from_fn(|level| store.written(level)),
            unsynced: self.memory.unsynced.only(ids),
            ..View::default()
        };
        view.memory[0] = self.memory.pending.only(ids);
        for (level, rollup) in self.memory.rollups.iter().enumerate() {
            view.memory[level + 1] = rollup.unwritten(ids);
        }
        view
    }

    /// One series per id, in the order asked, each with `range.points` values per column.
    pub async fn query(&self, ids: &[SeriesId], range: Range) -> io::Result<Vec<Series>> {
        let (view, ids) = (self.view(ids), ids.to_vec());
        blocking(move || read::query(&view, &ids, range)).await?
    }

    /// The samples of one series with `from_unix_s <= time < to_unix_s`, oldest first, as
    /// recorded. The daily sums use it; it is only asked for the last two days.
    pub async fn raw(
        &self,
        id: &SeriesId,
        from_unix_s: i64,
        to_unix_s: i64,
    ) -> io::Result<Vec<(i64, f64)>> {
        let (view, id) = (self.view(std::slice::from_ref(id)), id.clone());
        blocking(move || read::raw(&view, &id, from_unix_s, to_unix_s)).await?
    }

    /// The time of the newest sample recorded.
    pub fn newest_unix_s(&self) -> Option<i64> {
        self.memory.newest
    }

    pub fn info(&self) -> HistoryInfo {
        let store = lock(&self.store);
        let in_memory = self.memory.pending.span().map(|span| span.0);
        HistoryInfo {
            limit_bytes: self.settings.limit_bytes,
            used_bytes: Some(store.used_bytes()),
            oldest_unix_s: store.oldest_unix_s().into_iter().chain(in_memory).min(),
        }
    }
}

#[cfg(test)]
pub(crate) mod fakes;
#[cfg(test)]
mod tests;
