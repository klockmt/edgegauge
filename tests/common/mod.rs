//! What the end-to-end tests of the plugins share.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// An empty directory under cargo's for tests, writable by us alone, as the agent asks.
pub fn fresh_dir(label: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(label);
    // What an earlier run left, its history included.
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

/// An executable shell script. Another process writes it: a write handle of our own, inherited
/// by a test forking at the same time, would make its `exec` fail with "text file busy".
pub fn script(dir: &Path, name: &str, body: &str) {
    let write = r#"printf '%s\n' '#!/bin/sh' "$2" > "$1" && chmod 755 "$1""#;
    let status = Command::new("/bin/sh")
        .args(["-c", write, "sh"])
        .arg(dir.join(name))
        .arg(body)
        .status();
    assert!(status.unwrap().success(), "{name}");
}

/// A plugin that prints the phone's report.
#[allow(dead_code, reason = "not every test file uses every helper")]
pub fn phone_plugin(dir: &Path) {
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugin-phone.json");
    script(dir, "phone", &format!("exec cat '{fixture}'"));
}
