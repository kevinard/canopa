//! Non-blocking transfer pipes. The worker advances each one a bounded step per
//! turn, so a slow or stalled peer never blocks another transfer.
use crate::{DEADLINE, Error};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::fd::OwnedFd,
    sync::Arc,
    time::{Duration, Instant},
};

/// A stream with no progress for this long is closed.
pub(crate) const IDLE: Duration = Duration::from_secs(30);
/// No stream outlives this, whatever its progress.
pub(crate) const LIFETIME: Duration = Duration::from_secs(300);
const CHUNK: usize = 64 * 1024;

pub(crate) fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    Ok(rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC)?)
}

fn nonblocking(file: &File) -> io::Result<()> {
    Ok(fcntl_setfl(file, fcntl_getfl(file)? | OFlags::NONBLOCK)?)
}

fn retry(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

/// Only a pipe or a Unix stream can be polled; a regular file would block.
fn streamable(file: &File) -> io::Result<()> {
    let kind = rustix::fs::FileType::from_raw_mode(rustix::fs::fstat(file)?.st_mode);
    let unix_stream = kind.is_socket()
        && rustix::net::sockopt::socket_domain(file)? == rustix::net::AddressFamily::UNIX
        && rustix::net::sockopt::socket_type(file)? == rustix::net::SocketType::STREAM;
    if !(kind.is_fifo() || unix_stream) {
        return Err(io::Error::other(
            "Clipboard transfer requires a pipe or Unix stream",
        ));
    }
    nonblocking(file)
}

/// Reads one offered type into memory, up to `limit` bytes.
pub(crate) struct Fill {
    pub file: Option<File>,
    pub bytes: Vec<u8>,
    limit: usize,
}
impl Fill {
    /// Returns the part and the write end to hand to the owner.
    pub fn new(limit: usize) -> io::Result<(Self, OwnedFd)> {
        let (reader, writer) = pipe()?;
        let file = File::from(reader);
        nonblocking(&file)?;
        Ok((
            Self {
                file: Some(file),
                bytes: Vec::new(),
                limit,
            },
            writer,
        ))
    }
    pub fn done(&self) -> bool {
        self.file.is_none()
    }
    pub fn step(&mut self) -> Result<(), Error> {
        let Some(file) = self.file.as_mut() else {
            return Ok(());
        };
        let mut buffer = [0u8; CHUNK];
        match file.read(&mut buffer) {
            Ok(0) => self.file = None,
            Ok(count) if self.bytes.len().saturating_add(count) <= self.limit => {
                self.bytes.extend_from_slice(&buffer[..count]);
            }
            Ok(_) => return Err(Error::TooLarge),
            Err(error) if retry(&error) => {}
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
}

/// Writes in-memory bytes to a paste request, then closes it.
pub(crate) struct Drain {
    pub file: File,
    bytes: Arc<[u8]>,
    offset: usize,
    pub deadline: Instant,
}
impl Drain {
    pub fn new(file: File, bytes: Arc<[u8]>) -> io::Result<Self> {
        nonblocking(&file)?;
        Ok(Self {
            file,
            bytes,
            offset: 0,
            deadline: Instant::now() + DEADLINE,
        })
    }
    /// Whether the transfer has ended, by completion or by peer failure.
    pub fn step(&mut self) -> bool {
        let end = self.offset.saturating_add(CHUNK).min(self.bytes.len());
        match self.file.write(&self.bytes[self.offset..end]) {
            Ok(0) => true,
            Ok(count) => {
                self.offset += count;
                self.offset == self.bytes.len()
            }
            Err(error) if retry(&error) => false,
            Err(_) => true,
        }
    }
}

/// Copies one pipe into another through a 16 KiB buffer.
pub(crate) struct Pump {
    pub reader: File,
    pub writer: File,
    buffer: Box<[u8; 16 * 1024]>,
    start: usize,
    end: usize,
    eof: bool,
    idle: Instant,
    expires: Instant,
}
impl Pump {
    pub fn new(reader: OwnedFd, writer: OwnedFd) -> io::Result<Self> {
        let reader = File::from(reader);
        let writer = File::from(writer);
        streamable(&reader)?;
        streamable(&writer)?;
        Ok(Self {
            reader,
            writer,
            buffer: Box::new([0; 16 * 1024]),
            start: 0,
            end: 0,
            eof: false,
            idle: Instant::now() + IDLE,
            expires: Instant::now() + LIFETIME,
        })
    }
    pub fn wants_read(&self) -> bool {
        !self.eof && self.start == self.end
    }
    pub fn wants_write(&self) -> bool {
        self.start < self.end
    }
    pub fn deadline(&self) -> Instant {
        self.idle.min(self.expires)
    }
    /// One bounded read and write per turn. Returns whether every byte read
    /// before end of file has been written.
    pub fn step(&mut self) -> io::Result<bool> {
        if self.wants_read() {
            self.start = 0;
            self.end = 0;
            match self.reader.read(&mut *self.buffer) {
                Ok(0) => self.eof = true,
                Ok(count) => {
                    self.end = count;
                    self.idle = Instant::now() + IDLE;
                }
                Err(error) if retry(&error) => {}
                Err(error) => return Err(error),
            }
        }
        if self.wants_write() {
            match self.writer.write(&self.buffer[self.start..self.end]) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(count) => {
                    self.start += count;
                    self.idle = Instant::now() + IDLE;
                }
                Err(error) if retry(&error) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(self.eof && self.start == self.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_a_pump_revokes_duplicated_application_descriptors() {
        let (source, app_writer) = pipe().unwrap();
        let (app_reader, target) = pipe().unwrap();
        let pump = Pump::new(source, target).unwrap();
        let mut writer = File::from(app_writer).try_clone().unwrap();
        let mut reader = File::from(app_reader).try_clone().unwrap();
        drop(pump);
        assert_eq!(
            writer.write(b"after revocation").unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
        assert_eq!(reader.read(&mut [0; 1]).unwrap(), 0);
    }

    #[test]
    fn bounded_pump_preserves_binary_bytes_and_eof_under_backpressure() {
        let (source, app_writer) = pipe().unwrap();
        let (app_reader, target) = pipe().unwrap();
        let mut pump = Pump::new(source, target).unwrap();
        let expected: Vec<_> = (0..2 * 1024 * 1024)
            .map(|index| (index % 251) as u8)
            .collect();
        let bytes = expected.clone();
        let producer =
            std::thread::spawn(move || File::from(app_writer).write_all(&bytes).unwrap());
        let mut reader = File::from(app_reader);
        nonblocking(&reader).unwrap();
        let mut actual = Vec::new();
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let finished = pump.step().unwrap();
            let mut chunk = [0; 503];
            match reader.read(&mut chunk) {
                Ok(count) => actual.extend_from_slice(&chunk[..count]),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => panic!("{error}"),
            }
            if finished {
                break;
            }
            assert!(Instant::now() < end);
            std::thread::yield_now();
        }
        drop(pump);
        reader.read_to_end(&mut actual).unwrap();
        producer.join().unwrap();
        assert_eq!(actual, expected);
    }

    #[test]
    fn regular_files_cannot_block_the_stream_worker() {
        let (reader, app_writer) = pipe().unwrap();
        let target = tempfile::tempfile().unwrap();
        assert!(Pump::new(reader, target.into()).is_err());
        assert_eq!(
            File::from(app_writer).write(b"retired").unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
    }

    #[test]
    fn fills_stop_at_their_limit_and_drains_deliver_every_byte() {
        let (mut fill, writer) = Fill::new(4).unwrap();
        File::from(writer).write_all(b"12345").unwrap();
        assert_eq!(fill.step(), Err(Error::TooLarge));

        let (reader, writer) = pipe().unwrap();
        let bytes: Arc<[u8]> = (0..200_000).map(|index| (index % 7) as u8).collect();
        let mut drain = Drain::new(File::from(writer), bytes.clone()).unwrap();
        let mut reader = File::from(reader);
        nonblocking(&reader).unwrap();
        let mut actual = Vec::new();
        while !drain.step() {
            let mut chunk = [0; 4096];
            while let Ok(count) = reader.read(&mut chunk) {
                actual.extend_from_slice(&chunk[..count]);
            }
        }
        drop(drain);
        reader.read_to_end(&mut actual).ok();
        assert_eq!(*actual, *bytes);
    }
}
