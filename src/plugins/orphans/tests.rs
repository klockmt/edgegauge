//! What can be tested without becoming a reaper, which would end the children of other tests:
//! `tests/orphans.rs` has a process of its own for that.

use std::process::Command;

use super::*;

#[test]
fn reads_a_process_whatever_its_name_holds() {
    let stat = "41 (a) Z) 1 (b) S 7 41 41 0 -1";
    let read = process(stat).unwrap();
    assert_eq!((read.pid, read.parent, read.ended), (41, 7, false));
    assert_eq!(read.program, "a) Z) 1 (b");
    assert!(process("42 (x) Z 7 1").unwrap().ended);
    assert_eq!(process("nonsense"), None);
}

#[test]
fn finds_our_own_children() {
    let mut child = Command::new("sleep").arg("60").spawn().unwrap();
    assert!(has_children());
    let found = children_of(std::process::id());
    let mine = found.iter().find(|c| c.pid == child.id());
    assert_eq!(mine.map(|c| c.program.as_str()), Some("sleep"));
    child.kill().unwrap();
    child.wait().unwrap();
}

/// The kernel keeps 15 bytes of a program's name, and may cut a letter in two.
#[test]
fn finds_a_child_whose_name_is_not_utf8() {
    let sleep = Command::new("sh").args(["-c", "command -v sleep"]).output();
    let sleep = String::from_utf8(sleep.unwrap().stdout).unwrap();
    let dir = crate::testing::TempDir::new("odd-name");
    let program = dir.path().join("aaaaaaaaaaaaaa\u{e9}");
    std::os::unix::fs::symlink(sleep.trim(), &program).unwrap();
    let mut child = Command::new(program).arg("60").spawn().unwrap();
    let found = children_of(std::process::id());
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(found.iter().any(|c| c.pid == child.id()));
}

#[test]
fn a_test_is_nobodys_reaper() {
    assert!(!adopts());
}
