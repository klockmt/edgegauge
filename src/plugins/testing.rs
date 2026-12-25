//! Helpers of the plugin tests: directories and files with the permissions the agent asks for,
//! whatever the umask.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::config::PluginSettings;
use crate::testing::TempDir;

pub(super) fn dir(label: &str) -> TempDir {
    let dir = TempDir::new(label);
    chmod(dir.path(), 0o755);
    dir
}

pub(super) fn chmod(path: &Path, mode: u32) {
    let permissions = fs::Permissions::from_mode(mode);
    fs::set_permissions(path, permissions).expect("new permissions");
}

/// A report with no items, valid for a minute.
pub(super) fn report(id: &str) -> String {
    format!(
        r#"{{"schema":"edgegauge.plugin/v1","id":"{id}","title":{{"en":"T","pt-BR":"T"}},"ttl_s":60,"items":[]}}"#
    )
}

pub(super) fn metrics(dir: &TempDir, name: &str, content: &str) -> PathBuf {
    let path = dir.write(name, content);
    chmod(&path, 0o644);
    path
}

/// An executable shell script. Another process writes it: a write handle of our own, inherited
/// by a test forking at the same time, would make its `exec` fail with "text file busy".
pub(super) fn script(dir: &TempDir, name: &str, body: &str) -> PathBuf {
    let path = dir.path().join(name);
    let write = r#"printf '%s\n' '#!/bin/sh' "$2" > "$1" && chmod 755 "$1""#;
    let status = Command::new("/bin/sh")
        .args(["-c", write, "sh"])
        .arg(&path)
        .arg(body)
        .status();
    assert!(status.expect("a shell").success(), "{}", path.display());
    path
}

/// The line of a script that prints [`report`].
pub(super) fn print_report(id: &str) -> String {
    format!("echo '{}'", report(id))
}

pub(super) fn settings(exec: &[&Path], metrics: &[&Path]) -> PluginSettings {
    let owned = |dirs: &[&Path]| dirs.iter().map(|dir| dir.to_path_buf()).collect();
    PluginSettings {
        exec_dirs: owned(exec),
        metrics_dirs: owned(metrics),
    }
}
