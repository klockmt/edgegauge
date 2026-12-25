//! Helpers of the plugin tests: directories and files with the permissions the agent asks for,
//! whatever the umask.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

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

pub(super) fn settings(exec: &[&Path], metrics: &[&Path]) -> PluginSettings {
    let owned = |dirs: &[&Path]| dirs.iter().map(|dir| dir.to_path_buf()).collect();
    PluginSettings {
        exec_dirs: owned(exec),
        metrics_dirs: owned(metrics),
    }
}
