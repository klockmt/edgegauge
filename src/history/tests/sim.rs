//! The measurements of `docs/HISTORY.md`: a simulated year of 150 series. Not run by the check.
//!
//! ```sh
//! cargo test --release --lib -- --ignored --nocapture simulated_year
//! ```
//!
//! It writes below `target/`; `SIM_DAYS` changes the length.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::api::Range;
use crate::config::HistorySettings;
use crate::history::{History, Sample};
use crate::series::SeriesId;

const START: i64 = 19_675 * 86_400;
const DAY: i64 = 86_400;

/// How the figures of a series move.
#[derive(Clone, Copy)]
enum Shape {
    /// A share of counted ticks: every sample different, with all its digits.
    Ratio,
    /// A sensor in thousandths that drifts.
    Sensor,
    /// A few fixed steps.
    Steps,
    /// Bytes in kibibytes that drift.
    Bytes,
    /// Nothing most of the time, a burst now and then.
    Bursts,
    /// A rate: large and noisy.
    Rate,
    /// Watts or volts with three decimals.
    Watts,
    /// A percentage that moves slowly.
    Percent,
    Constant,
}

fn shapes() -> Vec<(SeriesId, Shape)> {
    use Shape::*;
    let mut all = vec![
        (SeriesId::CpuUsagePct, Ratio),
        (SeriesId::CpuTemperatureC, Sensor),
        (SeriesId::CpuLoad1m, Percent),
        (SeriesId::MemoryUsedBytes, Bytes),
        (SeriesId::MemoryAvailableBytes, Bytes),
        (SeriesId::SwapUsedBytes, Bytes),
        (SeriesId::NetworkRxBytesPerS, Rate),
        (SeriesId::NetworkTxBytesPerS, Rate),
    ];
    for core in 0..8 {
        all.push((SeriesId::CoreUsagePct(core), Ratio));
        all.push((SeriesId::CoreFrequencyMhz(core), Steps));
    }
    for mount in ["/", "/var", "/home", "/media"] {
        all.push((SeriesId::DiskUsedBytes(mount.to_owned()), Bytes));
        all.push((SeriesId::DiskReadBytesPerS(mount.to_owned()), Bursts));
        all.push((SeriesId::DiskWriteBytesPerS(mount.to_owned()), Bursts));
    }
    all.extend((0..40).map(|i| (SeriesId::TemperatureC(format!("zone{i}")), Sensor)));
    let plugin = [Watts, Percent, Constant, Watts, Percent, Constant, Constant];
    all.extend((0..74).map(|i| {
        let id = SeriesId::Plugin {
            plugin: "phone".to_owned(),
            item: format!("item-{i}"),
        };
        (id, plugin[i % plugin.len()])
    }));
    all
}

/// Numbers that look random and are the same every run.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

struct Machine {
    series: Vec<(SeriesId, Shape)>,
    state: Vec<f64>,
    noise: Noise,
}

impl Machine {
    fn new() -> Machine {
        let series = shapes();
        Machine {
            state: vec![500.0; series.len()],
            series,
            noise: Noise(0x9E37_79B9_7F4A_7C15),
        }
    }

    fn sample(&mut self, time: i64) -> Sample {
        let values = self.series.iter().zip(&mut self.state);
        let noise = &mut self.noise;
        let values = values.map(|((id, shape), state)| (id.clone(), moved(*shape, state, noise)));
        Sample {
            unix_s: time,
            clock_synchronised: Some(true),
            values: values.collect(),
        }
    }
}

fn moved(shape: Shape, state: &mut f64, noise: &mut Noise) -> f64 {
    let roll = noise.next();
    let step = (roll % 5) as f64 - 2.0;
    match shape {
        Shape::Ratio => 100.0 * (roll % 180) as f64 / 997.0,
        Shape::Sensor => {
            *state = (*state + step).clamp(200.0, 800.0);
            (*state * 100.0).round() / 1000.0
        }
        Shape::Steps => [300.0, 576.0, 1_209.0, 1_804.0, 2_304.0][(roll % 5) as usize],
        Shape::Bytes => {
            *state = (*state + step * 16.0).max(0.0);
            (3_000_000.0 + *state) * 1_024.0
        }
        Shape::Bursts if roll.is_multiple_of(30) => (roll % 9_000_000) as f64 / 7.0,
        Shape::Bursts => 0.0,
        Shape::Rate => (roll % 4_000_000) as f64 / 9.7,
        Shape::Watts => 2.0 + (roll % 900) as f64 / 1_000.0,
        Shape::Percent => {
            if roll.is_multiple_of(20) {
                *state += step;
            }
            (*state / 10.0).clamp(0.0, 100.0).round()
        }
        Shape::Constant => 80.0,
    }
}

fn directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/history-sim")
}

/// The bytes and files of each level.
fn sizes(dir: &Path) -> [(u64, usize); 4] {
    let mut sizes = [(0, 0); 4];
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if let Some(level) = name.strip_suffix(".egh").and_then(|n| n.split("-l").nth(1)) {
            let level: usize = level.parse().unwrap();
            sizes[level].0 += entry.metadata().unwrap().len();
            sizes[level].1 += 1;
        }
    }
    sizes
}

fn resident_kib() -> u64 {
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|l| l.starts_with("VmRSS:")).unwrap();
    line.split_whitespace().nth(1).unwrap().parse().unwrap()
}

fn report(label: &str, times: &mut [Duration]) {
    times.sort();
    let at = |share: usize| times[(times.len() - 1) * share / 100];
    println!(
        "{label}: median {:?}, 99% {:?}, most {:?}",
        at(50),
        at(99),
        at(100)
    );
}

async fn record(history: &mut History, machine: &mut Machine, days: i64) {
    let (mut plain, mut writing) = (Vec::new(), Vec::new());
    for i in 0..days * DAY / 10 {
        let sample = machine.sample(START + 10 * i);
        let start = Instant::now();
        history.append(&sample).await.unwrap();
        let took = start.elapsed();
        if i % 30 == 29 {
            writing.push(took);
        } else {
            plain.push(took);
        }
    }
    report("append", &mut plain);
    report("append that writes", &mut writing);
}

async fn timed(history: &History, ids: &[SeriesId], end: i64, label: &str, length: i64, step: u32) {
    let range = Range {
        from_unix_s: end - length,
        step_s: step,
        points: (length / i64::from(step)) as u32,
    };
    let mut times = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        let series = history.query(ids, range).await.unwrap();
        times.push(start.elapsed());
        assert!(series[0].mean.iter().any(Option::is_some));
    }
    report(&format!("query of 16 series, {label}"), &mut times);
}

async fn queries(history: &History, end: i64, days: i64) {
    let ids: Vec<SeriesId> = shapes().into_iter().map(|s| s.0).take(16).collect();
    timed(history, &ids, end, "15 min", 900, 10).await;
    timed(history, &ids, end, "1 h", 3_600, 60).await;
    timed(history, &ids, end, "24 h", DAY, 900).await;
    timed(history, &ids, end, "7 d", 7 * DAY, 3_600).await;
    timed(history, &ids, end, "30 d, 500 points", 30 * DAY, 5_184).await;
    timed(history, &ids, end, "7 d, 10000 points", 7 * DAY, 61).await;
    let all = days * DAY;
    let step = (all / 10_000 + 1) as u32;
    timed(history, &ids, end, "everything, 10000 points", all, step).await;
    let start = Instant::now();
    let raw = history.raw(&ids[0], end - DAY, end).await.unwrap();
    println!(
        "raw, one day: {} samples in {:?}",
        raw.len(),
        start.elapsed()
    );
}

/// Records the days, then closes the history and says what the files take.
async fn fill(settings: &HistorySettings, machine: &mut Machine, days: i64) {
    let mut history = History::open(settings).unwrap();
    record(&mut history, machine, days).await;
    history.flush().await.unwrap();
    drop(history);
    for (level, (bytes, files)) in sizes(&settings.dir).into_iter().enumerate() {
        println!("level {level}: {bytes} bytes in {files} files");
    }
}

/// Opens it again, as at an agent's start, and records until just before a write.
async fn reopen(settings: &HistorySettings, machine: &mut Machine, end: i64) -> History {
    let before = resident_kib();
    let start = Instant::now();
    let mut history = History::open(settings).unwrap();
    println!("open: {:?}", start.elapsed());
    for i in 0..29 {
        history.append(&machine.sample(end + 10 * i)).await.unwrap();
    }
    let rollups = history.memory.rollups.iter().map(|r| &r.pending);
    let held = rollups.chain([&history.memory.pending]);
    let points: usize = held.flat_map(|b| b.series.values().map(Vec::len)).sum();
    let grown = resident_kib().saturating_sub(before);
    println!("points waiting in memory: {points}, resident growth: {grown} KiB");
    history
}

#[tokio::test]
#[ignore = "minutes long; run by hand"]
async fn simulated_year() {
    let days = std::env::var("SIM_DAYS").ok().and_then(|d| d.parse().ok());
    let days: i64 = days.unwrap_or(365);
    let settings = HistorySettings {
        limit_bytes: 1_000_000_000,
        dir: directory(),
    };
    let _ = fs::remove_dir_all(&settings.dir);
    let mut machine = Machine::new();
    println!("{} series, {days} days", machine.series.len());
    fill(&settings, &mut machine, days).await;
    let end = START + days * DAY;
    let history = reopen(&settings, &mut machine, end).await;
    queries(&history, end + 290, days).await;
    println!("info: {:?}", history.info());
    drop(history);
    fs::remove_dir_all(&settings.dir).unwrap();
}
