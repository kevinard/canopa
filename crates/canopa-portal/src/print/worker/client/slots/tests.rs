use super::*;
use std::os::fd::AsFd;

/// A process that holds the slot, as a print worker or converter does.
fn worker(lease: &Lease) -> std::process::Child {
    std::process::Command::new("/usr/bin/sleep")
        .arg("60")
        .stdin(lease.lock.as_fd().try_clone_to_owned().unwrap())
        .spawn()
        .unwrap()
}
fn stop(mut child: std::process::Child) {
    child.kill().unwrap();
    child.wait().unwrap();
}

#[tokio::test]
async fn stuck_workers_refuse_more_until_they_exit() {
    let directory = tempfile::tempdir().unwrap();
    let slots = Slots::at(directory.path().join("workers"));
    let admit = async || {
        let lease = slots.reserve().await?;
        anyhow::Ok(lease.expect("configured slots"))
    };

    // Supervised workers only share the total.
    let mut running = Vec::new();
    for _ in 0..SLOTS {
        running.push(admit().await.unwrap());
    }
    assert!(admit().await.is_err());
    drop(running);

    let mut children = Vec::new();
    for _ in 0..STUCK_LIMIT {
        let lease = admit().await.unwrap();
        children.push(worker(&lease));
        lease.owner.abandon().unwrap();
    }
    let error = admit().await.err().unwrap().to_string();
    assert!(error.contains("2 earlier print worker(s)"), "{error}");

    // One worker left leaves room for a single other one.
    stop(children.pop().unwrap());
    let lease = admit().await.unwrap();
    assert!(admit().await.is_err());
    drop(lease);
    stop(children.pop().unwrap());
    let both = (admit().await.unwrap(), admit().await.unwrap());
    drop(both);
}

#[tokio::test]
async fn a_worker_whose_backend_is_gone_is_stuck() {
    let directory = tempfile::tempdir().unwrap();
    let slots = Slots::at(directory.path().to_owned());
    let lease = slots.reserve().await.unwrap().unwrap();
    let child = worker(&lease);
    let mut backend = std::process::Command::new("/usr/bin/true").spawn().unwrap();
    let record = serde_json::to_vec(&Process::read(backend.id()).unwrap()).unwrap();
    backend.wait().unwrap();
    lease.owner.abandon().unwrap();
    lease.owner.0.write_all_at(&record, 0).unwrap();
    drop(lease);

    let second = slots.reserve().await.unwrap().unwrap();
    assert!(slots.reserve().await.is_err());
    drop(second);
    stop(child);
}

/// One backend: it cancels two snapshots of a file whose close never returns, and
/// exits without them. `scripts/test-print-worker-limit.py` runs it repeatedly.
#[tokio::test]
#[ignore = "requires the portal executable and a stalled filesystem"]
async fn native_stalled_backend() {
    let source = std::env::var_os("CANOPA_PRINT_STALLED_SOURCE").unwrap();
    let mut client = super::super::Client::new(crate::process::DialogProcess {
        executable: std::env::var_os("CANOPA_PRINT_BINARY").unwrap().into(),
        arguments: vec![],
    });
    client.slots = Slots::at(std::env::var_os("CANOPA_PRINT_SLOTS").unwrap().into());
    let (cancel, cancelled) = tokio::sync::watch::channel(false);
    let snapshot = || {
        let file = File::open(&source).unwrap();
        client.snapshot(file.into(), cancelled.clone())
    };
    let (first, second, ()) = tokio::join!(snapshot(), snapshot(), async {
        tokio::time::sleep(Duration::from_secs(2)).await;
        cancel.send_replace(true);
    });
    for result in [first, second] {
        println!(
            "snapshot={}",
            result.map_or_else(|error| error.to_string(), |_| "complete".into())
        );
    }
}
