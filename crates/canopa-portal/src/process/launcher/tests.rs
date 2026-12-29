use crate::process::DialogProcess;
use rustix::io::fcntl_dupfd_cloexec;
use std::{
    fs,
    io::{Seek, Write},
    os::fd::{AsFd, AsRawFd, OwnedFd},
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::io::AsyncReadExt;

fn shell(script: String) -> DialogProcess {
    DialogProcess {
        executable: "/bin/sh".into(),
        arguments: vec!["-c".into(), script.into()],
    }
}
/// An open file with a number of at least `lowest`.
fn file(text: &str, lowest: i32) -> OwnedFd {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(text.as_bytes()).unwrap();
    file.rewind().unwrap();
    fcntl_dupfd_cloexec(file, lowest).unwrap()
}
fn launcher_task() -> PathBuf {
    fs::read_dir("/proc/self/task")
        .unwrap()
        .map(|task| task.unwrap().path())
        .find(|task| fs::read(task.join("comm")).unwrap() == b"helper-launcher\n")
        .unwrap()
}
/// The signals blocked according to a `status` file.
fn blocked(status: &str) -> u64 {
    let mask = status
        .lines()
        .find_map(|line| line.strip_prefix("SigBlk:"))
        .unwrap();
    u64::from_str_radix(mask.trim(), 16).unwrap()
}
async fn eventually(what: &str, condition: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what}"));
}

#[tokio::test]
async fn helpers_receive_only_their_descriptors_under_the_same_numbers() {
    let (first, second, other) = (file("first ", 3), file("second ", 90), file("other", 40));
    let numbers = [first.as_raw_fd(), second.as_raw_fd()];
    let script = format!(
        "cat /proc/self/fd/{0} /proc/self/fd/{1}; for fd in /proc/$$/fd/*; do if [ -e $fd ]; then echo ${{fd##*/}}; fi; done",
        numbers[0], numbers[1]
    );
    let mut child = shell(script)
        .spawn_inheriting("--test", None, &[second.as_fd(), first.as_fd()])
        .unwrap();
    let mut output = String::new();
    let mut pipe = child.stdout.take().unwrap();
    pipe.read_to_string(&mut output).await.unwrap();
    assert!(child.wait().await.unwrap().success());

    let open = output.strip_prefix("first second ").unwrap().lines();
    let mut open: Vec<i32> = open.map(|fd| fd.parse().unwrap()).collect();
    open.sort();
    assert_eq!(open, [0, 1, 2, numbers[0], numbers[1]]);
    drop(other);
}

#[tokio::test]
async fn the_launcher_keeps_no_descriptor_of_the_process() {
    let _file = file("an application's file", 3);
    assert!(shell("true".into()).spawn("--test", None).is_ok());
    let table = launcher_task().join("fd");
    // Other tests launch helpers at the same time, which opens some briefly.
    eventually("the launcher holds descriptors", || {
        fs::read_dir(&table).unwrap().count() == 3
    })
    .await;
}

#[tokio::test]
async fn signals_reach_the_process_and_its_helpers_but_not_the_launcher() {
    let mut child = shell("exec cat /proc/self/status".into())
        .spawn("--test", None)
        .unwrap();
    let mut status = String::new();
    let mut pipe = child.stdout.take().unwrap();
    pipe.read_to_string(&mut status).await.unwrap();
    assert_eq!(blocked(&status), 0);
    let stop = [libc::SIGTERM, libc::SIGHUP, libc::SIGINT]
        .map(|signal| 1 << (signal - 1))
        .iter()
        .sum::<u64>();
    let launcher = fs::read_to_string(launcher_task().join("status")).unwrap();
    assert_eq!(blocked(&launcher) & stop, stop);
}

#[tokio::test]
async fn a_failed_launch_reports_its_error_and_leaves_the_launcher_working() {
    let missing = DialogProcess {
        executable: PathBuf::from("/nonexistent/helper"),
        arguments: vec![],
    };
    let descriptor = file("", 3);
    let error = missing
        .spawn_inheriting("--test", None, &[descriptor.as_fd()])
        .err()
        .unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    let mut child = shell("exit 3".into()).spawn("--test", None).unwrap();
    assert_eq!(child.wait().await.unwrap().code(), Some(3));
}

#[tokio::test]
async fn dropping_a_helper_ends_and_collects_it() {
    let mut child = shell("exec sleep 60".into()).spawn("--test", None).unwrap();
    let process = format!("/proc/{}", child.id().unwrap());
    // A cancelled wait must not lose the child.
    let waited = tokio::time::timeout(Duration::from_millis(50), child.wait()).await;
    assert!(waited.is_err() && Path::new(&process).exists());
    drop(child);
    eventually("the helper remains", || !Path::new(&process).exists()).await;
}
