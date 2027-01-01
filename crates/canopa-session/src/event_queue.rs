//! A Wayland connection that a Tokio task waits on, without a surface.
use anyhow::{Context, Result};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{
    io,
    os::fd::{AsFd, OwnedFd},
};
use tokio::io::{Interest, unix::AsyncFd};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, backend::WaylandError, protocol::wl_registry,
};

pub struct Client<S> {
    connection: Connection,
    queue: EventQueue<S>,
    pub state: S,
}

impl<S: Dispatch<wl_registry::WlRegistry, ()> + 'static> Client<S> {
    /// Connect to `WAYLAND_DISPLAY`, learn its globals, then what they say.
    pub fn connect(mut state: S) -> Result<Self> {
        let connection = Connection::connect_to_env().context("no Wayland compositor")?;
        let mut queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        queue.roundtrip(&mut state)?;
        queue.roundtrip(&mut state)?;
        Ok(Self {
            connection,
            queue,
            state,
        })
    }

    pub fn handle(&self) -> QueueHandle<S> {
        self.queue.handle()
    }

    /// Readable when [`Self::dispatch`] has something to do.
    pub fn socket(&self) -> io::Result<AsyncFd<OwnedFd>> {
        let descriptor = self.connection.as_fd().try_clone_to_owned()?;
        // SAFETY: the OwnedFd keeps the descriptor open until the AsyncFd is dropped.
        unsafe { AsyncFd::register_with_interest(descriptor, Interest::READABLE) }
            .map_err(Into::into)
    }

    /// Handle everything the compositor sent.
    pub fn dispatch(&mut self) -> Result<()> {
        loop {
            self.queue.dispatch_pending(&mut self.state)?;
            let Some(guard) = self.queue.prepare_read() else {
                continue;
            };
            // A read with nothing to read may count as success.
            let descriptor = guard.connection_fd();
            let mut ready = [PollFd::new(&descriptor, PollFlags::IN)];
            if poll(&mut ready, Some(&Timespec::default()))? == 0 {
                break;
            }
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error).context("the compositor went away"),
            }
        }
        self.flush()
    }

    pub fn flush(&self) -> Result<()> {
        match self.connection.flush() {
            // The rest goes out with the next request or event.
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            result => result.context("the compositor went away"),
        }
    }
}
