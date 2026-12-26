//! Points in memory and as bytes: a block is the rows of one level, column by series.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use super::codec::{Cursor, get_column, put_column, put_varint};
use crate::series::SeriesId;

/// The history's levels, finest first. Level 0 holds the samples as they are.
#[derive(Debug, Clone, Copy)]
pub struct Level {
    /// The seconds one point covers.
    pub bucket_s: i64,
    /// The age at which a file is removed; the last level keeps everything.
    pub kept_s: Option<i64>,
    /// The longest time one file spans.
    pub file_span_s: i64,
    /// Closed points are written once they span this long.
    pub write_every_s: i64,
}

const DAY: i64 = 86_400;
/// Points further apart than their own length and this have a gap between them. No file holds a
/// gap, so that a file's span says which times it speaks for.
pub const LONGEST_GAP_S: i64 = 300;

pub const LEVELS: [Level; 4] = [
    level(10, Some(7 * DAY), DAY, 300),
    level(60, Some(30 * DAY), 5 * DAY, 3_600),
    level(900, Some(365 * DAY), 30 * DAY, DAY / 4),
    level(3_600, None, 90 * DAY, DAY),
];

/// The time a level's points are told apart by: the start of the stretch of its length that they
/// fall in. Level 0 keeps every sample, each at its own time.
pub fn start_of(level: usize, time: i64) -> i64 {
    if level == 0 {
        time
    } else {
        time - time.rem_euclid(LEVELS[level].bucket_s)
    }
}

const fn level(bucket_s: i64, kept_s: Option<i64>, file_span_s: i64, write_every_s: i64) -> Level {
    Level {
        bucket_s,
        kept_s,
        file_span_s,
        write_every_s,
    }
}

/// One point of one series. A sample of level 0 counts once and has all three figures equal.
///
/// The time of its row is that of its first sample; a coarser point never holds a pause.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stat {
    pub mean: f64,
    pub min: f64,
    pub max: f64,
    pub count: u32,
    /// The seconds from the first sample to the last: the point speaks for nothing else.
    pub span_s: u32,
}

impl Stat {
    pub fn of(value: f64) -> Stat {
        Stat {
            mean: value,
            min: value,
            max: value,
            count: 1,
            span_s: 0,
        }
    }
}

/// Rows in time order, each series listing the rows it has a point in.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Block {
    pub times: Vec<i64>,
    pub series: BTreeMap<SeriesId, Vec<(u32, Stat)>>,
}

impl Block {
    /// Adds a row. A series named twice keeps its first point.
    pub fn push<'a>(&mut self, time: i64, points: impl IntoIterator<Item = (&'a SeriesId, Stat)>) {
        let row = self.times.len() as u32;
        self.times.push(time);
        for (id, stat) in points {
            match self.series.get_mut(id) {
                Some(column) if column.last().is_some_and(|(r, _)| *r == row) => {}
                Some(column) => column.push((row, stat)),
                None => {
                    self.series.insert(id.clone(), vec![(row, stat)]);
                }
            }
        }
    }

    /// How many points all the series have together.
    pub fn points(&self) -> usize {
        self.series.values().map(Vec::len).sum()
    }

    /// The first and last time, if there is any row.
    pub fn span(&self) -> Option<(i64, i64)> {
        Some((*self.times.first()?, *self.times.last()?))
    }

    /// The rows in runs without a gap, for points of `bucket_s` seconds.
    pub fn runs(&self, bucket_s: i64) -> Vec<Range<usize>> {
        let gap = |i: &usize| self.times[*i] - self.times[*i - 1] > bucket_s + LONGEST_GAP_S;
        let breaks: Vec<usize> = (1..self.times.len()).filter(gap).collect();
        let starts = std::iter::once(0).chain(breaks.iter().copied());
        let ends = breaks.iter().copied().chain([self.times.len()]);
        let runs = starts.zip(ends).map(|(start, end)| start..end);
        runs.filter(|run| !run.is_empty()).collect()
    }

    /// The times each run speaks for.
    pub fn spans(&self, bucket_s: i64) -> impl Iterator<Item = (i64, i64)> {
        let runs = self.runs(bucket_s).into_iter();
        runs.map(|run| (self.times[run.start], self.times[run.end - 1]))
    }

    /// A copy with only these rows.
    pub fn rows(&self, run: Range<usize>) -> Block {
        let inside = |(row, _): &&(u32, Stat)| run.contains(&(*row as usize));
        let moved = |&(row, stat): &(u32, Stat)| (row - run.start as u32, stat);
        let column = |(id, points): (&SeriesId, &Vec<(u32, Stat)>)| {
            let kept: Vec<_> = points.iter().filter(inside).map(moved).collect();
            (!kept.is_empty()).then(|| (id.clone(), kept))
        };
        Block {
            times: self.times[run.clone()].to_vec(),
            series: self.series.iter().filter_map(column).collect(),
        }
    }

    /// Drops the oldest rows so that at most `rows` stay.
    pub fn keep_newest(&mut self, rows: usize) {
        let dropped = self.times.len().saturating_sub(rows) as u32;
        if dropped == 0 {
            return;
        }
        self.times.drain(..dropped as usize);
        self.series.retain(|_, column| {
            column.retain(|(row, _)| *row >= dropped);
            column.iter_mut().for_each(|(row, _)| *row -= dropped);
            !column.is_empty()
        });
    }

    /// A copy with only these series.
    pub fn only(&self, ids: &[SeriesId]) -> Block {
        let column = |id: &SeriesId| Some((id.clone(), self.series.get(id)?.clone()));
        Block {
            times: self.times.clone(),
            series: ids.iter().filter_map(column).collect(),
        }
    }
}

/// Numbers the series of a block that have none in `numbers` yet, and gives their names as bytes.
pub fn new_names(block: &Block, numbers: &mut HashMap<SeriesId, u32>) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for id in block.series.keys() {
        if numbers.contains_key(id) {
            continue;
        }
        let number = numbers.len() as u32;
        numbers.insert(id.clone(), number);
        let name = id.to_string();
        put_varint(&mut out, u64::from(number));
        put_varint(&mut out, name.len() as u64);
        out.extend_from_slice(name.as_bytes());
    }
    (!out.is_empty()).then_some(out)
}

/// The names of a [`new_names`]. A name this version does not know is left out.
pub fn read_names(payload: &[u8]) -> Vec<(u32, SeriesId)> {
    let known = |(number, id): (u32, Option<SeriesId>)| Some((number, id?));
    all_names(payload).into_iter().filter_map(known).collect()
}

/// The same with `None` for a name this version does not know.
pub fn all_names(payload: &[u8]) -> Vec<(u32, Option<SeriesId>)> {
    let mut input = Cursor(payload);
    let mut next = || {
        let number = input.varint()? as u32;
        let length = input.varint()? as usize;
        let text = std::str::from_utf8(input.take(length)?).ok()?;
        Some((number, text.parse::<SeriesId>().ok()))
    };
    std::iter::from_fn(&mut next).collect()
}

/// Which of the rows have a point.
fn bitmap(column: &[(u32, Stat)], rows: usize) -> Vec<u8> {
    let mut present = vec![0u8; rows.div_ceil(8)];
    for (row, _) in column {
        present[*row as usize / 8] |= 1 << (row % 8);
    }
    present
}

/// One series: its points, the bitmap of their rows when some are missing, and the columns.
fn encode_series(column: &[(u32, Stat)], rows: usize, level: usize, exact: bool) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint(&mut out, column.len() as u64);
    if column.len() < rows {
        out.extend(bitmap(column, rows));
    }
    let mut put = |figure: fn(&Stat) -> f64| {
        let values: Vec<f64> = column.iter().map(|(_, stat)| figure(stat)).collect();
        put_column(&mut out, &values, exact);
    };
    if level > 0 {
        put(|s| f64::from(s.count));
    }
    put(|s| s.mean);
    if level > 0 {
        put(|s| s.min);
        put(|s| s.max);
        put(|s| f64::from(s.span_s));
    }
    out
}

/// The points of a block; every series must be in `numbers`. The samples of plugin figures are kept
/// to the last bit, as the daily sums are made from them; the rest is rounded (`codec`).
pub fn encode(block: &Block, level: usize, numbers: &HashMap<SeriesId, u32>) -> Vec<u8> {
    let mut out = Vec::new();
    let rows = block.times.len();
    put_varint(&mut out, rows as u64);
    let times: Vec<f64> = block.times.iter().map(|t| *t as f64).collect();
    put_column(&mut out, &times, false);
    put_varint(&mut out, block.series.len() as u64);
    for (id, column) in &block.series {
        let exact = level == 0 && matches!(id, SeriesId::Plugin { .. });
        let body = encode_series(column, rows, level, exact);
        put_varint(&mut out, u64::from(numbers[id]));
        put_varint(&mut out, body.len() as u64);
        out.extend(body);
    }
    out
}

fn read_rows(input: &mut Cursor, count: usize, rows: usize) -> Option<Vec<usize>> {
    if count >= rows {
        return (count == rows).then(|| (0..rows).collect());
    }
    let present = input.take(rows.div_ceil(8))?;
    let set = |row: &usize| present[row / 8] & (1 << (row % 8)) != 0;
    let found: Vec<usize> = (0..rows).filter(set).collect();
    (found.len() == count).then_some(found)
}

fn decode_series(body: &[u8], times: &[i64], level: usize) -> Option<Vec<(i64, Stat)>> {
    let mut input = Cursor(body);
    let count = input.varint()? as usize;
    let rows = read_rows(&mut input, count, times.len())?;
    let mut column = || get_column(&mut input, count);
    let points = if level == 0 {
        column()?.into_iter().map(Stat::of).collect()
    } else {
        let (counts, means) = (column()?, column()?);
        let (mins, maxs, spans) = (column()?, column()?, column()?);
        let stat = |i: usize| Stat {
            count: counts[i] as u32,
            span_s: spans[i] as u32,
            mean: means[i],
            min: mins[i],
            max: maxs[i],
        };
        (0..count).map(stat).collect::<Vec<_>>()
    };
    Some(rows.into_iter().map(|r| times[r]).zip(points).collect())
}

/// More rows than any block has: a longer one is not a block.
const MOST_ROWS: usize = 1 << 16;

fn read_times(input: &mut Cursor) -> Option<Vec<i64>> {
    let rows = input.varint()? as usize;
    if rows > MOST_ROWS {
        return None;
    }
    let times = get_column(input, rows)?;
    Some(times.into_iter().map(|t| t as i64).collect())
}

/// Visits the points of the series `wanted` gives a key, skipping the others unread.
/// `None` if the bytes are not a block.
pub fn decode<K: Copy>(
    payload: &[u8],
    level: usize,
    wanted: impl Fn(u32) -> Option<K>,
    mut visit: impl FnMut(K, i64, Stat),
) -> Option<()> {
    let mut input = Cursor(payload);
    let times = read_times(&mut input)?;
    for _ in 0..input.varint()? {
        let number = input.varint()? as u32;
        let length = input.varint()? as usize;
        let body = input.take(length)?;
        let Some(key) = wanted(number) else { continue };
        for (time, stat) in decode_series(body, &times, level)? {
            visit(key, time, stat);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests;
