//! Starts every helper from one thread that never holds an application's file.
//!
//! `fork` copies the descriptors of the calling thread, and the child closes the
//! unwanted copies before it runs the helper. Closing a file whose server is gone
//! can block for good, and the launch with it. The launcher thread therefore has
//! a descriptor table of its own, empty but for standard I/O. Descriptors meant
//! for the helper travel over a socket that only the child reads.
//!
//! The thread takes no signals: their handlers write to a descriptor of the
//! process, which this table does not have, so a stop request would be lost.
//! Helpers start with none blocked.
use rustix::{
    io::Errno,
    net::{
        AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
        SendAncillaryMessage, SendFlags, SocketFlags, SocketType, recvmsg, sendmsg, socketpair,
    },
    process::{PidfdFlags, PidfdGetfdFlags, getpid, pidfd_getfd, pidfd_open},
};
use std::{
    fs::File,
    io::{self, IoSlice, IoSliceMut},
    mem::MaybeUninit,
    os::{
        fd::{AsRawFd, BorrowedFd, IntoRawFd, OwnedFd, RawFd},
        unix::process::CommandExt,
    },
    process::{Child, Command},
    sync::{OnceLock, mpsc},
};

/// The numbers belong to the caller's table. The caller waits for the reply, so
/// they stay open until the launcher has copied them.
struct Launch {
    command: Command,
    stdin: Option<RawFd>,
    stdout: Option<RawFd>,
    inherited: Option<Inherited>,
    reply: mpsc::SyncSender<io::Result<Child>>,
}
/// Descriptors on their way to a helper, which receives them under the same numbers.
struct Inherited {
    /// Ascending, in the order of the messages in `socket`.
    numbers: Vec<RawFd>,
    socket: RawFd,
}

static LAUNCHER: OnceLock<mpsc::Sender<Launch>> = OnceLock::new();

/// Call this before an application can send the process a file. The thread stays
/// until the process ends: `PR_SET_PDEATHSIG` would end its helpers with it.
pub fn start() {
    launcher();
}
fn launcher() -> &'static mpsc::Sender<Launch> {
    LAUNCHER.get_or_init(|| {
        let (sender, requests) = mpsc::channel::<Launch>();
        std::thread::Builder::new()
            .name("helper-launcher".into())
            .spawn(move || {
                let separated = mask_signals(libc::SIG_BLOCK).and_then(|()| separate());
                for request in requests {
                    let reply = request.reply.clone();
                    let child = separated
                        .map_err(io::Error::from)
                        .and_then(|()| request.run());
                    let _ = reply.send(child);
                }
            })
            .expect("helper launcher thread");
        sender
    })
}

/// Starts `command` and waits until it runs. `stdin` and `stdout` replace those
/// of the command, and `descriptors` reach the helper under their own numbers.
pub(super) fn spawn(
    command: Command,
    stdin: Option<BorrowedFd<'_>>,
    stdout: Option<BorrowedFd<'_>>,
    descriptors: &[BorrowedFd<'_>],
) -> io::Result<Child> {
    let transfer = (!descriptors.is_empty())
        .then(|| transfer(descriptors))
        .transpose()?;
    let (reply, result) = mpsc::sync_channel(1);
    launcher()
        .send(Launch {
            command,
            stdin: stdin.map(|fd| fd.as_raw_fd()),
            stdout: stdout.map(|fd| fd.as_raw_fd()),
            inherited: transfer.as_ref().map(|(numbers, socket)| Inherited {
                numbers: numbers.clone(),
                socket: socket.as_raw_fd(),
            }),
            reply,
        })
        .map_err(|_| stopped())?;
    result.recv().map_err(|_| stopped())?
}
fn stopped() -> io::Error {
    io::Error::other("The helper launcher stopped")
}

/// Queues one message per descriptor, in ascending order. The kernel drops
/// messages that nobody reads without the close that could block.
fn transfer(descriptors: &[BorrowedFd<'_>]) -> io::Result<(Vec<RawFd>, OwnedFd)> {
    let mut descriptors = descriptors.to_vec();
    descriptors.sort_by_key(AsRawFd::as_raw_fd);
    descriptors.dedup_by_key(|fd| fd.as_raw_fd());
    let (send, receive) = socketpair(
        AddressFamily::UNIX,
        SocketType::SEQPACKET,
        SocketFlags::CLOEXEC,
        None,
    )?;
    for descriptor in &descriptors {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        let rights = [*descriptor];
        if !control.push(SendAncillaryMessage::ScmRights(&rights)) {
            return Err(Errno::NOBUFS.into());
        }
        sendmsg(
            &send,
            &[IoSlice::new(&[1])],
            &mut control,
            SendFlags::NOSIGNAL,
        )?;
    }
    Ok((
        descriptors.iter().map(AsRawFd::as_raw_fd).collect(),
        receive,
    ))
}

/// Blocks or unblocks every signal for the calling thread. Safe between fork and exec.
fn mask_signals(how: libc::c_int) -> rustix::io::Result<()> {
    // SAFETY: `sigfillset` initializes the set, and only this thread's mask changes.
    let error = unsafe {
        let mut signals = MaybeUninit::uninit();
        libc::sigfillset(signals.as_mut_ptr());
        libc::pthread_sigmask(how, signals.as_ptr(), std::ptr::null_mut())
    };
    if error == 0 {
        Ok(())
    } else {
        Err(Errno::from_raw_os_error(error))
    }
}

/// Gives this thread its own table without anything the process has open.
fn separate() -> rustix::io::Result<()> {
    // SAFETY: with UNSHARE this changes only the calling thread's table, and the
    // thread owns no descriptor yet.
    let result = unsafe { libc::close_range(3, libc::c_uint::MAX, libc::CLOSE_RANGE_UNSHARE as _) };
    if result == 0 {
        Ok(())
    } else {
        Err(Errno::from_io_error(&io::Error::last_os_error()).unwrap_or(Errno::NOSYS))
    }
}

impl Launch {
    /// On the launcher thread. Everything it opens is closed when it returns.
    fn run(self) -> io::Result<Child> {
        let Self {
            mut command,
            stdin,
            stdout,
            inherited,
            ..
        } = self;
        // First, so that nothing opened below takes a number the helper expects.
        let _reserved = inherited.as_ref().map(Inherited::reserve).transpose()?;
        let process = pidfd_open(getpid(), PidfdFlags::empty())?;
        let fetch = |number| pidfd_getfd(&process, number, PidfdGetfdFlags::empty());
        if let Some(number) = stdin {
            command.stdin(fetch(number)?);
        }
        if let Some(number) = stdout {
            command.stdout(fetch(number)?);
        }
        // SAFETY: a direct call that only changes the child's own mask.
        unsafe { command.pre_exec(|| Ok(mask_signals(libc::SIG_UNBLOCK)?)) };
        if let Some(inherited) = inherited {
            let socket = fetch(inherited.socket)?;
            // SAFETY: this only makes direct system calls. It runs last before
            // exec, so the child does not hold a file it might have to close.
            unsafe { command.pre_exec(move || Ok(inherited.receive(&socket)?)) };
        }
        command.spawn()
    }
}

impl Inherited {
    /// Occupies every number up to the highest one with an empty descriptor.
    fn reserve(&self) -> io::Result<Vec<OwnedFd>> {
        let null = File::open("/dev/null")?;
        let mut reserved = vec![OwnedFd::from(null)];
        while reserved.last().map(AsRawFd::as_raw_fd) < self.numbers.last().copied() {
            reserved.push(reserved[0].try_clone()?);
        }
        Ok(reserved)
    }

    /// In the child. A received descriptor takes the lowest free number, which
    /// is the one just closed because all lower ones are occupied.
    fn receive(&self, socket: &OwnedFd) -> rustix::io::Result<()> {
        for number in &self.numbers {
            // SAFETY: `reserve` opened this number and nothing else uses it.
            unsafe { rustix::io::close(*number) };
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
            let mut control = RecvAncillaryBuffer::new(&mut space);
            recvmsg(
                socket,
                &mut [IoSliceMut::new(&mut [0])],
                &mut control,
                RecvFlags::DONTWAIT,
            )?;
            let received = control.drain().find_map(|message| match message {
                RecvAncillaryMessage::ScmRights(mut rights) => rights.next(),
                _ => None,
            });
            // The helper owns it from here, so it must not be closed.
            if received.map(IntoRawFd::into_raw_fd) != Some(*number) {
                return Err(Errno::BADF);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
