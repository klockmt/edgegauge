//! A made-up `/proc` and `/sys` tree, and a made-up system bus, for the tests of this module.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::bus::{Reply, Restarts, SystemBus, UnitState};
use crate::testing::TempDir;

/// The units it was told of, each with its state and restarts.
#[derive(Debug, Default)]
pub struct FakeBus {
    units: BTreeMap<String, (String, Restarts)>,
    pub down: bool,
    pub clock: Option<bool>,
    pub clock_asked: u32,
}

impl FakeBus {
    pub fn unit(&mut self, name: &str, active: &str, count: u32, up_s: u64) -> &mut FakeBus {
        let up_for = Some(Duration::from_secs(up_s));
        let entry = (active.to_owned(), Restarts { count, up_for });
        self.units.insert(name.to_owned(), entry);
        self
    }

    /// A unit it was not told of is `inactive`, as systemd says of one that is not loaded.
    fn state(&self, name: &str) -> UnitState {
        let active = self.units.get(name).map_or("inactive", |u| u.0.as_str());
        UnitState {
            name: name.to_owned(),
            active: active.to_owned(),
        }
    }

    fn reply<T: Send + 'static>(&self, answer: Option<T>) -> Reply<'static, T> {
        let answer = answer.filter(|_| !self.down);
        Box::pin(async move { answer })
    }
}

impl SystemBus for FakeBus {
    fn unsettled(&mut self) -> Reply<'_, Vec<UnitState>> {
        let unsettled = |name: &&String| {
            let active = self.units[*name].0.as_str();
            active == "failed" || active == "activating"
        };
        let names = self.units.keys().filter(unsettled);
        self.reply(Some(names.map(|n| self.state(n)).collect()))
    }

    fn states(&mut self, names: Vec<String>) -> Reply<'_, Vec<UnitState>> {
        self.reply(Some(names.iter().map(|n| self.state(n)).collect()))
    }

    fn restarts(&mut self, name: String) -> Reply<'_, Restarts> {
        self.reply(self.units.get(&name).map(|u| u.1))
    }

    fn clock_synchronised(&mut self) -> Reply<'_, bool> {
        self.clock_asked += 1;
        self.reply(self.clock)
    }
}

pub struct Tree(TempDir);

impl Tree {
    pub fn new() -> Tree {
        Tree(TempDir::new("collect"))
    }

    pub fn root(&self) -> &Path {
        self.0.path()
    }

    pub fn file(&self, path: &str, content: impl AsRef<[u8]>) -> &Tree {
        std::fs::write(self.parent_of(path), content).expect("a made-up file");
        self
    }

    pub fn link(&self, path: &str, target: &str) -> &Tree {
        std::os::unix::fs::symlink(target, self.parent_of(path)).expect("a made-up link");
        self
    }

    fn parent_of(&self, path: &str) -> PathBuf {
        let path = self.root().join(path);
        let parent = path.parent().expect("a path below the root");
        std::fs::create_dir_all(parent).expect("the made-up directories");
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_files_and_links_with_their_directories() {
        let tree = Tree::new();
        tree.file("a/b/c", "1").link("a/d", "b");
        let read = std::fs::read_to_string(tree.root().join("a/d/c"));
        assert_eq!(read.expect("the file behind the link"), "1");
    }

    #[tokio::test]
    async fn fakes_what_systemd_answers() {
        let mut bus = FakeBus::default();
        bus.unit("a.service", "active", 1, 2);
        assert_eq!(bus.unsettled().await, Some(Vec::new()));
        let states = bus.states(vec!["b.service".to_owned()]).await;
        assert_eq!(states.expect("states")[0].active, "inactive");
        let restarts = bus.restarts("a.service".to_owned()).await;
        assert_eq!(restarts.map(|r| r.count), Some(1));
        bus.down = true;
        assert_eq!(bus.unsettled().await, None);
    }
}
