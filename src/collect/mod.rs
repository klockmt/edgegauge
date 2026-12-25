//! Lot B: reads the machine from `/proc` and `/sys` under a root that tests can replace.
//!
//! Contract with the agent:
//! - [`Collector::read`] never fails: what cannot be read stays `None`, never a guess.
//! - Rates and usage (`usage_pct`, `*_per_s`, a process's `cpu_pct`) are averages since the
//!   previous call on the same collector, so they are `None` on the first one. The agent keeps one
//!   collector for the 10 s samples and another for the page's 1 s polls.
//! - The future must be `Send`, and the call must end well within the sample interval.

pub mod blocks;
mod bus;
mod clock;
mod cpu;
mod dbus;
mod disks;
mod files;
mod filesystems;
mod machine;
mod memory;
mod mounts;
mod names;
mod network;
mod processes;
mod rates;
mod services;
mod temperatures;
#[cfg(test)]
mod testing;

use std::path::{Path, PathBuf};

use crate::api::{Container, Cpu, Disk, Interface, Machine, Memory, Process, Temperature};
use bus::SystemBus;
use clock::ClockSync;
use cpu::CpuSampler;
use dbus::DBus;
use disks::DiskReader;
use filesystems::{Filesystems, Statvfs};
use network::NetworkReader;
use processes::ProcessReader;
use rates::{Monotonic, Stopwatch};
use services::FailedServices;
use temperatures::TemperatureReader;

/// What one reading of the machine holds: the parts of `api::Status` that come from the system.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    /// `kind` is what was detected; the configuration may replace it and `name` afterwards.
    pub machine: Machine,
    pub clock_synchronised: Option<bool>,
    pub cpu: Cpu,
    pub memory: Memory,
    pub disks: Option<Vec<Disk>>,
    pub network: Option<Vec<Interface>>,
    pub temperatures: Option<Vec<Temperature>>,
    pub processes: Option<Vec<Process>>,
    pub failed_services: Option<Vec<String>>,
    pub containers: Option<Vec<Container>>,
}

#[derive(Debug)]
pub struct Collector {
    root: PathBuf,
    stopwatch: Box<dyn Stopwatch>,
    filesystems: Box<dyn Filesystems>,
    bus: Box<dyn SystemBus>,
    cpu: CpuSampler,
    disks: DiskReader,
    network: NetworkReader,
    processes: ProcessReader,
    temperatures: TemperatureReader,
    failed: FailedServices,
    clock: ClockSync,
}

impl Collector {
    /// `root` is `/`, or a tree of made-up `/proc` and `/sys` files in a test.
    pub fn new(root: &Path) -> Collector {
        Collector {
            root: root.to_owned(),
            stopwatch: Box::new(Monotonic),
            filesystems: Box::new(Statvfs {
                root: root.to_owned(),
            }),
            bus: Box::new(DBus::new(root)),
            cpu: CpuSampler::default(),
            disks: DiskReader::default(),
            network: NetworkReader::default(),
            processes: ProcessReader::new(rustix::param::page_size() as u64),
            temperatures: TemperatureReader::default(),
            failed: FailedServices::default(),
            clock: ClockSync::default(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Reads the machine once.
    pub async fn read(&mut self) -> Reading {
        let failed_services = self.failed.read(&mut *self.bus).await;
        let now = self.stopwatch.now();
        let clock = self.clock.read(&self.root, &mut *self.bus, now);
        let clock_synchronised = clock.await;
        Reading {
            failed_services,
            clock_synchronised,
            ..self.read_files()
        }
    }

    /// Everything that `/proc` and `/sys` tell by themselves.
    fn read_files(&mut self) -> Reading {
        let now = self.stopwatch.now();
        let temperatures = self.temperatures.read(&self.root, now);
        let sample = self.cpu.read(&self.root);
        let mut cpu = sample.cpu;
        cpu.temperature_c = temperatures.as_deref().and_then(temperatures::of_cpu);
        Reading {
            machine: machine::read(&self.root),
            cpu,
            memory: memory::read(&self.root),
            disks: self.disks.read(&self.root, &*self.filesystems, now),
            network: self.network.read(&self.root, now),
            temperatures,
            processes: self.processes.read(&self.root, sample.window_ticks),
            ..Reading::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent_between_threads<T: Send>(value: T) -> T {
        value
    }

    #[tokio::test]
    async fn reads_nothing_from_a_missing_root() {
        let mut collector = Collector::new(Path::new("/nowhere"));
        assert_eq!(collector.root(), Path::new("/nowhere"));
        assert_eq!(
            sent_between_threads(collector.read()).await,
            Reading::default()
        );
    }

    #[tokio::test]
    async fn reads_the_parts_below_its_root() {
        let tree = testing::Tree::new();
        tree.file("proc/loadavg", "1.00 2.00 3.00 1/2 3\n")
            .file("run/systemd/timesync/synchronized", "");
        let reading = Collector::new(tree.root()).read().await;
        assert_eq!(reading.cpu.load_15m, Some(3.0));
        assert_eq!(reading.clock_synchronised, Some(true));
        assert_eq!(reading.failed_services, None, "no bus below this root");
    }
}
