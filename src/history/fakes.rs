//! What the history's tests share: a directory, made-up samples and fake disks.

use std::cell::Cell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::store::{Disk, RealDisk};
use super::{History, Sample};
use crate::api::Range;
use crate::config::HistorySettings;
use crate::series::SeriesId;
use crate::testing::TempDir;

/// The start of a day, so that every level's points start here.
pub const T0: i64 = 19_675 * 86_400;
pub const USAGE: SeriesId = SeriesId::CpuUsagePct;

pub fn value_at(time: i64) -> f64 {
    time.rem_euclid(997) as f64 / 10.0
}

/// A disk with a switch that fills it.
#[derive(Debug)]
pub struct FullDisk(Arc<AtomicBool>);

pub struct Switch(Arc<AtomicBool>);

impl Switch {
    pub fn set(&self, full: bool) {
        self.0.store(full, Ordering::Relaxed);
    }
}

impl Disk for FullDisk {
    fn append(&self, path: &Path, bytes: &[u8], new: bool) -> io::Result<()> {
        if self.0.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        RealDisk.append(path, bytes, new)
    }
}

/// Every append in order: the name of the file and the bytes.
pub type Journal = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// A disk that writes down what is written.
#[derive(Debug)]
pub struct RecordingDisk(Journal);

impl Disk for RecordingDisk {
    fn append(&self, path: &Path, bytes: &[u8], new: bool) -> io::Result<()> {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let entry = (name.to_owned(), bytes.to_vec());
        self.0.lock().unwrap().push(entry);
        RealDisk.append(path, bytes, new)
    }
}

/// A disk whose appends wait until they are let through.
#[derive(Debug)]
struct HeldDisk {
    entered: Sender<()>,
    release: Receiver<()>,
}

impl Disk for HeldDisk {
    fn append(&self, path: &Path, bytes: &[u8], new: bool) -> io::Result<()> {
        let _ = self.entered.send(());
        // A test that goes wrong must not hang the run.
        let _ = self.release.recv_timeout(Duration::from_secs(10));
        RealDisk.append(path, bytes, new)
    }
}

/// The hold on a disk: `entered` hears of each append that waits, and dropping `release` lets all
/// of them through.
pub struct Held {
    pub entered: Receiver<()>,
    pub release: Sender<()>,
}

/// A history whose writes hang.
pub fn held(settings: &HistorySettings) -> (History, Held) {
    let (entered_at, entered) = channel();
    let (release, released) = channel();
    let disk = HeldDisk {
        entered: entered_at,
        release: released,
    };
    let history = History::open_on(settings, Box::new(disk)).unwrap();
    (history, Held { entered, release })
}

pub struct Fixture {
    pub dir: PathBuf,
    pub limit: Cell<u64>,
    pub series: Vec<SeriesId>,
    _temp: Option<TempDir>,
}

impl Fixture {
    pub fn new(label: &str) -> Fixture {
        let temp = TempDir::new(label);
        let mut fixture = Fixture::at(temp.path().to_owned());
        fixture._temp = Some(temp);
        fixture
    }

    pub fn at(dir: PathBuf) -> Fixture {
        Fixture {
            dir,
            limit: Cell::new(1_000_000_000),
            series: vec![USAGE],
            _temp: None,
        }
    }

    pub fn settings(&self) -> HistorySettings {
        HistorySettings {
            limit_bytes: self.limit.get(),
            dir: self.dir.clone(),
        }
    }

    pub fn open(&self) -> History {
        History::open(&self.settings()).unwrap()
    }

    pub fn full_disk(&self) -> (Box<dyn Disk>, Switch) {
        let full = Arc::new(AtomicBool::new(false));
        (Box::new(FullDisk(Arc::clone(&full))), Switch(full))
    }

    pub fn recording_disk(&self) -> (Box<dyn Disk>, Journal) {
        let journal = Journal::default();
        (Box::new(RecordingDisk(Arc::clone(&journal))), journal)
    }

    pub fn sample(&self, time: i64, clock_synchronised: Option<bool>) -> Sample {
        let values = self.series.iter().map(|id| (id.clone(), value_at(time)));
        Sample {
            unix_s: time,
            clock_synchronised,
            values: values.collect(),
        }
    }

    /// Appends one synchronised sample every 10 s.
    pub async fn feed(&self, history: &mut History, from: i64, samples: i64) {
        for i in 0..samples {
            let sample = self.sample(from + 10 * i, Some(true));
            history.append(&sample).await.unwrap();
        }
    }

    pub async fn raw(&self, history: &History) -> Vec<(i64, f64)> {
        history.raw(&USAGE, 0, i64::MAX).await.unwrap()
    }

    /// The mean of the usage over one point of `step_s` seconds.
    pub async fn mean(&self, history: &History, from: i64, step_s: u32) -> Option<f64> {
        let range = Range {
            from_unix_s: from,
            step_s,
            points: 1,
        };
        history.query(&[USAGE], range).await.unwrap()[0].mean[0]
    }

    /// The names of the history's files, in order.
    pub fn files(&self) -> Vec<String> {
        let entries = fs::read_dir(&self.dir).unwrap();
        let names = entries.map(|e| e.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<String> = names.filter(|n| n.ends_with(".egh")).collect();
        names.sort();
        names
    }
}
