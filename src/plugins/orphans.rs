//! Processes that left a plugin's process group (`setsid`, a daemon) and outlived it: the group
//! kill does not reach them. The agent asks the kernel to be their reaper, so they become its own
//! children, and while no plugin runs, any child it has is one of them. Nothing else can be hit,
//! also when the agent runs from a terminal.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::time::Duration;

use rustix::io::Errno;
use rustix::process::{
    Pid, Signal, WaitId, WaitIdOptions, WaitOptions, child_subreaper, getpid, kill_process,
    set_child_subreaper, waitid, waitpid,
};

/// How often the children are looked at again: a killed one leaves its own children to us.
const PASSES: usize = 20;
const BETWEEN: Duration = Duration::from_millis(5);

/// Has what plugins leave behind come to this process, where [`Plugins`](super::Plugins) ends it.
/// Only for a program that starts nothing but plugins: any other child of it would be ended too.
/// Call it before making the [`Plugins`](super::Plugins).
///
/// ```no_run
/// edgegauge::plugins::adopt_orphans()?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn adopt_orphans() -> io::Result<()> {
    Ok(set_child_subreaper(Some(getpid()))?)
}

pub(super) fn adopts() -> bool {
    child_subreaper().is_ok_and(|reaper| reaper.is_some())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Process {
    pid: u32,
    parent: u32,
    ended: bool,
    /// The kernel's name of the program, never its command line.
    program: String,
}

/// Ends and reaps every child not in `keep`. Gives the programs of those that still ran.
pub(super) async fn end_strays(keep: &BTreeSet<u32>) -> Vec<String> {
    let mut ran = BTreeMap::new();
    for _ in 0..PASSES {
        if !has_children() {
            break;
        }
        let strays = children_of(std::process::id());
        let mut strays = strays.into_iter().filter(|c| !keep.contains(&c.pid));
        let Some(first) = strays.next() else { break };
        for stray in std::iter::once(first).chain(strays) {
            end(stray, &mut ran);
        }
        tokio::time::sleep(BETWEEN).await;
    }
    ran.into_values().collect()
}

/// One system call, so that the processes are not all read when there is nothing to find.
fn has_children() -> bool {
    let look = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    !matches!(waitid(WaitId::All, look), Err(Errno::CHILD))
}

fn end(stray: Process, ran: &mut BTreeMap<u32, String>) {
    let Some(pid) = i32::try_from(stray.pid).ok().and_then(Pid::from_raw) else {
        return;
    };
    if !stray.ended {
        // It is our unreaped child, so the number cannot be anyone else's.
        let _ = kill_process(pid, Signal::KILL);
        ran.insert(stray.pid, stray.program);
    }
    // Reaped now if it has ended, otherwise in a later pass or sample.
    let _ = waitpid(Some(pid), WaitOptions::NOHANG);
}

fn children_of(parent: u32) -> Vec<Process> {
    let entries = fs::read_dir("/proc").into_iter().flatten().flatten();
    let pids = entries.filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok());
    pids.filter_map(|pid| fs::read_to_string(format!("/proc/{pid}/stat")).ok())
        .filter_map(|stat| process(&stat))
        .filter(|process| process.parent == parent)
        .collect()
}

/// Reads `pid (program) state parent ...`; the program's name may hold spaces and parentheses.
fn process(stat: &str) -> Option<Process> {
    let (pid, rest) = stat.split_once(" (")?;
    let (program, rest) = rest.rsplit_once(") ")?;
    let mut fields = rest.split(' ');
    let ended = matches!(fields.next()?, "Z" | "X");
    Some(Process {
        pid: pid.parse().ok()?,
        parent: fields.next()?.parse().ok()?,
        ended,
        program: program.to_owned(),
    })
}

#[cfg(test)]
mod tests;
