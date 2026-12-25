use std::fs;
use std::time::Instant;

use super::*;
use crate::plugins::testing::{dir, print_report, report, script};
use crate::testing::TempDir;

/// Long enough that a busy machine does not time a well-behaved plugin out.
const PATIENT: Limits = Limits {
    timeout: Duration::from_secs(60),
    grace: Duration::from_secs(30),
    max_bytes: 4096,
};
/// For plugins that hang: long enough for their first lines to run on a busy machine.
const HASTY: Limits = Limits {
    timeout: Duration::from_secs(3),
    ..PATIENT
};
/// Writes its pid and that of a child to the plugin's directory.
const FORK: &str = "d=${0%/*}; echo $$ > $d/self; sleep 60 & echo $! > $d/child\n";

async fn run_script(dir: &TempDir, body: &str, limits: Limits) -> Run {
    run(script(dir, "plugin", body), limits).await
}

fn failure(run: Run) -> (PluginFailure, String) {
    assert!(run.stuck.is_none());
    let failed = run.report.expect_err("a failure");
    (failed.failure, failed.why)
}

fn text_of(dir: &TempDir, name: &str) -> String {
    fs::read_to_string(dir.path().join(name)).expect("a file the plugin wrote")
}

fn pid(dir: &TempDir, name: &str) -> u32 {
    text_of(dir, name).trim().parse().expect("a pid")
}

/// Neither running nor, once its new parent has reaped it, a zombie.
fn assert_gone(pid: u32) {
    let stat = format!("/proc/{pid}/stat");
    let deadline = Instant::now() + Duration::from_secs(20);
    while let Ok(text) = fs::read_to_string(&stat) {
        let zombie = text
            .rsplit(')')
            .next()
            .is_some_and(|s| s.trim_start().starts_with('Z'));
        if zombie {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "process {pid} still runs: {text}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Our own child is reaped by us: not even a zombie may stay.
fn assert_reaped(pid: u32) {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"));
    let ours = format!(") Z {} ", std::process::id());
    assert!(!stat.is_ok_and(|s| s.contains(&ours)), "{pid} is a zombie");
}

#[tokio::test]
async fn takes_the_report_it_prints() {
    let dir = dir("success");
    let run = run_script(&dir, &print_report("phone"), PATIENT).await;
    assert!(run.stuck.is_none());
    assert_eq!(run.report.unwrap().id, "phone");
}

#[tokio::test]
async fn gives_a_clean_environment_no_stdin_and_its_own_group() {
    let dir = dir("clean");
    let body = format!(
        "d=${{0%/*}}; env > $d/env; readlink /proc/$$/fd/0 > $d/stdin; pwd > $d/cwd\n\
         echo $$ > $d/self; cut -d' ' -f5 /proc/$$/stat > $d/group\n{}",
        print_report("a")
    );
    assert!(run_script(&dir, &body, PATIENT).await.report.is_ok());
    assert_only_our_variables(&text_of(&dir, "env"));
    assert_eq!(text_of(&dir, "stdin"), "/dev/null\n");
    assert_eq!(text_of(&dir, "cwd"), "/\n");
    assert_eq!(pid(&dir, "group"), pid(&dir, "self"));
}

/// The two we set, and those the shell adds by itself.
fn assert_only_our_variables(env: &str) {
    let ours = ["PATH=", "LC_ALL=", "PWD=", "SHLVL=", "_=", "OLDPWD="];
    let known = |line: &str| ours.iter().any(|name| line.starts_with(name));
    assert!(env.lines().all(known), "{env}");
    assert!(env.contains(&format!("PATH={SEARCH_PATH}\n")), "{env}");
    assert!(env.contains("LC_ALL=C.UTF-8\n"), "{env}");
}

#[tokio::test]
async fn an_error_exit_is_a_failure_even_with_a_report() {
    let dir = dir("error");
    let body = format!("{}\necho 'no battery' >&2; exit 3", print_report("a"));
    let (failure, why) = failure(run_script(&dir, &body, PATIENT).await);
    assert_eq!(failure, PluginFailure::ExitStatus);
    assert_eq!(why, "exit status: 3; stderr: no battery\n");
}

#[tokio::test]
async fn a_signal_or_a_missing_interpreter_is_a_failure() {
    let dir = dir("signal");
    let killed = run_script(&dir, "kill -9 $$", PATIENT).await;
    assert_eq!(failure(killed).0, PluginFailure::ExitStatus);
    let missing = run(dir.path().join("none"), PATIENT).await;
    let (failure, why) = failure(missing);
    assert_eq!(failure, PluginFailure::ExitStatus);
    assert!(why.starts_with("cannot start"), "{why}");
}

#[tokio::test]
async fn refuses_what_is_not_a_report() {
    let dir = dir("garbage");
    let wrong_schema = print_report("a").replace("plugin/v1", "plugin/v2");
    let two = format!("{0}; {0}", print_report("a"));
    let bodies = [
        "true",
        "echo '{'",
        r"printf '\377\376'",
        &wrong_schema,
        &two,
    ];
    for (number, body) in bodies.iter().enumerate() {
        let program = script(&dir, &number.to_string(), body);
        let (failure, _) = failure(run(program, PATIENT).await);
        assert_eq!(failure, PluginFailure::Invalid, "{body}");
    }
}

#[tokio::test]
async fn takes_exactly_the_cap_and_no_more() {
    let dir = dir("cap");
    let text = report("a");
    let spaces = PATIENT.max_bytes - text.len();
    let body = |spaces| format!("printf '%s%{spaces}s' '{text}' ''");
    let fits = run(script(&dir, "fits", &body(spaces)), PATIENT).await;
    assert!(fits.report.is_ok(), "{:?}", fits.report);
    let over = run(script(&dir, "over", &body(spaces + 1)), PATIENT).await;
    assert_eq!(failure(over).0, PluginFailure::OutputTooLarge);
}

#[tokio::test]
async fn ends_the_group_of_an_endless_printer() {
    let dir = dir("endless");
    let run = run_script(&dir, &format!("{FORK}exec yes"), PATIENT).await;
    assert_eq!(failure(run).0, PluginFailure::OutputTooLarge);
    assert_reaped(pid(&dir, "self"));
    assert_gone(pid(&dir, "child"));
}

#[tokio::test]
async fn ends_the_group_of_a_plugin_that_hangs() {
    let dir = dir("hang");
    let run = run_script(&dir, &format!("{FORK}echo stuck >&2; sleep 60"), HASTY).await;
    let (failure, why) = failure(run);
    assert_eq!(failure, PluginFailure::Timeout);
    assert_eq!(why, "still running or printing after 3s; stderr: stuck\n");
    assert_reaped(pid(&dir, "self"));
    assert_gone(pid(&dir, "child"));
}

#[tokio::test]
async fn does_not_wait_for_a_child_that_outlives_the_plugin() {
    let dir = dir("outlives");
    let detached = "d=${0%/*}; sleep 60 >/dev/null 2>&1 & echo $! > $d/child\n";
    for body in [FORK, detached] {
        let started = Instant::now();
        let body = format!("{body}{}", print_report("a"));
        assert!(run_script(&dir, &body, PATIENT).await.report.is_ok());
        assert!(started.elapsed() < Duration::from_secs(30), "{body}");
        assert_gone(pid(&dir, "child"));
    }
}

#[tokio::test]
async fn ends_the_group_when_the_plugin_fails() {
    let dir = dir("fails-forked");
    let run = run_script(&dir, &format!("{FORK}exit 1"), PATIENT).await;
    assert_eq!(failure(run).0, PluginFailure::ExitStatus);
    assert_gone(pid(&dir, "child"));
}

#[tokio::test]
async fn does_not_wait_for_a_process_that_left_the_group() {
    let dir = dir("escapes");
    // The plugin ends only once the process leads a group of its own, or it would die with ours.
    let escape = "d=${0%/*}; setsid sleep 60 & echo $! > $d/escaped\n\
                  until [ \"$(cut -d' ' -f5 /proc/$!/stat)\" = $! ]; do sleep 0.01; done";
    let body = format!("{escape}\n{}", print_report("a"));
    let run = run_script(&dir, &body, HASTY).await;
    let escaped = pid(&dir, "escaped");
    // Out of the agent's reach, so the test ends it.
    Group(group_of(escaped)).end();
    assert_eq!(failure(run).0, PluginFailure::Timeout);
}

#[tokio::test]
async fn reads_away_more_stderr_than_it_keeps() {
    let dir = dir("noisy");
    let noise = "head -c 1000000 /dev/zero >&2";
    let run = run_script(&dir, &format!("{noise}; {}", print_report("a")), PATIENT).await;
    assert!(run.report.is_ok(), "{:?}", run.report);
    let run = run_script(&dir, &format!("{noise}; exit 1"), PATIENT).await;
    let (_, why) = failure(run);
    assert!(why.len() < STDERR_HEAD as usize + 100, "{}", why.len());
}

#[tokio::test]
async fn ends_the_group_of_a_run_that_is_cancelled() {
    let dir = dir("cancelled");
    let program = script(&dir, "plugin", &format!("{FORK}sleep 60"));
    let written = async {
        while !fs::read_to_string(dir.path().join("child")).is_ok_and(|t| t.ends_with('\n')) {
            time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::select! {
        run = run(program, PATIENT) => panic!("ended: {:?}", run.report),
        () = written => {}
    }
    assert_gone(pid(&dir, "self"));
    assert_gone(pid(&dir, "child"));
}

#[tokio::test]
async fn gives_back_a_process_that_does_not_end_in_time() {
    let mut command = command(Path::new("/bin/sh"));
    let child = command.args(["-c", "sleep 60"]).spawn().unwrap();
    let pid = child.id().unwrap();
    let mut child = reap(child, Duration::ZERO).await.expect("still running");
    Group(group_of(pid)).end();
    assert!(!child.wait().await.unwrap().success());
}

#[tokio::test]
async fn ends_what_is_left_before_the_plugin_is_reaped() {
    let mut command = command(Path::new("/bin/sh"));
    let mut child = command.args(["-c", "sleep 60 & echo $!"]).spawn().unwrap();
    let leader = child.id().unwrap();
    let mut left = String::new();
    let mut stdout = child.stdout.take().unwrap().take(16);
    let mut group = Group(group_of(leader));
    let read = stdout.read_to_string(&mut left);
    let ((), read) = tokio::join!(group.end_after_leader(), read);
    read.unwrap();
    assert_gone(left.trim().parse().unwrap());
    let stat = fs::read_to_string(format!("/proc/{leader}/stat")).expect("not yet reaped");
    assert!(stat.contains(") Z "), "{stat}");
    assert!(child.wait().await.unwrap().success());
}

#[test]
fn never_names_every_process_or_the_agents_own_group() {
    assert_eq!(group_of(0), None);
    assert_eq!(group_of(1), None);
    assert_eq!(group_of(u32::MAX), None);
    assert_eq!(group_of(4242), Pid::from_raw(4242));
}
