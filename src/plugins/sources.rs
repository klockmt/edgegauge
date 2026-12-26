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
    /// The file itself, when `path` is a link to it.
    pub target: PathBuf,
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
            Ok(Some(target)) if seen.insert(path.clone()) => {
                found.sources.push(Source {
                    path,
                    target,
                    channel,
                });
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

/// The plugin's file, `None` when the entry is not one; `Err`: it would be, but cannot be trusted.
fn consider(path: &Path, channel: Channel, agent_uid: u32) -> Result<Option<PathBuf>, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if is_leftover(&name) {
        return Ok(None);
    }
    match channel {
        Channel::Exec => program(path, agent_uid),
        // The file itself is checked once it is open.
        Channel::Metrics if name.ends_with(".json") => target(path, agent_uid).map(Some),
        Channel::Metrics => Ok(None),
    }
}

/// Subdirectories and files without an execute bit are not plugins.
fn program(path: &Path, agent_uid: u32) -> Result<Option<PathBuf>, String> {
    // A link to nothing is reported as such.
    let unseen = |e| target(path, agent_uid).and(Err(format!("cannot look at it: {e}")));
    if fs::metadata(path).or_else(unseen)?.is_dir() {
        return Ok(None);
    }
    let target = target(path, agent_uid)?;
    let metadata = fs::symlink_metadata(&target).map_err(|e| format!("cannot look at it: {e}"))?;
    if !metadata.is_file() {
        return Err("not a regular file".to_owned());
    }
    if metadata.mode() & 0o111 == 0 {
        return Ok(None);
    }
    trust(&metadata, agent_uid)?;
    Ok(Some(target))
}

/// The most links followed from one plugin's name.
const MOST_LINKS: usize = 16;

/// Where the entry leads, a path with no link left in it: what is checked here is what is run.
/// A link is as trustworthy as every directory on its way.
fn target(path: &Path, agent_uid: u32) -> Result<PathBuf, String> {
    let cannot = |e: io::Error| format!("cannot follow the link: {e}");
    let mut at = path.to_owned();
    for _ in 0..MOST_LINKS {
        if !fs::symlink_metadata(&at).is_ok_and(|m| m.is_symlink()) {
            return Ok(at);
        }
        let from = at.parent().unwrap_or(Path::new("/"));
        let next = from.join(fs::read_link(&at).map_err(cannot)?);
        let (Some(dir), Some(name)) = (next.parent(), next.file_name()) else {
            return Err("the link does not name a file".to_owned());
        };
        let real = fs::canonicalize(dir).map_err(cannot)?;
        trust_way(dir, agent_uid)?;
        trust_way(&real, agent_uid)?;
        at = real.join(name);
    }
    Err(format!("more than {MOST_LINKS} links one after another"))
}

/// Whether nobody else can change what is found at `dir`, by writing to it or by renaming one of
/// the directories above. In a sticky one, such as `/tmp`, each may rename only its own.
fn trust_way(dir: &Path, agent_uid: u32) -> Result<(), String> {
    for (above, step) in dir.ancestors().enumerate() {
        let metadata =
            fs::metadata(step).map_err(|e| format!("cannot look at the link's way: {e}"))?;
        let sticky = above > 0 && metadata.mode() & 0o1000 != 0;
        let mode = if sticky { 0 } else { metadata.mode() };
        if let Some(why) = distrust(mode, metadata.uid(), agent_uid) {
            let place = if above == 0 {
                "target directory"
            } else {
                "way"
            };
            return Err(format!("the link's {place} has {why}"));
        }
    }
    Ok(())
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
