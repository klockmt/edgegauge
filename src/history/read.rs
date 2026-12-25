//! Reading: from the files and from what is still in memory, at the level that suits the question.

use std::collections::HashMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use super::block::{Block, LEVELS, Stat, decode, read_names};
use super::segment::{NAMES, POINTS, records};
use super::store::Written;
use crate::api::{Range, Series};
use crate::series::SeriesId;

/// What a query sees, taken at one moment.
#[derive(Debug, Default)]
pub struct View {
    /// Points not yet written, per level.
    pub memory: [Block; 4],
    /// Per level, the file started last first.
    pub files: [Vec<Written>; 4],
    /// Samples of a clock that is not synchronised. They only show where nothing else does.
    pub unsynced: Block,
}

impl View {
    fn oldest(&self, level: usize) -> i64 {
        let in_memory = self.memory[level].span().map(|span| span.0);
        let in_files = self.files[level].iter().map(|f| f.span.0);
        in_files.chain(in_memory).min().unwrap_or(i64::MAX)
    }
}

/// Times from `0` up to, and without, `1`.
type Window = (i64, i64);

fn visit_block(block: &Block, ids: &[SeriesId], mut visit: impl FnMut(usize, i64, Stat)) {
    for (slot, id) in ids.iter().enumerate() {
        for &(row, stat) in block.series.get(id).into_iter().flatten() {
            visit(slot, block.times[row as usize], stat);
        }
    }
}

fn visit_file(
    bytes: &[u8],
    level: usize,
    ids: &[SeriesId],
    window: Window,
    mut visit: impl FnMut(usize, i64, Stat),
) {
    let mut slots = HashMap::new();
    for found in records(bytes) {
        if found.kind == NAMES && found.intact() {
            let wanted = |id: &SeriesId| ids.iter().position(|w| w == id);
            let named = read_names(found.payload).into_iter();
            slots.extend(named.filter_map(|(number, id)| Some((number, wanted(&id)?))));
        }
        let overlaps = found.last >= window.0 && found.first < window.1;
        if found.kind == POINTS && overlaps && found.intact() {
            let slot = |number| slots.get(&number).copied();
            // Bytes that are not a block give no points, like a damaged record.
            let _ = decode(found.payload, level, slot, &mut visit);
        }
    }
}

/// A point shows if it is in the window and nothing written later covers its time.
fn shows(time: i64, window: Window, covered: &[(i64, i64)]) -> bool {
    let newer = covered.iter().any(|s| (s.0..=s.1).contains(&time));
    !newer && (window.0..window.1).contains(&time)
}

/// The bytes of a file, unless it was removed for the limit since the view was taken.
fn read_if_there(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Visits the points of one level in the window. Where a later writing covers a time (after the
/// clock went back), the earlier one is passed over.
fn scan(
    view: &View,
    level: usize,
    ids: &[SeriesId],
    window: Window,
    mut visit: impl FnMut(usize, i64, Stat),
) -> io::Result<()> {
    let mut keep = |covered: &[(i64, i64)], slot, time, stat| {
        if shows(time, window, covered) {
            visit(slot, time, stat);
        }
    };
    let memory = &view.memory[level];
    visit_block(memory, ids, |s, t, p| keep(&[], s, t, p));
    let mut covered: Vec<(i64, i64)> = memory.spans(LEVELS[level].bucket_s).collect();
    for file in &view.files[level] {
        let overlaps = file.span.1 >= window.0 && file.span.0 < window.1;
        if overlaps && let Some(bytes) = read_if_there(&file.path)? {
            let each = |s, t, p| keep(&covered, s, t, p);
            visit_file(&bytes, level, ids, window, each);
        }
        covered.push(file.span);
    }
    Ok(())
}

/// One point of an answer being added up. Only one level fills it.
#[derive(Debug, Clone, Copy, Default)]
struct Cell {
    sum: f64,
    count: u64,
    min: f64,
    max: f64,
    level: usize,
}

impl Cell {
    fn add(&mut self, stat: Stat, level: usize) {
        if self.count == 0 {
            (self.min, self.max, self.level) = (stat.min, stat.max, level);
        }
        if self.level != level {
            return;
        }
        self.sum += stat.mean * f64::from(stat.count);
        self.count += u64::from(stat.count);
        self.min = self.min.min(stat.min);
        self.max = self.max.max(stat.max);
    }
}

/// The points of an answer that a point of `bucket_s` seconds from `time` belongs to.
fn points_of(time: i64, bucket_s: i64, range: Range) -> std::ops::Range<usize> {
    let (step, points) = (i64::from(range.step_s), i64::from(range.points));
    let offset = time - range.from_unix_s;
    let (start, end) = if bucket_s <= step {
        let point = offset.div_euclid(step);
        (point, point + i64::from(offset >= 0))
    } else {
        // Longer than a step: every point that starts inside it, so that none is left empty.
        let after = |o: i64| (o + step - 1).div_euclid(step);
        (after(offset), after(offset + bucket_s))
    };
    start.clamp(0, points) as usize..end.clamp(0, points) as usize
}

fn column(cells: &[Cell], figure: fn(&Cell) -> f64) -> Vec<Option<f64>> {
    let of = |c: &Cell| (c.count > 0).then(|| figure(c));
    cells.iter().map(of).collect()
}

fn answer(id: &SeriesId, cells: &[Cell]) -> Series {
    Series {
        id: id.clone(),
        mean: column(cells, |c| c.sum / c.count as f64),
        min: column(cells, |c| c.min),
        max: column(cells, |c| c.max),
    }
}

/// The points of every id over a range, being added up.
struct Grid {
    range: Range,
    cells: Vec<Cell>,
}

impl Grid {
    /// `level` is the index in [`LEVELS`], or past it for the unsynchronised samples.
    fn add(&mut self, slot: usize, time: i64, stat: Stat, level: usize) {
        let bucket_s = LEVELS.get(level).unwrap_or(&LEVELS[0]).bucket_s;
        for point in points_of(time, bucket_s, self.range) {
            self.cells[slot * self.range.points as usize + point].add(stat, level);
        }
    }
}

/// The cells of every id over the range: the coarsest level no coarser than a step, then the
/// coarser ones for what is older than that level still holds.
fn gather(view: &View, ids: &[SeriesId], range: Range) -> io::Result<Vec<Cell>> {
    let cells = vec![Cell::default(); ids.len() * range.points as usize];
    let mut grid = Grid { range, cells };
    let step = i64::from(range.step_s);
    let base = LEVELS.iter().rposition(|l| l.bucket_s <= step).unwrap_or(0);
    let mut until = range.from_unix_s + step * i64::from(range.points);
    for (level, shape) in LEVELS.iter().enumerate().skip(base) {
        if until <= range.from_unix_s {
            break;
        }
        let window = (range.from_unix_s - shape.bucket_s + 1, until);
        scan(view, level, ids, window, |s, t, p| grid.add(s, t, p, level))?;
        until = until.min(view.oldest(level));
    }
    // A level of its own, after the last: unsynchronised samples fill only what stayed empty.
    visit_block(&view.unsynced, ids, |s, t, p| {
        grid.add(s, t, p, LEVELS.len())
    });
    Ok(grid.cells)
}

/// One series per id, in the order asked.
pub fn query(view: &View, ids: &[SeriesId], range: Range) -> io::Result<Vec<Series>> {
    let mut unique: Vec<SeriesId> = ids.to_vec();
    unique.sort();
    unique.dedup();
    let cells = gather(view, &unique, range)?;
    let points = range.points as usize;
    let of = |id: &SeriesId| {
        let slot = unique.binary_search(id).unwrap_or_default();
        answer(id, &cells[slot * points..(slot + 1) * points])
    };
    Ok(ids.iter().map(of).collect())
}

/// The samples of one series with `from <= time < to`, oldest first, as recorded.
pub fn raw(view: &View, id: &SeriesId, from: i64, to: i64) -> io::Result<Vec<(i64, f64)>> {
    let ids = std::slice::from_ref(id);
    let mut all = Vec::new();
    scan(view, 0, ids, (from, to), |_, time, stat| {
        all.push((time, stat.mean))
    })?;
    all.sort_by_key(|sample| sample.0);
    let recorded = all.first().zip(all.last()).map(|(a, b)| a.0..=b.0);
    visit_block(&view.unsynced, ids, |_, time, stat| {
        if (from..to).contains(&time) && !recorded.as_ref().is_some_and(|r| r.contains(&time)) {
            all.push((time, stat.mean));
        }
    });
    all.sort_by_key(|sample| sample.0);
    Ok(all)
}

#[cfg(test)]
mod tests;
