//! Which files of the plugin directories are used. Whoever can write a plugin runs code as the
//! agent, and whoever can write a report says what the page shows: so only root and the agent
//! itself may have written any of them.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::{self, Metadata};
use std::io::{self, ErrorKind};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::config::PluginSettings;

/// A bound on the work of one sample.
pub(super) const MAX_PLUGINS: usize = 32;

/// What editors and package managers leave next to a file: an old or half-written version of it.
const LEFTOVERS: [&str; 15] = [
    "~",
    ".bak",
    ".orig",
    ".old",
    ".new",
    ".tmp",
    ".swp",
    ".apk-new",
    ".rpmnew",
    ".rpmsave",
    ".dpkg-new",
    ".dpkg-old",
    ".dpkg-dist",
    ".pacnew",
    ".pacsave",
];

/// A file or directory that is not used, and why.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Refusal {
    pub path: PathBuf,
    pub why: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Channel {
    Exec,
    Metrics,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Source {
    pub path: PathBuf,
    pub channel: Channel,
}

#[derive(Debug, Default)]
pub(super) struct Found {
    /// In a stable order: exec before `metrics.d`, the directories as configured, names sorted.
    pub sources: Vec<Source>,
    pub refused: Vec<Refusal>,
}

impl Found {
    fn refuse(&mut self, path: &Path, why: String) {
        let path = path.to_owned();
        self.refused.push(Refusal { path, why });
    }
}

/// The user the agent runs as; root when `/proc` does not say, which only narrows what is accepted.
pub(super) fn agent_uid() -> u32 {
    fs::metadata("/proc/self").map_or(0, |metadata| metadata.uid())
}

pub(super) fn find(settings: &PluginSettings, agent_uid: u32) -> Found {
    let mut found = Found::default();
    let exec = settings.exec_dirs.iter().map(|dir| (dir, Channel::Exec));
    let metrics = settings.metrics_dirs.iter();
    for (dir, channel) in exec.chain(metrics.map(|dir| (dir, Channel::Metrics))) {
        list(dir, channel, agent_uid, &mut found);
    }
    limit(&mut found);
    found
}

fn limit(found: &mut Found) {
    if let Some(Source { path, .. }) = found.sources.get(MAX_PLUGINS) {
        let why = format!("more than {MAX_PLUGINS} plugins: this one and the next are ignored");
        found.refuse(&path.clone(), why);
        found.sources.truncate(MAX_PLUGINS);
    }
}

fn list(dir: &Path, channel: Channel, agent_uid: u32, found: &mut Found) {
    let names = match names(dir, agent_uid) {
        Ok(names) => names,
        Err(Some(why)) => return found.refuse(dir, why),
        Err(None) => return,
    };
    let mut seen: BTreeSet<PathBuf> = found.sources.iter().map(|s| s.path.clone()).collect();
    for path in names.iter().map(|name| dir.join(name)) {
        match consider(&path, channel, agent_uid) {
            Ok(true) if seen.insert(path.clone()) => {
                found.sources.push(Source { path, channel });
            }
            Ok(_) => {}
            Err(why) => found.refuse(&path, why),
        }
    }
}

/// The sorted names in a trusted directory. `Err(None)`: there is no such directory.
fn names(dir: &Path, agent_uid: u32) -> Result<Vec<OsString>, Option<String>> {
    let metadata = fs::metadata(dir).map_err(|e| missing(&e))?;
    trust(&metadata, agent_uid)?;
    let entries = fs::read_dir(dir).map_err(|e| missing(&e))?;
    let mut names: Vec<OsString> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.file_name()))
        .collect();
    names.sort();
    Ok(names)
}

fn missing(error: &io::Error) -> Option<String> {
    (error.kind() != ErrorKind::NotFound).then(|| format!("cannot read the directory: {error}"))
}

/// Whether the entry is a plugin's file; `Err`: it would be, but cannot be trusted.
fn consider(path: &Path, channel: Channel, agent_uid: u32) -> Result<bool, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if is_leftover(&name) {
        return Ok(false);
    }
    match channel {
        Channel::Exec => program(path, agent_uid),
        // The file itself is checked once it is open.
        Channel::Metrics if name.ends_with(".json") => check_link(path, agent_uid).map(|()| true),
        Channel::Metrics => Ok(false),
    }
}

/// Subdirectories and files without an execute bit are not plugins.
fn program(path: &Path, agent_uid: u32) -> Result<bool, String> {
    // A link to nothing is reported as such.
    let unseen = |e| check_link(path, agent_uid).and(Err(format!("cannot look at it: {e}")));
    let metadata = fs::metadata(path).or_else(unseen)?;
    if metadata.is_dir() {
        return Ok(false);
    }
    if !metadata.is_file() {
        return Err("not a regular file".to_owned());
    }
    if metadata.mode() & 0o111 == 0 {
        return Ok(false);
    }
    trust(&metadata, agent_uid)?;
    check_link(path, agent_uid)?;
    Ok(true)
}

/// A link is as trustworthy as the directory its target is in.
fn check_link(path: &Path, agent_uid: u32) -> Result<(), String> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink()) {
        return Ok(());
    }
    let cannot = |e: io::Error| format!("cannot follow the link: {e}");
    let target = fs::canonicalize(path).map_err(cannot)?;
    let parent = target.parent().unwrap_or(Path::new("/"));
    trust(&fs::metadata(parent).map_err(cannot)?, agent_uid)
        .map_err(|why| format!("the link's target directory has {why}"))
}

pub(super) fn trust(metadata: &Metadata, agent_uid: u32) -> Result<(), String> {
    distrust(metadata.mode(), metadata.uid(), agent_uid).map_or(Ok(()), Err)
}

/// Why these permissions let someone else write. An ACL that grants writing shows up in the
/// group's bits.
fn distrust(mode: u32, owner: u32, agent_uid: u32) -> Option<String> {
    if mode & 0o022 != 0 {
        let bits = mode & 0o7777;
        return Some(format!(
            "mode {bits:04o}: expected no write for group and others"
        ));
    }
    (owner != 0 && owner != agent_uid)
        .then(|| format!("owner uid {owner}: expected root or the agent's user"))
}

/// Hidden files are the temporary files of atomic writes and editors' swap files.
fn is_leftover(name: &str) -> bool {
    name.starts_with('.')
        || name.starts_with('#')
        || LEFTOVERS.iter().any(|end| name.ends_with(end))
}

#[cfg(test)]
mod tests;
