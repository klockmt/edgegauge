//! Lot B: reads the machine from `/proc` and `/sys` under a root that tests can replace.
//!
//! Contract with the agent:
//! - [`Collector::read`] never fails: what cannot be read stays `None`, never a guess.
//! - Rates and usage (`usage_pct`, `*_per_s`, a process's `cpu_pct`) are averages since the
//!   previous call on the same collector, so they are `None` on the first one. The agent keeps one
//!   collector for the 10 s samples and another for the page's 1 s polls.
//! - The future must be `Send`, and the call must end well within the sample interval.

use std::path::{Path, PathBuf};

use crate::api::{Container, Cpu, Disk, Interface, Machine, Memory, Process, Temperature};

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
}

impl Collector {
    /// `root` is `/`, or a tree of made-up `/proc` and `/sys` files in a test.
    pub fn new(root: &Path) -> Collector {
        Collector {
            root: root.to_owned(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Reads the machine once.
    pub async fn read(&mut self) -> Reading {
        Reading::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_nothing_yet_from_its_root() {
        let mut collector = Collector::new(Path::new("/nowhere"));
        assert_eq!(collector.root(), Path::new("/nowhere"));
        assert_eq!(collector.read().await, Reading::default());
    }
}
