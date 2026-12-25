//! What is in memory: the samples not yet written, and the coarser points being made of them.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;

use super::block::{Block, LEVELS, Stat, decode, read_names};
use super::segment::{NAMES, POINTS, records};
use super::store::{Store, Written};
use crate::series::SeriesId;

/// The most rows of each level kept while they cannot be written.
const MOST_ROWS: [usize; 4] = [360, 240, 96, 96];
/// The unsynchronised samples kept in memory: one hour.
const MOST_UNSYNCED: usize = 360;

#[derive(Debug, Clone, Copy)]
struct Sum {
    total: f64,
    count: u32,
    min: f64,
    max: f64,
}

impl Sum {
    fn of(value: f64) -> Sum {
        Sum {
            total: value,
            count: 1,
            min: value,
            max: value,
        }
    }

    fn add(&mut self, value: f64) {
        self.total += value;
        self.count += 1;
        (self.min, self.max) = (self.min.min(value), self.max.max(value));
    }
}

/// The points of one coarser level: the one being added up, then those waiting to be written.
#[derive(Debug)]
pub struct Rollup {
    bucket_s: i64,
    open: Option<i64>,
    sums: BTreeMap<SeriesId, Sum>,
    pub pending: Block,
    /// Samples before this time are already in a written point.
    done_until: i64,
}

impl Rollup {
    fn new(bucket_s: i64) -> Rollup {
        Rollup {
            bucket_s,
            open: None,
            sums: BTreeMap::new(),
            pending: Block::default(),
            done_until: i64::MIN,
        }
    }

    fn add<'a>(&mut self, time: i64, values: impl IntoIterator<Item = (&'a SeriesId, f64)>) {
        let start = time - time.rem_euclid(self.bucket_s);
        if start < self.done_until {
            return;
        }
        if self.open != Some(start) {
            self.close();
            self.open = Some(start);
        }
        for (id, value) in values {
            match self.sums.get_mut(id) {
                Some(sum) => sum.add(value),
                None => {
                    self.sums.insert(id.clone(), Sum::of(value));
                }
            }
        }
    }

    fn open_stats(&self) -> impl Iterator<Item = (&SeriesId, Stat)> {
        self.sums.iter().map(|(id, sum)| {
            let stat = Stat {
                mean: sum.total / f64::from(sum.count),
                min: sum.min,
                max: sum.max,
                count: sum.count,
            };
            (id, stat)
        })
    }

    /// Ends the point being added up.
    fn close(&mut self) {
        let Some(start) = self.open.take() else {
            return;
        };
        let mut pending = std::mem::take(&mut self.pending);
        pending.push(start, self.open_stats());
        self.pending = pending;
        self.sums.clear();
    }

    /// The points not yet written, the open one among them, of these series.
    pub fn unwritten(&self, ids: &[SeriesId]) -> Block {
        let mut block = self.pending.only(ids);
        if let Some(start) = self.open {
            let wanted = self.open_stats().filter(|(id, _)| ids.contains(id));
            block.push(start, wanted);
        }
        block
    }
}

#[derive(Debug)]
pub struct Memory {
    pub pending: Block,
    pub rollups: [Rollup; 3],
    pub unsynced: Block,
    /// The time of the newest sample recorded.
    pub newest: Option<i64>,
}

fn finite(values: &[(SeriesId, f64)]) -> impl Iterator<Item = (&SeriesId, f64)> {
    let all = values.iter().map(|(id, value)| (id, *value));
    all.filter(|(_, value)| value.is_finite())
}

/// The rows of one record, with the names its file has given so far.
fn rows(payload: &[u8], names: &HashMap<u32, SeriesId>) -> BTreeMap<i64, Vec<(SeriesId, f64)>> {
    let mut rows: BTreeMap<i64, Vec<(SeriesId, f64)>> = BTreeMap::new();
    let known = |number| names.contains_key(&number).then_some(number);
    // Bytes that are not a block give no rows, like a damaged record.
    let _ = decode(payload, 0, known, |number, time, stat| {
        let row = rows.entry(time).or_default();
        row.push((names[&number].clone(), stat.mean));
    });
    rows
}

/// The files of the samples since the clock last went back, oldest first.
fn timeline(mut newest_first: Vec<Written>) -> Vec<Written> {
    let breaks = |pair: &[Written]| pair[1].span.1 >= pair[0].span.0;
    if let Some(at) = newest_first.windows(2).position(breaks) {
        newest_first.truncate(at + 1);
    }
    newest_first.reverse();
    newest_first
}

impl Memory {
    pub fn new() -> Memory {
        Memory {
            pending: Block::default(),
            rollups: [1, 2, 3].map(|level: usize| Rollup::new(LEVELS[level].bucket_s)),
            unsynced: Block::default(),
            newest: None,
        }
    }

    /// Keeps a sample of an unsynchronised clock, which never reaches a file.
    pub fn hold(&mut self, time: i64, values: &[(SeriesId, f64)]) {
        let stats = finite(values).map(|(id, value)| (id, Stat::of(value)));
        self.unsynced.push(time, stats);
        self.unsynced.keep_newest(MOST_UNSYNCED);
    }

    pub fn record(&mut self, time: i64, values: &[(SeriesId, f64)]) {
        let stats = finite(values).map(|(id, value)| (id, Stat::of(value)));
        self.pending.push(time, stats);
        for rollup in &mut self.rollups {
            rollup.add(time, finite(values));
        }
        self.newest = Some(time);
    }

    /// The clock went back: what was being added up ends here, and time starts anew.
    pub fn close_all(&mut self) {
        for rollup in &mut self.rollups {
            rollup.close();
            rollup.done_until = i64::MIN;
        }
        self.newest = None;
    }

    /// Takes the blocks to write: the samples, and each coarser level that has waited its time
    /// (all of them when `everything`).
    pub fn take_due(&mut self, everything: bool) -> [Block; 4] {
        let mut due: [Block; 4] = Default::default();
        due[0] = std::mem::take(&mut self.pending);
        for (index, rollup) in self.rollups.iter_mut().enumerate() {
            let level = LEVELS[index + 1];
            let waited = rollup.pending.span();
            let waited = waited.map(|(first, last)| last - first + level.bucket_s);
            if everything || waited.is_some_and(|w| w >= level.write_every_s) {
                due[index + 1] = std::mem::take(&mut rollup.pending);
            }
        }
        due
    }

    /// Keeps the blocks that could not be written, up to a bound, for the next try.
    pub fn put_back(&mut self, blocks: [Block; 4]) {
        let pending = self.rollups.iter_mut().map(|r| &mut r.pending);
        let slots = std::iter::once(&mut self.pending).chain(pending);
        for ((slot, block), most) in slots.zip(blocks).zip(MOST_ROWS) {
            if block.span().is_some() {
                *slot = block;
                slot.keep_newest(most);
            }
        }
    }

    /// Rebuilds from the samples on disk the coarser points that were not written yet.
    pub fn recover(&mut self, store: &Store) -> io::Result<()> {
        let samples = timeline(store.written(0));
        let Some(oldest) = samples.first().map(|f| f.span.0) else {
            return Ok(());
        };
        let newest = samples.last().map_or(oldest, |f| f.span.1);
        for (index, rollup) in self.rollups.iter_mut().enumerate() {
            let written = store.written(index + 1);
            let last = written.first().map(|f| f.span.1);
            // A point later than every sample is from before the clock went back.
            let last = last.filter(|last| *last <= newest);
            let done = last.map_or(oldest, |last| last + rollup.bucket_s);
            rollup.done_until = done - done.rem_euclid(rollup.bucket_s);
        }
        let from = self.rollups.iter().map(|r| r.done_until).min();
        self.replay(&samples, from.unwrap_or(oldest))?;
        self.newest = Some(newest);
        Ok(())
    }

    fn replay(&mut self, samples: &[Written], from: i64) -> io::Result<()> {
        for file in samples.iter().filter(|f| f.span.1 >= from) {
            let bytes = fs::read(&file.path)?;
            let mut names = HashMap::new();
            for found in records(&bytes).filter(|r| r.intact()) {
                if found.kind == NAMES {
                    names.extend(read_names(found.payload));
                } else if found.kind == POINTS && found.last >= from {
                    for (time, values) in rows(found.payload, &names) {
                        for rollup in &mut self.rollups {
                            rollup.add(time, finite(&values));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
