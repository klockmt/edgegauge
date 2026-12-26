use std::os::unix::fs::symlink;
use std::process::Command;

use super::*;
use crate::plugins::testing::{chmod, dir, metrics, script, settings};
use crate::testing::TempDir;

fn found(dirs: &[&Path]) -> Found {
    find(&settings(&[], dirs), agent_uid())
}

fn names_of(sources: &[Source]) -> Vec<String> {
    let name = |s: &Source| s.path.file_name().unwrap().to_string_lossy().into_owned();
    sources.iter().map(name).collect()
}

#[test]
fn lists_the_directories_in_order_and_names_sorted() {
    let (first, second) = (dir("first"), dir("second"));
    for name in ["b.json", "a.json"] {
        metrics(&first, name, "");
    }
    metrics(&second, "0.json", "");
    let found = found(&[first.path(), second.path(), first.path()]);
    assert_eq!(names_of(&found.sources), ["a.json", "b.json", "0.json"]);
    assert_eq!(found.refused, []);
}

#[test]
fn lists_programs_before_metrics_files() {
    let (exec, files) = (dir("exec"), dir("files"));
    script(&exec, "b", "true");
    script(&exec, "a.sh", "true");
    metrics(&files, "0.json", "");
    let found = find(&settings(&[exec.path()], &[files.path()]), agent_uid());
    assert_eq!(names_of(&found.sources), ["a.sh", "b", "0.json"]);
    let channels: Vec<Channel> = found.sources.iter().map(|s| s.channel).collect();
    assert_eq!(channels, [Channel::Exec, Channel::Exec, Channel::Metrics]);
}

/// One program to run among everything that must not be.
fn mixed_programs() -> TempDir {
    let dir = dir("programs");
    for name in ["good", ".hidden", "old~", "a.bak", "group", "others"] {
        script(&dir, name, "true");
    }
    chmod(&dir.path().join("group"), 0o775);
    chmod(&dir.path().join("others"), 0o757);
    metrics(&dir, "readme", "not executable");
    fs::create_dir(dir.path().join("subdirectory")).unwrap();
    symlink("/nowhere", dir.path().join("dangling")).unwrap();
    let fifo = Command::new("mkfifo").arg(dir.path().join("fifo")).status();
    assert!(fifo.unwrap().success());
    dir
}

#[test]
fn runs_only_executables_nobody_else_can_write() {
    let dir = mixed_programs();
    let found = find(&settings(&[dir.path()], &[]), agent_uid());
    assert_eq!(names_of(&found.sources), ["good"]);
    let refused = found.refused.iter().map(|r| r.path.file_name().unwrap());
    let refused: Vec<_> = refused.collect();
    assert_eq!(refused, ["dangling", "fifo", "group", "others"]);
}

#[test]
fn leaves_out_temporary_files_leftovers_and_other_names() {
    let dir = dir("leftovers");
    for name in [
        ".a.json",
        "#a.json#",
        "a.json~",
        "a.json.bak",
        "a.json.tmp",
        "a.txt",
    ] {
        metrics(&dir, name, "");
    }
    let found = found(&[dir.path()]);
    assert_eq!(found.sources, []);
    assert_eq!(found.refused, []);
}

#[test]
fn a_missing_directory_is_not_worth_a_word() {
    let dir = dir("missing");
    let found = found(&[&dir.path().join("none")]);
    assert_eq!((found.sources.len(), found.refused.len()), (0, 0));
}

#[test]
fn refuses_a_directory_others_can_write_to() {
    let dir = dir("open");
    metrics(&dir, "a.json", "");
    for mode in [0o775, 0o757, 0o1777] {
        chmod(dir.path(), mode);
        let found = found(&[dir.path()]);
        assert_eq!(found.sources.len(), 0, "{mode:o}");
        assert_eq!(found.refused[0].path, dir.path(), "{mode:o}");
    }
}

#[test]
fn refuses_a_path_that_is_not_a_directory() {
    let dir = dir("not-a-dir");
    let file = metrics(&dir, "a.json", "");
    let found = found(&[&file]);
    assert_eq!(found.sources.len(), 0);
    assert!(
        found.refused[0]
            .why
            .starts_with("cannot read the directory")
    );
}

#[test]
fn follows_a_link_only_into_a_trusted_directory() {
    let (plugins, trusted, open) = (dir("links"), dir("trusted"), dir("untrusted"));
    symlink(metrics(&trusted, "a", ""), plugins.path().join("a.json")).unwrap();
    symlink(metrics(&open, "b", ""), plugins.path().join("b.json")).unwrap();
    symlink("/nowhere/c", plugins.path().join("c.json")).unwrap();
    chmod(open.path(), 0o777);
    let found = found(&[plugins.path()]);
    assert_eq!(names_of(&found.sources), ["a.json"]);
    assert!(
        found.refused[0]
            .why
            .contains("target directory has mode 0777")
    );
    assert!(found.refused[1].why.starts_with("cannot follow the link"));
}

/// Whoever may rename a directory on the way decides what is run.
#[test]
fn refuses_a_link_that_passes_through_an_open_directory() {
    let (plugins, open, trusted) = (dir("links2"), dir("open2"), dir("trusted2"));
    let inner = open.path().join("inner");
    fs::create_dir(&inner).unwrap();
    chmod(&inner, 0o755);
    script(&trusted, "good", "true");
    fs::copy(trusted.path().join("good"), inner.join("tool")).unwrap();
    symlink(trusted.path().join("good"), open.path().join("hop")).unwrap();
    symlink(trusted.path(), open.path().join("way")).unwrap();
    chmod(open.path(), 0o777);
    symlink(inner.join("tool"), plugins.path().join("a")).unwrap();
    symlink(open.path().join("hop"), plugins.path().join("b")).unwrap();
    symlink(open.path().join("way/good"), plugins.path().join("c")).unwrap();
    symlink(trusted.path().join("good"), plugins.path().join("d")).unwrap();
    let found = find(&settings(&[plugins.path()], &[]), agent_uid());
    assert_eq!(names_of(&found.sources), ["d"]);
    assert_eq!(found.refused.len(), 3, "{:?}", found.refused);
}

#[test]
fn reads_no_more_than_the_limit() {
    let dir = dir("many");
    for number in 0..MAX_PLUGINS + 3 {
        metrics(&dir, &format!("{number:02}.json"), "");
    }
    let found = found(&[dir.path()]);
    assert_eq!(found.sources.len(), MAX_PLUGINS);
    assert_eq!(found.refused.len(), 1);
    assert_eq!(found.refused[0].path, dir.path().join("32.json"));
}

#[test]
fn trusts_only_root_and_the_agent_and_no_shared_write() {
    assert_eq!(distrust(0o100755, 0, 1000), None);
    assert_eq!(distrust(0o100644, 1000, 1000), None);
    let other = distrust(0o100644, 1001, 1000).unwrap();
    assert_eq!(other, "owner uid 1001: expected root or the agent's user");
    for mode in [0o100664, 0o100646] {
        assert!(distrust(mode, 0, 1000).is_some(), "{mode:o}");
    }
}

#[test]
fn knows_the_user_it_runs_as() {
    let dir = dir("uid");
    let file = metrics(&dir, "a.json", "");
    assert_eq!(fs::metadata(file).unwrap().uid(), agent_uid());
}

#[test]
fn knows_the_names_editors_and_packages_leave() {
    for name in [".x", "#x#", "x~", "x.swp", "x.apk-new", "x.dpkg-dist"] {
        assert!(is_leftover(name), "{name}");
    }
    for name in ["x", "x.sh", "x.json", "new", "old-phone"] {
        assert!(!is_leftover(name), "{name}");
    }
}
