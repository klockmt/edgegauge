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

#[derive(Debug, Default)]
pub(super) struct Found {
    /// The files to read, in a stable order: the directories as configured, names sorted.
    pub files: Vec<PathBuf>,
    pub refused: Vec<Refusal>,
}

/// The user the agent runs as; root when `/proc` does not say, which only narrows what is accepted.
pub(super) fn agent_uid() -> u32 {
    fs::metadata("/proc/self").map_or(0, |metadata| metadata.uid())
}

pub(super) fn find(settings: &PluginSettings, agent_uid: u32) -> Found {
    let mut found = Found::default();
    for dir in &settings.metrics_dirs {
        list(dir, agent_uid, &mut found);
    }
    limit(&mut found);
    found
}

fn limit(found: &mut Found) {
    if let Some(path) = found.files.get(MAX_PLUGINS) {
        let why = format!("more than {MAX_PLUGINS} plugins: this one and the next are ignored");
        found.refused.push(Refusal {
            path: path.clone(),
            why,
        });
        found.files.truncate(MAX_PLUGINS);
    }
}

fn list(dir: &Path, agent_uid: u32, found: &mut Found) {
    let names = match names(dir, agent_uid) {
        Ok(names) => names,
        Err(why) => {
            found.refused.extend(why.map(|why| Refusal {
                path: dir.to_owned(),
                why,
            }));
            return;
        }
    };
    let mut seen: BTreeSet<PathBuf> = found.files.iter().cloned().collect();
    for path in names.iter().map(|name| dir.join(name)) {
        match consider(&path, agent_uid) {
            Ok(true) if seen.insert(path.clone()) => found.files.push(path),
            Ok(_) => {}
            Err(why) => found.refused.push(Refusal { path, why }),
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

/// Whether the entry is a plugin's file. The file itself is checked once it is open.
fn consider(path: &Path, agent_uid: u32) -> Result<bool, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if is_leftover(&name) || !name.ends_with(".json") {
        return Ok(false);
    }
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
