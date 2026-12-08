//! Synchronous descriptor-only content and metadata transfer.
//! Cancellation/checkpoint errors return on the calling thread; no writer can
//! outlive this call. Cancellation callbacks return Interrupted; changed
//! selection/placement checks return WouldBlock. Native I/O errors propagate. The caller
//! owns hashing, sync, cleanup, publication, and durable completion.
use std::{
    fs,
    io::{self, Read, Write},
    os::{
        fd::AsFd,
        unix::fs::{MetadataExt, PermissionsExt},
    },
};

pub(super) fn copy_regular(
    input: &mut fs::File,
    output: &mut fs::File,
    mut progress: impl FnMut(u64) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(cloned) = clone_regular(input, output)? {
        // One progress step runs the same cancellation, placement and
        // namespace checks as a copied window, after the clone.
        return progress(cloned);
    }
    let copied = copy_with_progress(input, output, progress)?;
    if output.metadata()?.len() != copied {
        return Err(super::fingerprint::changed());
    }
    Ok(())
}

/// Copy the input's remaining bytes to the output in 64 KiB windows, reporting
/// each window to `progress` once it is written, and return the byte count.
///
/// `progress(0)` runs before any I/O; an error from it stops the copy and is
/// returned as is, leaving cleanup to the caller. Bytes move with splice(2)
/// through a pipe owned by this call, so neither a concurrent copy nor a failed
/// write can leave buffered data for another one. When either end refuses
/// splice, the rest is copied with bounded reads and writes. This never clones,
/// offloads or reflinks (`copy_file_range`), which would bypass the write-behind
/// and hole accounting of the caller.
pub fn copy_with_progress(
    input: &mut fs::File,
    output: &mut fs::File,
    mut progress: impl FnMut(u64) -> io::Result<()>,
) -> io::Result<u64> {
    const WINDOW: usize = 64 * 1024;
    progress(0)?;
    let mut written = 0;
    if let Ok((reader, writer)) = io::pipe() {
        loop {
            match splice(&*input, &writer, WINDOW) {
                Ok(0) => return Ok(written),
                Ok(count) => {
                    let spliced = drain_pipe(&reader, output, count)?;
                    written += count as u64;
                    progress(count as u64)?;
                    if !spliced {
                        break;
                    }
                }
                Err(rustix::io::Errno::INTR) => {}
                Err(_) => break,
            }
        }
    }
    let mut window = vec![0; WINDOW];
    loop {
        let count = match input.read(&mut window) {
            Ok(0) => return Ok(written),
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        output.write_all(&window[..count])?;
        written += count as u64;
        progress(count as u64)?;
    }
}

/// Move `count` bytes waiting in the pipe to the output, leaving the pipe empty.
/// Returns `false` when the output refused splice and the bytes were written
/// with read/write instead.
fn drain_pipe(pipe: &io::PipeReader, output: &mut fs::File, count: usize) -> io::Result<bool> {
    let mut remaining = match splice(pipe, &*output, count) {
        Ok(moved) => count - moved,
        Err(_) => {
            let mut window = Vec::with_capacity(count);
            pipe.take(count as u64).read_to_end(&mut window)?;
            output.write_all(&window)?;
            return Ok(false);
        }
    };
    while remaining > 0 {
        match splice(pipe, &*output, remaining)? {
            0 => return Err(io::ErrorKind::WriteZero.into()),
            moved => remaining -= moved,
        }
    }
    Ok(true)
}

fn splice(from: impl AsFd, to: impl AsFd, length: usize) -> rustix::io::Result<usize> {
    rustix::pipe::splice(
        from,
        None,
        to,
        None,
        length,
        rustix::pipe::SpliceFlags::empty(),
    )
}

/// Clone a whole source into a new, empty output on btrfs (ADR 0152). No data
/// is read or written: the output shares the source's extents, which btrfs
/// copies on the next write to either file. Only a fresh copy from the start of
/// its source qualifies; anything else, and every refusal, returns `None` with
/// an empty output so the bytes are copied instead. The caller's snapshot checks and
/// output receipt apply to a clone exactly as to a copy.
fn clone_regular(input: &fs::File, output: &fs::File) -> io::Result<Option<u64>> {
    use rustix::fs::{SeekFrom, seek};
    let length = input.metadata()?.len();
    if length == 0
        || seek(input, SeekFrom::Current(0))? != 0
        || seek(output, SeekFrom::Current(0))? != 0
        || output.metadata()?.len() != 0
        || !crate::btrfs::clone_file(input, output)?
    {
        return Ok(None);
    }
    if output.metadata()?.len() != length {
        return Err(super::fingerprint::changed());
    }
    Ok(Some(length))
}

/// Bounded write-behind for large outputs (ADR0165). Without it a slow device
/// accepts the whole file into the page cache at memory speed, progress reaches
/// the end at once and the final sync then stalls for the real transfer. After
/// each window the file's data is synced, so at most one window is dirty and
/// progress follows the device. Smaller files are untouched.
pub(super) struct WriteBehind {
    file: fs::File,
    pending: u64,
}

impl WriteBehind {
    pub(super) fn new(output: &fs::File) -> io::Result<Self> {
        Ok(Self {
            file: output.try_clone()?,
            pending: 0,
        })
    }

    pub(super) fn written(&mut self, count: u64) -> io::Result<()> {
        self.pending += count;
        if self.pending >= super::durability::MAX_BYTES {
            self.pending = 0;
            super::durability::sync_data(&self.file)?;
        }
        Ok(())
    }
}

/// Holes of a sparse source, punched in the copy as it is written (ADR0174).
///
/// The copy writes every byte; the holes read as zeros. Each range the source
/// reports as a hole is punched once the copy has passed it, before the
/// write-behind sync, so those zeros are dropped from the page cache instead of
/// reaching the device. The copy keeps the source's logical size and contents
/// and allocates only its data. Holes are found with `SEEK_HOLE`, so a file
/// whose zeros are allocated stays allocated. A destination that cannot punch
/// holes keeps a full copy; that costs space, not data.
///
/// A source written during the copy is refused by the caller's snapshot check,
/// so a hole that gained data is never punched into a published copy.
pub(super) struct Holes {
    ranges: Vec<(u64, u64)>,
    next: usize,
    position: u64,
    punched: u64,
    output: Option<fs::File>,
}

impl Holes {
    /// Find the holes from the input's current offset, then return to it.
    pub(super) fn find(input: &fs::File, output: &fs::File) -> io::Result<Self> {
        use rustix::fs::{SeekFrom, seek};
        let metadata = input.metadata()?;
        let start = seek(input, SeekFrom::Current(0))?;
        let mut holes = Self {
            ranges: Vec::new(),
            next: 0,
            position: start,
            punched: start,
            output: None,
        };
        // A file with every block allocated has no holes to look for.
        if metadata.blocks().saturating_mul(512) >= metadata.len() {
            return Ok(holes);
        }
        let end = metadata.len();
        let mut offset = start;
        while offset < end {
            let data = match seek(input, SeekFrom::Data(offset)) {
                Ok(data) => data.min(end),
                // No data after offset: the rest is one hole.
                Err(rustix::io::Errno::NXIO) => end,
                // A filesystem without hole reporting: copy it in full.
                Err(_) => {
                    holes.ranges.clear();
                    break;
                }
            };
            if data > offset {
                holes.ranges.push((offset, data));
            }
            if data >= end {
                break;
            }
            offset = match seek(input, SeekFrom::Hole(data)) {
                Ok(hole) => hole,
                Err(_) => {
                    holes.ranges.clear();
                    break;
                }
            };
        }
        seek(input, SeekFrom::Start(start))?;
        if !holes.ranges.is_empty() {
            holes.output = Some(output.try_clone()?);
        }
        Ok(holes)
    }

    /// Punch every hole the copy has now passed.
    pub(super) fn written(&mut self, count: u64) -> io::Result<()> {
        use rustix::fs::{FallocateFlags, fallocate};
        self.position = self.position.saturating_add(count);
        let Some(output) = &self.output else {
            return Ok(());
        };
        while let Some(&(start, end)) = self.ranges.get(self.next) {
            let from = start.max(self.punched);
            let to = end.min(self.position);
            if from >= to {
                if end <= self.position {
                    self.next += 1;
                    continue;
                }
                break;
            }
            match fallocate(
                output,
                FallocateFlags::PUNCH_HOLE | FallocateFlags::KEEP_SIZE,
                from,
                to - from,
            ) {
                Ok(()) => {}
                Err(rustix::io::Errno::OPNOTSUPP | rustix::io::Errno::NOSYS) => {
                    self.output = None;
                    return Ok(());
                }
                Err(error) => return Err(error.into()),
            }
            self.punched = to;
            if to < end {
                break;
            }
            self.next += 1;
        }
        Ok(())
    }
}

/// Apply policy after receipt reads, so they cannot change the preserved atime.
pub(super) fn restore_metadata(output: &fs::File, metadata: &fs::Metadata) -> io::Result<()> {
    output.set_permissions(fs::Permissions::from_mode(
        metadata.permissions().mode() & 0o777,
    ))?;
    let mut times = fs::FileTimes::new();
    if let Ok(time) = metadata.modified() {
        times = times.set_modified(time);
    }
    if let Ok(time) = metadata.accessed() {
        times = times.set_accessed(time);
    }
    output.set_times(times)
}

#[cfg(test)]
mod tests {
    use super::copy_with_progress;
    use std::{
        fs,
        io::{self, Read, Seek, Write},
    };

    fn source(length: usize) -> fs::File {
        let mut file = tempfile::tempfile().unwrap();
        let bytes: Vec<u8> = (0..length).map(|index| (index % 251) as u8).collect();
        file.write_all(&bytes).unwrap();
        file.rewind().unwrap();
        file
    }

    #[test]
    fn copies_every_byte_in_bounded_windows_after_an_initial_check() {
        let mut input = source(200 * 1024 + 17);
        let mut output = tempfile::tempfile().unwrap();
        let mut steps = Vec::new();
        let copied = copy_with_progress(&mut input, &mut output, |count| {
            steps.push(count);
            Ok(())
        })
        .unwrap();
        assert_eq!(copied, 200 * 1024 + 17);
        assert_eq!(steps.first(), Some(&0));
        assert!(
            steps[1..]
                .iter()
                .all(|&count| count > 0 && count <= 64 * 1024)
        );
        assert_eq!(steps.iter().sum::<u64>(), copied);
        let (mut expected, mut actual) = (Vec::new(), Vec::new());
        input.rewind().unwrap();
        input.read_to_end(&mut expected).unwrap();
        output.rewind().unwrap();
        output.read_to_end(&mut actual).unwrap();
        assert_eq!(actual, expected);
    }

    #[test]
    fn a_progress_error_stops_the_copy_and_is_returned_unchanged() {
        let mut input = source(512 * 1024);
        let mut output = tempfile::tempfile().unwrap();
        let mut calls = 0;
        let error = copy_with_progress(&mut input, &mut output, |count| {
            calls += 1;
            if count > 0 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert_eq!(calls, 2);
        assert!(output.metadata().unwrap().len() <= 64 * 1024);
    }
}
