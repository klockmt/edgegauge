//! Runs one exec plugin: a clean environment, its own process group, a time limit and a cap on
//! what it may print. Whatever it leaves behind in its group is ended with it.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};
use tokio::time;

use super::{Failed, Limits};
use crate::api::PluginFailure;
use crate::log;
use crate::plugin_format::Report;

const SEARCH_PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";
/// How much of stderr is kept for the log.
const STDERR_HEAD: u64 = 4096;

#[derive(Debug)]
pub(super) struct Run {
    pub report: Result<Report, Failed>,
    /// The process, when it has not ended even after being killed (stuck in the kernel).
    pub stuck: Option<Child>,
}

pub(super) async fn run(program: PathBuf, limits: Limits) -> Run {
    let mut child = match command(&program).spawn() {
        Ok(child) => child,
        Err(e) => return not_started(&e),
    };
    let mut group = Group(child.id());
    let mut errors = Vec::new();
    let talk = talk(&mut child, &mut group, limits.max_bytes, &mut errors);
    let output = match time::timeout(limits.timeout, talk).await {
        Ok(output) => output,
        Err(_) => Err(timed_out(limits.timeout)),
    };
    group.end();
    // In case the group could not be signalled.
    let _ = child.start_kill();
    let report = output.and_then(|output| parse(&output));
    let report = report.map_err(|failed| failed.with_stderr(&errors));
    let stuck = reap(child, limits.grace).await;
    Run { report, stuck }
}

fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .env_clear()
        .env("PATH", SEARCH_PATH)
        .env("LC_ALL", "C.UTF-8")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    command
}

fn not_started(error: &std::io::Error) -> Run {
    let why = format!("cannot start: {error}");
    Run {
        report: Err(Failed::new(PluginFailure::ExitStatus, why)),
        stuck: None,
    }
}

fn timed_out(limit: Duration) -> Failed {
    let why = format!("still running or printing after {limit:?}");
    Failed::new(PluginFailure::Timeout, why)
}

fn parse(output: &[u8]) -> Result<Report, Failed> {
    Report::parse(output).map_err(|e| Failed::invalid(e.0))
}

/// What the plugin prints, once it has ended well.
async fn talk(
    child: &mut Child,
    group: &mut Group,
    cap: usize,
    errors: &mut Vec<u8>,
) -> Result<Vec<u8>, Failed> {
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let ended = async {
        let status = child.wait().await;
        // A process left behind would hold the pipes open.
        group.end();
        status.map_err(|e| Failed::new(PluginFailure::ExitStatus, format!("cannot wait: {e}")))
    };
    let (output, (), status) =
        tokio::try_join!(read_capped(stdout, cap), keep_head(stderr, errors), ended)?;
    if !status.success() {
        return Err(Failed::new(PluginFailure::ExitStatus, status.to_string()));
    }
    Ok(output)
}

/// Fails as soon as more than `cap` bytes came, without reading the rest.
async fn read_capped(pipe: Option<impl AsyncRead + Unpin>, cap: usize) -> Result<Vec<u8>, Failed> {
    let mut output = Vec::new();
    if let Some(pipe) = pipe {
        let read = pipe.take(cap as u64 + 1).read_to_end(&mut output).await;
        let why = |e| Failed::new(PluginFailure::ExitStatus, format!("cannot read: {e}"));
        read.map_err(why)?;
    }
    if output.len() > cap {
        let why = format!("printed more than {cap} bytes");
        return Err(Failed::new(PluginFailure::OutputTooLarge, why));
    }
    Ok(output)
}

/// Keeps the start of stderr and reads the rest away, or a talkative plugin would block on a full
/// pipe. A read error only loses text meant for the log.
async fn keep_head(pipe: Option<impl AsyncRead + Unpin>, head: &mut Vec<u8>) -> Result<(), Failed> {
    if let Some(mut pipe) = pipe {
        let _ = (&mut pipe).take(STDERR_HEAD).read_to_end(head).await;
        let _ = tokio::io::copy(&mut pipe, &mut tokio::io::sink()).await;
    }
    Ok(())
}

/// The plugin's process group, ended once: by hand, or when a run is cancelled.
struct Group(Option<u32>);

impl Group {
    fn end(&mut self) {
        if let Some(target) = self.0.take().and_then(group_target) {
            kill(&target);
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.end();
    }
}

/// How `kill` names a group. Never 0 or 1: those would mean our own group and every process.
fn group_target(pgid: u32) -> Option<String> {
    (pgid > 1).then(|| format!("-{pgid}"))
}

/// std has no safe call to signal a group and `libc` is not a dependency, so the shell's own
/// `kill` does it. Busybox's does not take `--`.
fn kill(target: &str) {
    let mut shell = std::process::Command::new("/bin/sh");
    shell
        .args(["-c", "kill -9 \"$1\"", "sh", target])
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // It fails when the group is already empty, which is the usual case.
    if let Err(error) = shell.status() {
        log::error("plugin_kill_failed", &error);
    }
}

/// Waits for the killed process, so that no zombie stays. Gives it back if it does not end.
async fn reap(mut child: Child, grace: Duration) -> Option<Child> {
    match time::timeout(grace, child.wait()).await {
        Ok(_) => None,
        Err(_) => Some(child),
    }
}

#[cfg(test)]
mod tests;
