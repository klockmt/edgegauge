//! The busiest processes. The command line is never read: it can hold secrets. What names a
//! process is its program name, `comm`, which the kernel cuts at 15 characters.

use std::collections::HashMap;
use std::path::Path;

use super::files;
use crate::api::Process;

/// The page lists a few; each one costs a second file.
const LISTED: usize = 8;

/// A pid is used again after a process ends, so its start time goes with it.
type Identity = (u32, u64);

#[derive(Debug)]
pub struct ProcessReader {
    page_bytes: u64,
    previous: HashMap<Identity, u64>,
}

struct Seen {
    identity: Identity,
    name: String,
    ticks: u64,
    memory_bytes: Option<u64>,
    cpu_pct: Option<f64>,
}

impl ProcessReader {
    pub fn new(page_bytes: u64) -> ProcessReader {
        ProcessReader {
            page_bytes,
            previous: HashMap::new(),
        }
    }

    /// `window_ticks` is what all cores went through since the previous call.
    pub fn read(&mut self, root: &Path, window_ticks: Option<u64>) -> Option<Vec<Process>> {
        let pids = files::numbered(root, "proc", "", "");
        let mut seen: Vec<Seen> = pids.into_iter().filter_map(|p| self.one(root, p)).collect();
        if seen.is_empty() {
            return None;
        }
        for process in &mut seen {
            let before = self.previous.get(&process.identity);
            process.cpu_pct = before.zip(window_ticks).and_then(|(before, window)| {
                let spent = process.ticks.checked_sub(*before).filter(|_| window > 0)?;
                Some((spent as f64 * 100.0 / window as f64).min(100.0))
            });
        }
        self.previous = seen.iter().map(|s| (s.identity, s.ticks)).collect();
        seen.sort_by(busiest_first);
        seen.truncate(LISTED);
        Some(shown(root, seen))
    }

    /// A process may end between the listing and the read: it is then left out.
    fn one(&self, root: &Path, pid: u32) -> Option<Seen> {
        let stat = files::text(root, &format!("proc/{pid}/stat"))?;
        // The name is in parentheses and may hold any character, parentheses too.
        let (head, tail) = stat.rsplit_once(')')?;
        let name = head.split_once('(')?.1.to_owned();
        let fields: Vec<&str> = tail.split_whitespace().collect();
        let number = |index: usize| fields.get(index)?.parse::<u64>().ok();
        let (user, system, started) = (number(11)?, number(12)?, number(19)?);
        Some(Seen {
            identity: (pid, started),
            name,
            ticks: user + system,
            memory_bytes: number(21).and_then(|pages| pages.checked_mul(self.page_bytes)),
            cpu_pct: None,
        })
    }
}

/// By CPU, then by memory, which also orders the first reading.
fn busiest_first(a: &Seen, b: &Seen) -> std::cmp::Ordering {
    let cpu = |s: &Seen| s.cpu_pct.unwrap_or(-1.0);
    cpu(b)
        .total_cmp(&cpu(a))
        .then(b.memory_bytes.cmp(&a.memory_bytes))
        .then(a.identity.cmp(&b.identity))
}

fn shown(root: &Path, seen: Vec<Seen>) -> Vec<Process> {
    let passwd = files::text(root, "etc/passwd").unwrap_or_default();
    let process = |s: Seen| {
        let pid = s.identity.0;
        Process {
            pid,
            user: user(root, pid, &passwd),
            name: s.name,
            cpu_pct: s.cpu_pct,
            memory_bytes: s.memory_bytes,
        }
    };
    seen.into_iter().map(process).collect()
}

/// The effective user. The owner of `/proc/<pid>` would not do: it is root for a process that
/// gave its privileges up and cannot be dumped. A systemd `DynamicUser` is in no `passwd`.
fn user(root: &Path, pid: u32, passwd: &str) -> Option<String> {
    let status = files::text(root, &format!("proc/{pid}/status"))?;
    let ids = status.lines().find_map(|l| l.strip_prefix("Uid:"))?;
    let uid = ids.split_whitespace().nth(1)?;
    let entry = |line: &str| {
        let mut fields = line.split(':');
        let name = fields.next()?;
        (fields.nth(1)? == uid).then(|| name.to_owned())
    };
    passwd.lines().find_map(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::testing::Tree;

    fn process(tree: &Tree, pid: u32, name: &str, ticks: u64, started: u64, pages: u64) {
        let stat = format!(
            "{pid} ({name}) S 1 1 1 0 -1 0 0 0 0 0 {ticks} 0 0 0 20 0 1 0 {started} 9 {pages} 0\n"
        );
        tree.file(&format!("proc/{pid}/stat"), stat);
    }

    fn names(processes: &[Process]) -> Vec<&str> {
        processes.iter().map(|p| p.name.as_str()).collect()
    }

    #[test]
    fn lists_the_first_reading_by_memory_without_cpu() {
        let tree = Tree::new();
        process(&tree, 1, "init", 500, 1, 10);
        process(&tree, 20, "a) b (c", 1, 2, 30);
        let list = ProcessReader::new(4096).read(tree.root(), None);
        let list = list.expect("processes");
        assert_eq!(names(&list), ["a) b (c", "init"]);
        assert_eq!(list[0].memory_bytes, Some(122_880));
        assert_eq!(list[0].cpu_pct, None);
    }

    #[test]
    fn measures_the_share_of_the_machine_since_the_last_reading() {
        let tree = Tree::new();
        process(&tree, 1, "init", 500, 1, 90);
        process(&tree, 2, "busy", 100, 1, 10);
        process(&tree, 3, "reused", 100, 1, 10);
        let mut reader = ProcessReader::new(4096);
        reader.read(tree.root(), None);
        process(&tree, 1, "init", 510, 1, 90);
        process(&tree, 2, "busy", 350, 1, 10);
        process(&tree, 3, "other", 400, 7, 10);
        let list = reader.read(tree.root(), Some(1000)).expect("processes");
        assert_eq!(names(&list), ["busy", "init", "other"]);
        let shares: Vec<Option<f64>> = list.iter().map(|p| p.cpu_pct).collect();
        assert_eq!(shares, [Some(25.0), Some(1.0), None]);
    }

    #[test]
    fn keeps_only_the_busiest_few() {
        let tree = Tree::new();
        for pid in 1..=20 {
            process(&tree, pid, "p", 0, 1, u64::from(pid));
        }
        let list = ProcessReader::new(1).read(tree.root(), None);
        let pids: Vec<u32> = list.expect("processes").iter().map(|p| p.pid).collect();
        assert_eq!(pids, [20, 19, 18, 17, 16, 15, 14, 13]);
    }

    #[test]
    fn names_the_effective_user_when_passwd_has_it() {
        let tree = Tree::new();
        tree.file(
            "etc/passwd",
            "root:x:0:0::/:/bin/sh\nbot:x:990:990::/:/bin/false\n",
        )
        .file("proc/5/status", "Name:\tx\nUid:\t0\t990\t990\t990\n")
        .file("proc/6/status", "Uid:\t61184\t61184\t61184\t61184\n");
        let passwd = files::text(tree.root(), "etc/passwd").unwrap();
        assert_eq!(user(tree.root(), 5, &passwd).as_deref(), Some("bot"));
        assert_eq!(user(tree.root(), 6, &passwd), None);
        assert_eq!(user(tree.root(), 7, &passwd), None);
    }

    #[test]
    fn knows_nothing_when_no_process_can_be_read() {
        let tree = Tree::new();
        tree.file("proc/9/stat", "9 broken\n");
        assert_eq!(ProcessReader::new(4096).read(tree.root(), None), None);
    }
}
