use canopa_files::{
    Cancellation,
    browse::EntryKind,
    file_properties,
    operations::{OperationEngine, OperationRequest, UndoChoice, UndoSource},
};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
};

#[test]
fn metadata_inspects_links_and_keeps_individual_failures_without_reading_contents() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("private.txt");
    fs::write(&file, b"Private contents are not part of Properties.\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    let link = root.path().join("dangling-link");
    symlink("missing-target", &link).unwrap();
    let missing = root.path().join("missing");
    let paths = vec![file.clone(), link.clone(), missing.clone()];
    let items = file_properties::read(&paths, &Cancellation::default()).unwrap();
    assert_eq!(
        items.iter().map(|i| &i.path).collect::<Vec<_>>(),
        paths.iter().collect::<Vec<_>>()
    );
    let metadata = items[0].metadata.as_ref().unwrap();
    assert_eq!(metadata.kind, EntryKind::File);
    assert_eq!(metadata.permissions, 0o640);
    assert_eq!(metadata.bytes, fs::metadata(file).unwrap().len());
    let metadata = items[1].metadata.as_ref().unwrap();
    assert_eq!(metadata.kind, EntryKind::Symlink);
    assert_eq!(
        metadata.link_target.as_deref(),
        Some(std::path::Path::new("missing-target"))
    );
    assert!(items[2].metadata.is_err());
    assert!(!missing.exists());
}

#[test]
fn cancelled_and_oversized_inspections_do_not_start() {
    let cancellation = Cancellation::default();
    cancellation.cancel();
    assert_eq!(
        file_properties::read(&["/no-such-properties-file".into()], &cancellation)
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::Interrupted
    );
    assert!(
        file_properties::read(
            &vec!["/no-such-properties-file".into(); 65],
            &Cancellation::default()
        )
        .is_err()
    );
}

fn mode(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).unwrap().mode() & 0o7777
}

fn set_mode(path: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn request(path: &std::path::Path, mode: u32) -> OperationRequest {
    use std::os::unix::fs::MetadataExt;
    let shown = std::fs::symlink_metadata(path).unwrap();
    OperationRequest::SetAccess {
        path: path.to_owned(),
        identity: (shown.dev(), shown.ino()),
        mode,
    }
}

#[test]
fn access_changes_act_only_on_the_item_shown_and_never_follow_links() {
    let root = tempfile::tempdir().unwrap();
    let engine = OperationEngine::open(root.path().join("state/operations.sqlite3")).unwrap();
    let go = Cancellation::default();
    let file = root.path().join("notes.txt");
    std::fs::write(&file, b"x").unwrap();
    set_mode(&file, 0o644);

    // A link is refused, and its target keeps its access.
    let link = root.path().join("link");
    std::os::unix::fs::symlink(&file, &link).unwrap();
    assert!(engine.execute(request(&link, 0o777), &go).is_err());

    // An item replaced since it was shown is refused. The replacement exists
    // before the original goes, so it cannot reuse the original's inode.
    let shown = request(&file, 0o600);
    let replacement = root.path().join("replacement");
    std::fs::write(&replacement, b"y").unwrap();
    set_mode(&replacement, 0o644);
    std::fs::rename(&replacement, &file).unwrap();
    assert!(engine.execute(shown, &go).is_err());
    assert_eq!(mode(&file), 0o644);
    assert!(engine.latest_undo_id().is_none());
}

#[test]
fn undo_restores_earlier_access_and_asks_when_it_changed_again() {
    let root = tempfile::tempdir().unwrap();
    let state = root.path().join("state/operations.sqlite3");
    let engine = OperationEngine::open(&state).unwrap();
    let go = Cancellation::default();
    let file = root.path().join("notes.txt");
    let folder = root.path().join("folder");
    std::fs::write(&file, b"x").unwrap();
    std::fs::create_dir(&folder).unwrap();
    set_mode(&file, 0o640);
    set_mode(&folder, 0o755);

    // Access can be removed from an item, and comes back after a restart.
    engine.execute(request(&file, 0o000), &go).unwrap();
    engine.execute(request(&folder, 0o700), &go).unwrap();
    assert_eq!((mode(&file), mode(&folder)), (0o000, 0o700));
    drop(engine);
    let engine = OperationEngine::open(&state).unwrap();
    engine.undo(&go).unwrap();
    engine.undo(&go).unwrap();
    assert_eq!((mode(&file), mode(&folder)), (0o640, 0o755));

    // Access given since by something else is never overwritten.
    engine.execute(request(&file, 0o600), &go).unwrap();
    set_mode(&file, 0o444);
    assert!(engine.undo(&go).is_err());
    let answer = |choice| {
        engine
            .undo_interactive(None, &go, |conflict| {
                assert_eq!(conflict.source, UndoSource::ChangedAccess);
                choice
            })
            .unwrap()
    };
    assert_eq!(answer(UndoChoice::Skip).remaining, 1);
    assert_eq!(answer(UndoChoice::FinishStep).remaining, 0);
    assert_eq!(mode(&file), 0o444);
    assert!(engine.latest_undo_id().is_none());
}
