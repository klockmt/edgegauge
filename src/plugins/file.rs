//! Reads one report of `metrics.d`.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, SystemTime};

use super::sources::trust;
use super::{Failed, Ran};
use crate::api::PluginFailure;
use crate::plugin_format::Report;

/// Linux's value on x86_64 and aarch64; std has no name for it and `libc` is not a dependency.
/// Without it, opening a FIFO waits for a writer that may never come.
const O_NONBLOCK: i32 = 0o4000;

/// The report in `path`, as of `now`. The checks are made on the open file, so a writer that
/// replaces it meanwhile changes nothing.
pub(super) fn read(path: &Path, now: SystemTime, agent_uid: u32, max_bytes: usize) -> Ran {
    let mut options = OpenOptions::new();
    let file = match options.read(true).custom_flags(O_NONBLOCK).open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ran::Gone,
        Err(e) => return Ran::failed(PluginFailure::Invalid, format!("cannot open: {e}")),
    };
    match contents(file, agent_uid, max_bytes) {
        Ok((bytes, modified)) => Ran::Reported(accept(&bytes, modified, now)),
        Err(ran) => *ran,
    }
}

/// The bytes of a trusted file and when it was written.
type Contents = (Vec<u8>, SystemTime);

fn contents(file: File, agent_uid: u32, max_bytes: usize) -> Result<Contents, Box<Ran>> {
    let failed = |failure, why| Box::new(Ran::failed(failure, why));
    let unreadable = |e| failed(PluginFailure::Invalid, format!("cannot read: {e}"));
    let refused = |why| Box::new(Ran::Refused(why));
    let metadata = file.metadata().map_err(unreadable)?;
    if !metadata.is_file() {
        return Err(refused("not a regular file".to_owned()));
    }
    trust(&metadata, agent_uid).map_err(refused)?;
    let modified = metadata.modified().map_err(unreadable)?;
    let mut bytes = Vec::new();
    let mut capped = file.take(max_bytes as u64 + 1);
    capped.read_to_end(&mut bytes).map_err(unreadable)?;
    if bytes.len() > max_bytes {
        let why = format!("more than {max_bytes} bytes");
        return Err(failed(PluginFailure::OutputTooLarge, why));
    }
    Ok((bytes, modified))
}

fn accept(bytes: &[u8], modified: SystemTime, now: SystemTime) -> Result<Report, Failed> {
    let report = Report::parse(bytes).map_err(|e| Failed::invalid(e.0))?;
    let Some(ttl_s) = report.ttl_s else {
        let why = "no ttl_s: expected one in a metrics.d file".to_owned();
        return Err(Failed::invalid(why).of(&report));
    };
    let apart = apart(modified, now);
    if apart > Duration::from_secs(u64::from(ttl_s)) {
        let why = format!("written {} s from now: ttl_s is {ttl_s}", apart.as_secs());
        return Err(Failed::new(PluginFailure::Stale, why).of(&report));
    }
    Ok(report)
}

/// The time between the two, whichever is later. A time of writing in the future comes from a
/// clock that jumped: counted by its distance, it cannot keep a report fresh for ever, and the
/// next write makes it fresh again.
fn apart(modified: SystemTime, now: SystemTime) -> Duration {
    now.duration_since(modified)
        .unwrap_or_else(|ahead| ahead.duration())
}

#[cfg(test)]
mod tests;
