use canopa_files::{
    action_jobs::{ActionJobs, ActionRequest, CompletionStatus, Phase},
    actions::CustomAction,
    local_activity::LocalActivity,
    operation_jobs::OperationJobs,
    storage::Storage,
};
use futures_channel::oneshot;
use std::{
    fs,
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

fn wait_for<T>(mut ready: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(
            Instant::now() < deadline,
            "custom-action runtime did not settle"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn reply<T>(mut receiver: oneshot::Receiver<T>) -> T {
    wait_for(|| receiver.try_recv().unwrap())
}

fn request(directory: &Path, name: &str, script: &[u8]) -> ActionRequest {
    fs::create_dir_all(directory).unwrap();
    let path = directory.join("action.sh");
    fs::write(&path, script).unwrap();
    ActionRequest {
        action: CustomAction::new("fixture", name, "/bin/sh %f"),
        paths: Arc::new(vec![path]),
        directory: directory.to_owned(),
        resolved_directory: fs::canonicalize(directory).unwrap(),
    }
}

#[test]
fn managed_commands_require_preparation_and_refuse_observer_loss() {
    let root = tempfile::tempdir().unwrap();
    let storage = Storage::load(root.path().join("volumes.json")).unwrap();
    let (prepared, ready) = std::sync::mpsc::sync_channel(1);
    let files =
        OperationJobs::start_after_storage(root.path().join("history.sqlite3"), ready).unwrap();
    let activity = LocalActivity::default();
    let actions = ActionJobs::start_with_storage(
        activity.clone(),
        files.storage_source(),
        root.path().join("custom-actions"),
    )
    .unwrap();
    let request = request(
        root.path(),
        "Managed private command",
        b"printf 'prepared storage\\n' > prepared-result\n",
    );
    assert!(actions.submit(request.clone()).is_err());
    assert!(actions.snapshot().jobs.is_empty());
    assert!(!activity.holds_application() && !root.path().join("prepared-result").exists());
    prepared.send(Ok(storage.clone())).unwrap();
    wait_for(|| (!files.snapshot().initializing).then_some(()));
    assert!(files.snapshot().error.is_none());
    let id = reply(actions.submit(request.clone()).unwrap()).unwrap();
    let result = wait_for(|| {
        actions
            .snapshot()
            .jobs
            .into_iter()
            .find(|job| job.id == id && job.phase == Phase::Finished)
    });
    assert!(result.outcome.as_deref().unwrap().as_ref().unwrap().success);
    assert_eq!(
        fs::read(root.path().join("prepared-result")).unwrap(),
        b"prepared storage\n"
    );
    assert_eq!(actions.take_completions().len(), 1);
    wait_for(|| (!activity.holds_application()).then_some(()));
    fs::remove_file(root.path().join("prepared-result")).unwrap();
    storage.observer_lost();
    assert!(actions.submit(request).is_err());
    assert!(!root.path().join("prepared-result").exists());
    assert!(!activity.holds_application());
    assert!(reply(actions.shutdown().unwrap()).is_ok());
    assert!(reply(files.shutdown().unwrap()).is_ok());
}

#[test]
fn accepted_commands_advance_without_a_renderer() {
    let root = tempfile::tempdir().unwrap();
    let runtime = ActionJobs::start().unwrap();
    // Observing UI state is optional and must never drive queue advancement.
    drop(runtime.take_notices().unwrap());
    let frontend = runtime.clone();
    let mut blockers = Vec::new();
    for index in 0..4 {
        let directory = root.path().join(format!("block-{index}"));
        let id = reply(frontend.submit(request(&directory, "Blocked action",
            b": > ready\nwhile [ ! -e release ]; do /bin/sleep 0.02; done\nprintf 'block complete\\n'\n"
        )).unwrap()).unwrap();
        wait_for(|| directory.join("ready").exists().then_some(()));
        blockers.push((id, directory));
    }
    let marker = root.path().join("marker");
    let queued = reply(frontend.submit(request(&marker, "Captured queued action",
        b"printf 'captured stdout\\n'\nprintf 'captured stderr\\n' >&2\nprintf 'exact marker bytes\\n' > completed\n"
    )).unwrap()).unwrap();
    drop(frontend);
    wait_for(|| {
        runtime
            .snapshot()
            .jobs
            .iter()
            .any(|job| job.id == queued && job.phase == Phase::Queued)
            .then_some(())
    });
    assert!(!marker.join("completed").exists());
    assert!(runtime.snapshot().holds_application());
    assert!(reply(runtime.shutdown().unwrap()).is_err());
    fs::write(blockers[0].1.join("release"), b"release one slot").unwrap();
    let completed = wait_for(|| {
        runtime
            .snapshot()
            .jobs
            .into_iter()
            .find(|job| job.id == queued && job.phase == Phase::Finished)
    });
    assert_eq!(completed.request.action.name, "Captured queued action");
    assert_eq!(
        fs::read(marker.join("completed")).unwrap(),
        b"exact marker bytes\n"
    );
    let outcome = completed.outcome.as_deref().unwrap().as_ref().unwrap();
    assert!(outcome.success);
    assert_eq!(outcome.stdout, b"captured stdout\n");
    assert_eq!(outcome.stderr, b"captured stderr\n");
    for (_, directory) in &blockers {
        fs::write(directory.join("release"), b"release the remaining slots").unwrap();
    }
    wait_for(|| {
        runtime
            .snapshot()
            .jobs
            .iter()
            .all(|job| job.phase == Phase::Finished)
            .then_some(())
    });
    assert_eq!(runtime.take_completions().len(), 5);
    assert!(!runtime.snapshot().holds_application());
    assert!(
        runtime
            .snapshot()
            .jobs
            .iter()
            .all(|job| job.phase == Phase::Finished)
    );
    reply(runtime.shutdown().unwrap()).unwrap();
}

#[test]
fn undelivered_completions_survive_finished_row_expiry() {
    let root = tempfile::tempdir().unwrap();
    let runtime = ActionJobs::start().unwrap();
    drop(runtime.take_notices().unwrap());
    let mut action = CustomAction::new("quick", "Quick action", "/bin/true");
    action.conditions.minimum_selection = 0;
    let captured = ActionRequest {
        action,
        paths: Arc::new(vec![]),
        directory: root.path().to_owned(),
        resolved_directory: fs::canonicalize(root.path()).unwrap(),
    };
    for _ in 0..1024 {
        reply(runtime.submit(captured.clone()).unwrap()).unwrap();
    }
    wait_for(|| {
        let snapshot = runtime.snapshot();
        (snapshot.jobs.len() == 100 && snapshot.jobs.iter().all(|job| job.phase == Phase::Finished))
            .then_some(())
    });
    assert!(!runtime.snapshot().jobs.iter().any(|job| job.id == 1));
    assert_eq!(runtime.snapshot().pending_completions, 1024);
    assert!(
        reply(runtime.submit(captured.clone()).unwrap()).is_err(),
        "unhanded receipts exceeded their admission capacity"
    );
    assert!(
        reply(runtime.shutdown().unwrap()).is_err(),
        "the runtime discarded unhanded completion notices when result rows expired"
    );
    let receipts = runtime.take_completions();
    assert_eq!(receipts.len(), 1024);
    let ids: std::collections::BTreeSet<_> = receipts.iter().map(|receipt| receipt.id).collect();
    assert_eq!(ids, (1..=1024).collect());
    assert!(
        receipts
            .iter()
            .all(|receipt| receipt.title == "Quick action"
                && receipt.status == CompletionStatus::Success)
    );
    assert!(runtime.take_completions().is_empty());
    assert!(!runtime.snapshot().holds_application());
    let fresh = reply(runtime.submit(captured).unwrap()).unwrap();
    wait_for(|| {
        runtime
            .snapshot()
            .jobs
            .iter()
            .any(|job| job.id == fresh && job.phase == Phase::Finished)
            .then_some(())
    });
    let receipts = runtime.take_completions();
    assert_eq!(receipts.len(), 1);
    assert_eq!(receipts[0].id, fresh);
    assert_eq!(receipts[0].status, CompletionStatus::Success);
    reply(runtime.shutdown().unwrap()).unwrap();
}

#[test]
fn cancellation_releases_admission_capacity_and_never_runs_cancelled_queued_commands() {
    let root = tempfile::tempdir().unwrap();
    let runtime = ActionJobs::start().unwrap();
    let blocked = root.path().join("blocked");
    let captured = request(
        &blocked,
        "Gated command",
        b"printf 'started\\n' >> starts\nwhile :; do /bin/sleep 0.02; done\n",
    );
    let ids: Vec<_> = (0..1024)
        .map(|_| reply(runtime.submit(captured.clone()).unwrap()).unwrap())
        .collect();
    wait_for(|| {
        fs::read_to_string(blocked.join("starts"))
            .ok()
            .filter(|text| text.lines().count() == 4)
    });
    assert!(reply(runtime.submit(captured).unwrap()).is_err());
    for id in &ids[4..] {
        runtime.cancel(*id).unwrap();
    }
    wait_for(|| {
        let snapshot = runtime.snapshot();
        (snapshot
            .jobs
            .iter()
            .filter(|job| job.phase == Phase::Finished)
            .count()
            == 100
            && snapshot
                .jobs
                .iter()
                .filter(|job| job.phase == Phase::Running)
                .count()
                == 4)
            .then_some(())
    });
    let marker = root.path().join("after cancellation");
    let later = reply(
        runtime
            .submit(request(
                &marker,
                "Later command",
                b"printf 'accepted after refusal\\n' > completed\n",
            ))
            .unwrap(),
    )
    .unwrap();
    for id in &ids[..4] {
        runtime.cancel(*id).unwrap();
    }
    wait_for(|| {
        let snapshot = runtime.snapshot();
        snapshot
            .jobs
            .iter()
            .any(|job| job.id == later && job.phase == Phase::Finished)
            .then_some(())
    });
    wait_for(|| {
        runtime
            .snapshot()
            .jobs
            .iter()
            .all(|job| job.phase == Phase::Finished)
            .then_some(())
    });
    assert_eq!(
        fs::read_to_string(blocked.join("starts"))
            .unwrap()
            .lines()
            .count(),
        4
    );
    assert_eq!(
        fs::read(marker.join("completed")).unwrap(),
        b"accepted after refusal\n"
    );
    let receipts = runtime.take_completions();
    assert_eq!(
        receipts.len(),
        5,
        "queued cancellations must not fabricate completion notices"
    );
    for id in &ids[..4] {
        assert!(
            receipts
                .iter()
                .any(|r| r.id == *id && r.status == CompletionStatus::Cancelled)
        );
    }
    assert!(
        receipts
            .iter()
            .any(|r| r.id == later && r.status == CompletionStatus::Success)
    );
    assert_eq!(runtime.snapshot().jobs.len(), 100);
    reply(runtime.shutdown().unwrap()).unwrap();
}

#[test]
fn a_captured_action_refuses_a_retargeted_working_folder() {
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("first");
    let second = root.path().join("second");
    fs::create_dir(&second).unwrap();
    let mut captured = request(
        &first,
        "Bound command",
        b"printf 'must never run\\n' > unexpected\n",
    );
    let alias = root.path().join("alias");
    std::os::unix::fs::symlink(&first, &alias).unwrap();
    captured.directory = alias.clone();
    fs::remove_file(&alias).unwrap();
    std::os::unix::fs::symlink(&second, &alias).unwrap();
    let runtime = ActionJobs::start().unwrap();
    let id = reply(runtime.submit(captured).unwrap()).unwrap();
    let finished = wait_for(|| {
        runtime
            .snapshot()
            .jobs
            .into_iter()
            .find(|job| job.id == id && job.phase == Phase::Finished)
    });
    assert!(
        matches!(finished.completion_status(), Some(CompletionStatus::Unavailable(error)) if error.contains("original folder changed"))
    );
    assert!(!first.join("unexpected").exists());
    assert!(!second.join("unexpected").exists());
    assert_eq!(runtime.take_completions().len(), 1);
    reply(runtime.shutdown().unwrap()).unwrap();
}

/// A managed runtime whose requests survive it, as the Files process has.
fn managed(root: &Path) -> (OperationJobs, ActionJobs) {
    let storage = Storage::load(root.join("volumes.json")).unwrap();
    let files = OperationJobs::start_with_storage(root.join("history.sqlite3"), storage).unwrap();
    let actions = ActionJobs::start_with_storage(
        LocalActivity::default(),
        files.storage_source(),
        root.join("custom-actions"),
    )
    .unwrap();
    wait_for(|| (!files.snapshot().initializing).then_some(()));
    (files, actions)
}

fn phases(actions: &ActionJobs) -> Vec<(u64, Phase)> {
    let jobs = actions.snapshot().jobs;
    jobs.iter().map(|job| (job.id, job.phase)).collect()
}

fn wait_phase(actions: &ActionJobs, id: u64, phase: Phase) {
    wait_for(|| phases(actions).contains(&(id, phase)).then_some(()));
}

#[test]
fn requests_and_results_survive_the_process_without_running_again() {
    let root = tempfile::tempdir().unwrap();
    let work = root.path().join("work");
    let (files, actions) = managed(root.path());
    let done = request(&work.join("done"), "Done", b"echo kept output\nexit 3\n");
    let done = reply(actions.submit(done).unwrap()).unwrap();
    wait_phase(&actions, done, Phase::Finished);
    // Four commands occupy every slot, so the fifth is still queued.
    let slow = b"echo started >> starts\nwhile :; do /bin/sleep 0.02; done\n";
    let running: Vec<_> = (0..4)
        .map(|index| {
            let folder = work.join(format!("running-{index}"));
            let id = reply(actions.submit(request(&folder, "Slow", slow)).unwrap()).unwrap();
            wait_for(|| folder.join("starts").exists().then_some(()));
            id
        })
        .collect();
    let folder = work.join("queued");
    let queued = request(&folder, "Queued", b"echo started >> starts\n");
    let queued = reply(actions.submit(queued).unwrap()).unwrap();
    assert!(phases(&actions).contains(&(queued, Phase::Queued)));
    // Nothing is saved when the process dies, so this is what a crash leaves.
    drop((actions, files));

    let (files, actions) = managed(root.path());
    wait_phase(&actions, queued, Phase::Interrupted);
    let snapshot = actions.snapshot();
    assert!(!snapshot.holds_application());
    let finished = &snapshot.jobs[0];
    let outcome = finished.outcome.as_deref().unwrap().as_ref().unwrap();
    assert_eq!((finished.id, finished.phase), (done, Phase::Finished));
    assert_eq!(outcome.exit_code, Some(3));
    assert_eq!(outcome.stdout, b"kept output\n");
    for id in &running {
        assert!(phases(&actions).contains(&(*id, Phase::Interrupted)));
        actions.dismiss(*id).unwrap();
    }
    actions.dismiss(done).unwrap();
    wait_for(|| (phases(&actions) == [(queued, Phase::Interrupted)]).then_some(()));
    assert!(
        !folder.join("starts").exists(),
        "a queued command ran by itself"
    );

    let again = reply(actions.run_again(queued).unwrap()).unwrap();
    assert!(again > queued);
    wait_phase(&actions, again, Phase::Finished);
    assert_eq!(fs::read(folder.join("starts")).unwrap(), b"started\n");
    assert!(actions.run_again(queued).is_err());
    drop((actions, files));

    let (_files, actions) = managed(root.path());
    wait_for(|| (phases(&actions) == [(again, Phase::Finished)]).then_some(()));
}

#[test]
fn an_item_replaced_while_its_action_waits_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let activity = LocalActivity::default();
    let runtime = ActionJobs::start_with_activity(activity).unwrap();
    let mut blockers = Vec::new();
    for index in 0..4 {
        let folder = root.path().join(format!("block-{index}"));
        let script = b"while [ ! -e release ]; do /bin/sleep 0.02; done\n";
        reply(runtime.submit(request(&folder, "Block", script)).unwrap()).unwrap();
        blockers.push(folder);
    }
    let submit = |name: &str| {
        let folder = root.path().join(name);
        let id = reply(
            runtime
                .submit(request(&folder, name, b"echo original > ran\n"))
                .unwrap(),
        )
        .unwrap();
        (folder, id)
    };
    let (edited, edited_id) = submit("edited");
    let (replaced, replaced_id) = submit("replaced");
    fs::write(edited.join("action.sh"), "echo edited > ran\n").unwrap();
    fs::write(replaced.join("other"), "echo other > ran\n").unwrap();
    fs::rename(replaced.join("other"), replaced.join("action.sh")).unwrap();
    for folder in blockers {
        fs::write(folder.join("release"), "").unwrap();
    }
    wait_phase(&runtime, edited_id, Phase::Finished);
    wait_phase(&runtime, replaced_id, Phase::Finished);
    assert_eq!(fs::read(edited.join("ran")).unwrap(), b"edited\n");
    assert!(!replaced.join("ran").exists());
    let job = runtime.snapshot().jobs.pop().unwrap();
    assert!(
        matches!(job.completion_status(), Some(CompletionStatus::Unavailable(error)) if error.contains("action.sh was replaced"))
    );
    // A name that is already gone never becomes a request.
    let mut missing = request(root.path(), "Missing", b"");
    missing.paths = Arc::new(vec![root.path().join("missing")]);
    assert!(reply(runtime.submit(missing).unwrap()).is_err());
}
