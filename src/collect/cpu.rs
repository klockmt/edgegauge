//! Usage from `/proc/stat` between two calls, load and each core's frequency.
//!
//! A core that is off is not in `/proc/stat`, so it leaves a hole in the list. Cores that share a
//! cpufreq policy have one frequency, read once.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use super::files;
use crate::api::{Core, Cpu};

/// user, nice, system, idle, iowait, irq, softirq, steal. Guest time is already in user.
const COUNTED: usize = 8;
const IDLE: usize = 3;
const IOWAIT: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Ticks {
    total: u64,
    idle: u64,
}

impl Ticks {
    fn parse<'a>(fields: impl Iterator<Item = &'a str>) -> Option<Ticks> {
        let numbers: Vec<u64> = fields.take(COUNTED).map_while(|f| f.parse().ok()).collect();
        let idle = numbers.get(IDLE)? + numbers.get(IOWAIT)?;
        let total = numbers.iter().sum();
        Some(Ticks { total, idle })
    }

    /// The kernel's iowait may go back, so the idle difference is held inside the total's.
    fn busy_pct(self, before: Ticks) -> Option<f64> {
        let total = self.total.checked_sub(before.total).filter(|t| *t > 0)?;
        let idle = self.idle.saturating_sub(before.idle).min(total);
        Some((total - idle) as f64 * 100.0 / total as f64)
    }
}

#[derive(Debug, Default)]
struct Stat {
    all: Option<Ticks>,
    cores: BTreeMap<u32, Ticks>,
}

impl Stat {
    fn parse(text: &str) -> Stat {
        let mut stat = Stat::default();
        for line in text.lines() {
            stat.add(line);
        }
        stat
    }

    fn add(&mut self, line: &str) {
        let mut fields = line.split_whitespace();
        let Some(number) = fields.next().and_then(|name| name.strip_prefix("cpu")) else {
            return;
        };
        let ticks = Ticks::parse(fields);
        if number.is_empty() {
            self.all = ticks;
        } else if let (Ok(index), Some(ticks)) = (number.parse(), ticks) {
            self.cores.insert(index, ticks);
        }
    }
}

#[derive(Debug)]
pub struct CpuSample {
    /// Without the temperature, which comes from the sensors.
    pub cpu: Cpu,
    /// Ticks all cores together went through since the previous call: a process's share of them
    /// is its share of the machine.
    pub window_ticks: Option<u64>,
}

#[derive(Debug, Default)]
pub struct CpuSampler {
    previous: Stat,
}

impl CpuSampler {
    pub fn read(&mut self, root: &Path) -> CpuSample {
        let now = files::text(root, "proc/stat").map(|text| Stat::parse(&text));
        let now = now.unwrap_or_default();
        let before = std::mem::replace(&mut self.previous, now);
        let now = &self.previous;
        let mut cpu = load(root);
        cpu.usage_pct = now.all.zip(before.all).and_then(|(n, b)| n.busy_pct(b));
        cpu.cores = (!now.cores.is_empty()).then(|| cores(root, now, &before));
        let total = now.all.zip(before.all);
        let window_ticks = total.and_then(|(n, b)| n.total.checked_sub(b.total));
        CpuSample { cpu, window_ticks }
    }
}

fn load(root: &Path) -> Cpu {
    let text = files::line(root, "proc/loadavg").unwrap_or_default();
    let mut fields = text.split_whitespace().map(|f| f.parse().ok());
    let mut next = || fields.next().flatten();
    Cpu {
        load_1m: next(),
        load_5m: next(),
        load_15m: next(),
        ..Cpu::default()
    }
}

fn cores(root: &Path, now: &Stat, before: &Stat) -> Vec<Core> {
    let mut policies: HashMap<PathBuf, Option<f64>> = HashMap::new();
    let core = |(index, ticks): (&u32, &Ticks)| {
        let dir = format!("sys/devices/system/cpu/cpu{index}/cpufreq");
        // Cores of one policy link to the same directory.
        let policy = std::fs::read_link(root.join(&dir)).unwrap_or_else(|_| PathBuf::from(&dir));
        let frequency = policies
            .entry(policy)
            .or_insert_with(|| megahertz(root, &dir));
        Core {
            index: *index,
            usage_pct: before.cores.get(index).and_then(|b| ticks.busy_pct(*b)),
            frequency_mhz: *frequency,
        }
    };
    now.cores.iter().map(core).collect()
}

fn megahertz(root: &Path, cpufreq: &str) -> Option<f64> {
    let khz: u64 = files::value(root, &format!("{cpufreq}/scaling_cur_freq"))?;
    Some(khz as f64 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::testing::Tree;

    const FIRST: &str = "cpu  100 0 100 700 100 0 0 0 50 0\n\
        cpu0 50 0 50 350 50 0 0 0 0 0\n\
        cpu2 50 0 50 350 50 0 0 0 0 0\n\
        intr 1 2 3\n";
    // All: 1000 ticks more, 600 idle. cpu0: fully busy. cpu2: its iowait went back further than
    // its idle time rose.
    const SECOND: &str = "cpu  300 0 300 1200 200 0 0 0 50 0\n\
        cpu0 300 0 300 350 50 0 0 0 0 0\n\
        cpu2 50 0 150 350 0 0 0 0 0 0\n";

    #[test]
    fn knows_no_usage_before_the_second_call() {
        let tree = Tree::new();
        tree.file("proc/stat", FIRST)
            .file("proc/loadavg", "0.50 0.40 0.30 1/2 3\n");
        let mut sampler = CpuSampler::default();
        let first = sampler.read(tree.root());
        assert_eq!(first.window_ticks, None);
        let first = first.cpu;
        assert_eq!(first.usage_pct, None);
        assert_eq!(first.load_5m, Some(0.4));
        let cores = first.cores.expect("the cores");
        let indexes: Vec<u32> = cores.iter().map(|c| c.index).collect();
        assert_eq!(indexes, [0, 2], "an offline core leaves a hole");
        assert_eq!(cores[0].usage_pct, None);
    }

    #[test]
    fn averages_the_usage_since_the_previous_call() {
        let tree = Tree::new();
        tree.file("proc/stat", FIRST);
        let mut sampler = CpuSampler::default();
        sampler.read(tree.root());
        tree.file("proc/stat", SECOND);
        let second = sampler.read(tree.root());
        assert_eq!(second.window_ticks, Some(1000));
        let second = second.cpu;
        assert_eq!(second.usage_pct, Some(40.0));
        let cores = second.cores.expect("the cores");
        assert_eq!(cores[0].usage_pct, Some(100.0));
        assert_eq!(cores[1].usage_pct, Some(100.0));
    }

    #[test]
    fn reads_the_frequency_of_each_policy_once() {
        let tree = Tree::new();
        let cpu = "sys/devices/system/cpu";
        tree.file("proc/stat", FIRST)
            .file(
                &format!("{cpu}/cpufreq/policy0/scaling_cur_freq"),
                "1209600\n",
            )
            .link(&format!("{cpu}/cpu0/cpufreq"), "../cpufreq/policy0")
            .link(&format!("{cpu}/cpu2/cpufreq"), "../cpufreq/policy0");
        let cores = CpuSampler::default().read(tree.root()).cpu.cores;
        let speeds: Vec<Option<f64>> = cores.iter().flatten().map(|c| c.frequency_mhz).collect();
        assert_eq!(speeds, [Some(1209.6), Some(1209.6)]);
    }

    #[test]
    fn reads_nothing_it_cannot_parse() {
        let tree = Tree::new();
        tree.file("proc/stat", "cpu  1 2\ncpuX 1 2 3 4 5\n");
        let sample = CpuSampler::default().read(tree.root());
        assert_eq!(sample.cpu, Cpu::default());
    }
}
