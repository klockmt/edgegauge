//! The history's directory: one agent at a time, appending to files, the limit and old age.
//!
//! A file is only ever appended to or removed whole, never rewritten.

use std::collections::HashMap;
use std::fmt;
use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::block::{Block, LEVELS, LONGEST_GAP_S, all_names, encode, new_names, start_of};
use super::plain;
use super::segment::{self, Header, NAMES, POINTS, file_header, record, records};
use crate::series::SeriesId;

const LOCK_NAME: &str = "lock";
/// The size a file grows to is this share of the limit, within [`FILE_CAP`].
const FILES_IN_LIMIT: u64 = 32;
const FILE_CAP: (u64, u64) = (64 << 10, 512 << 10);

/// The writing of files, apart so that tests can fill the disk up.
pub trait Disk: Send + fmt::Debug {
    /// Appends to a file, creating it when `new`, and makes the bytes durable. After an error the
    /// file is as it was.
    fn append(&self, path: &Path, bytes: &[u8], new: bool) -> io::Result<()>;
}

#[derive(Debug)]
pub struct RealDisk;

impl Disk for RealDisk {
    fn append(&self, path: &Path, bytes: &[u8], new: bool) -> io::Result<()> {
        let mut options = OpenOptions::new();
        options.append(true).create_new(new).mode(0o600);
        let mut file = plain::open(&mut options, path)?;
        let length = file.metadata()?.len();
        let written = file.write_all(bytes).and_then(|()| file.sync_data());
        if written.is_err() {
            // The first error is the one worth reporting.
            let _ = if new {
                fs::remove_file(path)
            } else {
                file.set_len(length)
            };
        } else if new && let Some(dir) = path.parent() {
            File::open(dir)?.sync_all()?;
        }
        written
    }
}

/// One history file.
#[derive(Debug, Clone)]
struct Segment {
    seq: u64,
    level: usize,
    size: u64,
    /// The times of its first and last point, if this version can read any.
    span: Option<(i64, i64)>,
    /// Written by a later version.
    newer: bool,
    changed_unix_s: i64,
}

impl Segment {
    /// The time of its newest data, as well as it can be told.
    fn end(&self) -> i64 {
        self.span.map_or(self.changed_unix_s, |span| span.1)
    }
}

/// The file of a level that is still being appended to.
#[derive(Debug, Clone)]
struct Active {
    seq: u64,
    numbers: HashMap<SeriesId, u32>,
}

/// One append, ready to be made.
struct Plan {
    seq: u64,
    new: bool,
    bytes: Vec<u8>,
    numbers: HashMap<SeriesId, u32>,
}

/// A readable file and the times it spans.
#[derive(Debug, Clone)]
pub struct Written {
    pub path: PathBuf,
    pub span: (i64, i64),
}

#[derive(Debug)]
pub struct Store {
    dir: PathBuf,
    limit: u64,
    disk: Box<dyn Disk>,
    /// Held for as long as the store lives.
    _lock: Lock,
    /// In the order they were started.
    segments: Vec<Segment>,
    /// Bytes of files that are not the history's: they count, and are left alone.
    other_bytes: u64,
    next_seq: u64,
    active: [Option<Active>; 4],
}

/// The lock on the directory, unlocked by hand: a child being started holds a copy of the
/// descriptor until it execs, and closing only ours would leave the lock taken until then.
#[derive(Debug)]
struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        // Nothing to do about a failure: closing the file is all that is left.
        let _ = self.0.unlock();
    }
}

fn lock(dir: &Path) -> io::Result<Lock> {
    let mut options = OpenOptions::new();
    options.create(true).write(true).truncate(false).mode(0o600);
    let file = plain::open(&mut options, &dir.join(LOCK_NAME))?;
    file.try_lock().map_err(|error| match error {
        TryLockError::WouldBlock => {
            io::Error::new(ErrorKind::ResourceBusy, "another agent holds the history")
        }
        TryLockError::Error(error) => error,
    })?;
    Ok(Lock(file))
}

fn file_name(seq: u64, level: usize) -> String {
    format!("s{seq:010}-l{level}.egh")
}

/// The sequence number and level in a history file's name. Kept by every later version.
fn parse_name(name: &str) -> Option<(u64, usize)> {
    let (seq, level) = name
        .strip_prefix('s')?
        .strip_suffix(".egh")?
        .split_once("-l")?;
    Some((seq.parse().ok()?, level.parse().ok()?))
}

fn points_span(bytes: &[u8]) -> Option<(i64, i64)> {
    let spans = records(bytes).filter(|r| r.kind == POINTS && r.intact());
    spans
        .map(|r| (r.first, r.last))
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

fn describe(path: &Path, (seq, level): (u64, usize)) -> io::Result<Segment> {
    let meta = fs::metadata(path)?;
    let bytes = plain::read(path)?;
    let header = segment::header(&bytes);
    let readable = header == Header::Ours { level } && level < LEVELS.len();
    let changed = meta.modified()?.duration_since(UNIX_EPOCH);
    Ok(Segment {
        seq,
        level,
        size: meta.len(),
        span: readable.then(|| points_span(&bytes)).flatten(),
        newer: header == Header::Newer,
        changed_unix_s: changed.map_or(0, |since| since.as_secs() as i64),
    })
}

/// The numbers a file gave to series, if more can be appended to it: not when a name is unknown,
/// as the number after the last could then be one that is taken.
fn resume(path: &Path, level: usize) -> Option<HashMap<SeriesId, u32>> {
    let bytes = plain::read(path).ok()?;
    if segment::header(&bytes) != (Header::Ours { level }) || !segment::is_whole(&bytes) {
        return None;
    }
    let names = records(&bytes).filter(|r| r.kind == NAMES);
    let numbered = names.flat_map(|r| all_names(r.payload));
    numbered.map(|(number, id)| Some((id?, number))).collect()
}

/// The bytes to append: the file's header when it is new, the names it lacks and the points.
fn planned(level: usize, block: &Block, active: Option<&Active>, next_seq: u64) -> Plan {
    let (first, last) = block.span().unwrap_or_default();
    let new = active.is_none();
    let header = new.then(|| file_header(level));
    let mut bytes: Vec<u8> = header.into_iter().flatten().collect();
    let mut numbers = active.map(|a| a.numbers.clone()).unwrap_or_default();
    if let Some(names) = new_names(block, &mut numbers) {
        // Twice: a damaged byte must not leave a whole file without its names.
        let named = record(NAMES, first, last, &names);
        bytes.extend_from_slice(&named);
        bytes.extend(named);
    }
    let points = encode(block, level, &numbers);
    bytes.extend(record(POINTS, first, last, &points));
    Plan {
        seq: active.map_or(next_seq, |a| a.seq),
        new,
        bytes,
        numbers,
    }
}

impl Store {
    /// Creates the directory if needed, takes it for this agent and brings it within the limit.
    pub fn open(dir: &Path, limit: u64, disk: Box<dyn Disk>) -> io::Result<Store> {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        let mut store = Store {
            dir: dir.to_owned(),
            limit,
            disk,
            _lock: lock(dir)?,
            segments: Vec::new(),
            other_bytes: 0,
            next_seq: 1,
            active: Default::default(),
        };
        store.scan()?;
        store.resume_all();
        // A limit that cannot be met is reported by the first write instead.
        let _ = store.make_room(0);
        Ok(store)
    }

    fn scan(&mut self) -> io::Result<()> {
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            let named = entry.file_name().to_str().and_then(parse_name);
            if named.is_some() && !(meta.is_file() && meta.len() <= plain::MOST_BYTES) {
                // Not the agent's, in the place of one of its files. A directory stays.
                let _ = fs::remove_file(entry.path());
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            match named {
                Some(named) => self.segments.push(describe(&entry.path(), named)?),
                None => self.other_bytes += meta.len(),
            }
        }
        self.segments.sort_by_key(|s| s.seq);
        self.next_seq = self.segments.last().map_or(1, |s| s.seq + 1);
        Ok(())
    }

    fn resume_all(&mut self) {
        for level in 0..LEVELS.len() {
            let newest = self.segments.iter().rev().find(|s| s.level == level);
            self.active[level] = newest.and_then(|segment| {
                let numbers = resume(&self.path(segment), level)?;
                Some(Active {
                    seq: segment.seq,
                    numbers,
                })
            });
        }
    }

    fn path(&self, segment: &Segment) -> PathBuf {
        self.dir.join(file_name(segment.seq, segment.level))
    }

    /// The bytes the directory's files take.
    pub fn used_bytes(&self) -> u64 {
        self.segments.iter().map(|s| s.size).sum::<u64>() + self.other_bytes
    }

    pub fn oldest_unix_s(&self) -> Option<i64> {
        let spans = self.segments.iter().filter_map(|s| s.span);
        spans.map(|span| span.0).min()
    }

    /// The readable files of one level, the one started last first.
    pub fn written(&self, level: usize) -> Vec<Written> {
        let of_level = self.segments.iter().rev().filter(|s| s.level == level);
        let written = |s: &Segment| {
            Some(Written {
                path: self.path(s),
                span: s.span?,
            })
        };
        of_level.filter_map(written).collect()
    }

    /// The file to continue with a block of these times, if there is one it fits in.
    fn continued(&self, level: usize, (first, last): (i64, i64)) -> Option<&Active> {
        let active = self.active[level].as_ref()?;
        let segment = self.segments.iter().find(|s| s.seq == active.seq)?;
        let (start, end) = segment.span?;
        let cap = (self.limit / FILES_IN_LIMIT).clamp(FILE_CAP.0, FILE_CAP.1);
        let shape = LEVELS[level];
        // Two writings of one stretch of time never share a file: the later one wins by file.
        let later = start_of(level, first) > start_of(level, end);
        let next = later && first - end <= shape.bucket_s + LONGEST_GAP_S;
        let in_order = next && last - start < shape.file_span_s;
        (in_order && segment.size < cap).then_some(active)
    }

    /// Appends a block to the files of its level, removing the oldest data to stay in the limit.
    /// What was written stays written if a later part fails; writing it again does no harm.
    pub fn write(&mut self, level: usize, block: &Block) -> io::Result<()> {
        let runs = block.runs(LEVELS[level].bucket_s);
        if runs.len() == 1 {
            return self.write_run(level, block);
        }
        for run in runs {
            self.write_run(level, &block.rows(run))?;
        }
        Ok(())
    }

    fn write_run(&mut self, level: usize, block: &Block) -> io::Result<()> {
        let Some(span) = block.span() else {
            return Ok(());
        };
        loop {
            let plan = planned(level, block, self.continued(level, span), self.next_seq);
            // Removing a file may have removed the one the plan continues: plan again.
            if !self.make_room(plan.bytes.len() as u64)? {
                return self.apply(level, plan, span);
            }
        }
    }

    fn apply(&mut self, level: usize, plan: Plan, span: (i64, i64)) -> io::Result<()> {
        let path = self.dir.join(file_name(plan.seq, level));
        if let Err(error) = self.disk.append(&path, &plan.bytes, plan.new) {
            self.active[level] = None;
            return Err(error);
        }
        if plan.new {
            self.started(plan.seq, level, span);
        }
        if let Some(segment) = self.segments.iter_mut().find(|s| s.seq == plan.seq) {
            segment.size += plan.bytes.len() as u64;
            segment.span = Some((segment.span.map_or(span.0, |s| s.0), span.1));
        }
        self.active[level] = Some(Active {
            seq: plan.seq,
            numbers: plan.numbers,
        });
        Ok(())
    }

    fn started(&mut self, seq: u64, level: usize, span: (i64, i64)) {
        self.next_seq += 1;
        self.segments.push(Segment {
            seq,
            level,
            size: 0,
            span: None,
            newer: false,
            changed_unix_s: span.1,
        });
    }

    /// Removes the files with the oldest data until `incoming` more bytes fit. Says if it did.
    pub fn make_room(&mut self, incoming: u64) -> io::Result<bool> {
        let mut removed = false;
        while self.used_bytes() + incoming > self.limit {
            let ages = self.segments.iter().enumerate();
            let oldest = ages.min_by_key(|(_, s)| (s.end(), s.level));
            let Some((index, _)) = oldest else {
                let message = format!("the history limit of {} bytes is too small", self.limit);
                return Err(io::Error::new(ErrorKind::StorageFull, message));
            };
            self.remove(index)?;
            removed = true;
        }
        Ok(removed)
    }

    fn remove(&mut self, index: usize) -> io::Result<()> {
        let path = self.path(&self.segments[index]);
        match fs::remove_file(path) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let seq = self.segments.remove(index).seq;
        for active in &mut self.active {
            active.take_if(|a| a.seq == seq);
        }
        Ok(())
    }

    /// Removes the files whose level no longer keeps them. A later version's are left to the limit.
    pub fn expire(&mut self, now_unix_s: i64) -> io::Result<()> {
        let old = |s: &Segment| {
            let kept = LEVELS.get(s.level).and_then(|l| l.kept_s);
            !s.newer && kept.is_some_and(|kept| s.end() < now_unix_s - kept)
        };
        while let Some(index) = self.segments.iter().position(old) {
            self.remove(index)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
