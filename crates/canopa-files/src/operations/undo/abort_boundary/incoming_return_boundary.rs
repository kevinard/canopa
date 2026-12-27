//! Actual public Move Undo death around the incoming item's native return.
use super::*;
use crate::transfers::{ConflictChoice, TransferReply};

pub(in crate::operations) fn cut(point: &str) {
    if std::env::var("CANOPA_INCOMING_RETURN_CUT").as_deref() != Ok(point) {
        return;
    }
    let root = PathBuf::from(std::env::var_os("CANOPA_INCOMING_RETURN_ROOT").unwrap());
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    assert!(
        root.file_name()
            .unwrap()
            .as_encoded_bytes()
            .starts_with(b"canopa-incoming-return-")
    );
    let returned = point == "returned";
    assert_eq!(root.join("source/item").exists(), returned);
    assert_eq!(root.join("output/item").exists(), !returned);
    rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::KILL)
        .unwrap();
    panic!("private incoming return worker was not killed");
}

#[test]
#[ignore = "private public Move Undo worker killed around the incoming return"]
fn incoming_return_child() {
    let root = PathBuf::from(std::env::var_os("CANOPA_INCOMING_RETURN_ROOT").unwrap());
    fs::create_dir(root.join("source")).unwrap();
    fs::create_dir(root.join("output")).unwrap();
    fs::write(root.join("source/item"), b"Incoming Move").unwrap();
    if std::env::var_os("CANOPA_INCOMING_RETURN_SAVED").is_some() {
        fs::write(root.join("output/item"), b"Previous destination").unwrap();
    }
    let engine = OperationEngine::open(root.join("history")).unwrap();
    let cancel = Cancellation::default();
    let moved = engine
        .transfer(
            &TransferRequest {
                kind: TransferKind::Move,
                sources: vec![root.join("source/item")],
                destination: root.join("output"),
            },
            &cancel,
            |_| TransferReply::Resolve {
                choice: ConflictChoice::Replace,
                apply_to_remaining: false,
            },
        )
        .unwrap();
    assert!(moved.failures.is_empty());
    engine.undo(&cancel).unwrap();
    panic!("incoming return boundary was not reached");
}

fn interrupted(point: &str, saved: bool) -> tempfile::TempDir {
    let root = tempfile::Builder::new()
        .prefix("canopa-incoming-return-")
        .tempdir()
        .unwrap();
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--ignored",
            "--exact",
            "operations::undo::abort_boundary::incoming_return_boundary::incoming_return_child",
        ])
        .env("CANOPA_INCOMING_RETURN_ROOT", root.path())
        .env("CANOPA_INCOMING_RETURN_CUT", point);
    if saved {
        command.env("CANOPA_INCOMING_RETURN_SAVED", "1");
    }
    assert_eq!(command.status().unwrap().signal(), Some(9));
    root
}

fn read(root: &Path, path: &str) -> Vec<u8> {
    fs::read(root.join(path)).unwrap()
}

/// What another program leaves at the name the return consumed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Consumed {
    Vacant,
    NewFile,
    /// The returned item itself, linked back under its moved name.
    SameItem,
}

impl Consumed {
    fn recreate(self, root: &Path) {
        match self {
            Self::Vacant => {}
            Self::NewFile => fs::write(root.join("output/item"), b"Later work").unwrap(),
            Self::SameItem => {
                fs::hard_link(root.join("source/item"), root.join("output/item")).unwrap()
            }
        }
    }

    fn require(self, root: &Path) {
        match self {
            Self::Vacant => assert!(!root.join("output/item").exists()),
            Self::NewFile => assert_eq!(read(root, "output/item"), b"Later work"),
            Self::SameItem => assert_eq!(read(root, "output/item"), b"Incoming Move"),
        }
    }
}

#[test]
fn a_returned_move_is_retired_whatever_occupies_the_name_it_left() {
    for consumed in [Consumed::Vacant, Consumed::NewFile, Consumed::SameItem] {
        let fixture = interrupted("returned", false);
        let root = fixture.path();
        consumed.recreate(root);
        for _ in 0..2 {
            let engine = OperationEngine::open(root.join("history")).unwrap();
            engine.retry_recovery(&Cancellation::default()).unwrap();
            assert_eq!(engine.latest_undo_id(), None, "{consumed:?}");
        }
        assert_eq!(read(root, "source/item"), b"Incoming Move");
        consumed.require(root);
    }
}

#[test]
fn a_returned_saved_move_keeps_only_its_previous_destination_to_restore() {
    for consumed in [Consumed::Vacant, Consumed::NewFile, Consumed::SameItem] {
        let fixture = interrupted("returned", true);
        let root = fixture.path();
        consumed.recreate(root);
        let engine = OperationEngine::open(root.join("history")).unwrap();
        let cancel = Cancellation::default();
        engine.retry_recovery(&cancel).unwrap();
        assert!(engine.latest_undo_id().is_some());
        let mut questions = Vec::new();
        engine
            .undo_interactive(None, &cancel, |conflict| {
                questions.push(conflict.source);
                UndoChoice::KeepBoth
            })
            .unwrap();
        assert_eq!(engine.latest_undo_id(), None);
        assert_eq!(read(root, "source/item"), b"Incoming Move");
        assert_eq!(fs::read_dir(root.join("source")).unwrap().count(), 1);
        if consumed == Consumed::Vacant {
            assert!(questions.is_empty());
            assert_eq!(read(root, "output/item"), b"Previous destination");
        } else {
            assert_eq!(questions, [UndoSource::PreviousDestination], "{consumed:?}");
            consumed.require(root);
            assert_eq!(read(root, "output/item (2)"), b"Previous destination");
        }
    }
}

#[test]
fn a_move_whose_return_never_ran_stays_available_to_undo() {
    for saved in [false, true] {
        let fixture = interrupted("recorded", saved);
        let root = fixture.path();
        let engine = OperationEngine::open(root.join("history")).unwrap();
        let cancel = Cancellation::default();
        engine.retry_recovery(&cancel).unwrap();
        assert_eq!(read(root, "output/item"), b"Incoming Move");
        engine.undo(&cancel).unwrap();
        assert_eq!(read(root, "source/item"), b"Incoming Move");
        assert_eq!(root.join("output/item").exists(), saved);
        assert_eq!(engine.latest_undo_id(), None);
    }
}

#[test]
fn a_link_already_at_the_original_name_does_not_prove_a_return() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    for name in ["source", "output"] {
        fs::create_dir(root.join(name)).unwrap();
    }
    fs::write(root.join("source/item"), b"Incoming Move").unwrap();
    let engine = OperationEngine::open(root.join("history")).unwrap();
    let cancel = Cancellation::default();
    engine
        .transfer(
            &TransferRequest {
                kind: TransferKind::Move,
                sources: vec![root.join("source/item")],
                destination: root.join("output"),
            },
            &cancel,
            |_| TransferReply::Continue,
        )
        .unwrap();
    fs::hard_link(root.join("output/item"), root.join("source/item")).unwrap();
    assert!(engine.undo(&cancel).is_err());
    assert!(engine.latest_undo_id().is_some());
    fs::remove_file(root.join("source/item")).unwrap();
    engine.undo(&cancel).unwrap();
    assert_eq!(read(root, "source/item"), b"Incoming Move");
    assert!(!root.join("output/item").exists());
}
