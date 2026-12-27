//! Undo of a permission change restores the earlier access only while the item
//! still has the access that change gave it.
use super::*;

pub(super) enum Review {
    Ready,
    Finished(PathBuf),
    Skipped(PathBuf),
    Cancelled,
}

pub(super) fn review(
    state: &mut Store,
    id: u64,
    ordinal: u64,
    change: &Change,
    cancellation: &Cancellation,
    interact: Option<&mut dyn FnMut(UndoConflict) -> UndoChoice>,
) -> io::Result<Review> {
    let Change::Access {
        path,
        identity,
        after,
        ..
    } = change
    else {
        return Ok(Review::Ready);
    };
    let identity = state.resolve_for(id, ordinal, path, *identity)?;
    let error = match super::super::access::current(path, identity) {
        Ok(mode) if mode == *after => return Ok(Review::Ready),
        Ok(_) => io::Error::new(
            io::ErrorKind::WouldBlock,
            fl!("files-properties-access-changed"),
        ),
        Err(error) => error,
    };
    let Some(interact) = interact else {
        return Err(error);
    };
    let incoming = match crate::browse::Entry::read(path) {
        Ok(entry) => UndoItem::Available(entry),
        Err(error) => UndoItem::Unavailable {
            path: path.clone(),
            kind: error.kind(),
            message: error.to_string(),
        },
    };
    let choice = interact(UndoConflict {
        incoming,
        existing: None,
        saved_previous: None,
        return_destination: None,
        destination: path.clone(),
        source: UndoSource::ChangedAccess,
    });
    if choice == UndoChoice::Cancel || cancellation.is_cancelled() {
        return Ok(Review::Cancelled);
    }
    match choice {
        UndoChoice::Skip => Ok(Review::Skipped(path.clone())),
        UndoChoice::FinishStep => {
            state.dismiss_change(id, ordinal, None)?;
            Ok(Review::Finished(path.clone()))
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "choose Finish this step, Skip or Cancel for the changed permissions",
        )),
    }
}
