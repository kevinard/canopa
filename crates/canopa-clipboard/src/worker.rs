//! The worker thread: one private Wayland connection and every clipboard pipe.
use crate::{
    transfer::{Drain, Fill, IDLE, LIFETIME, Pump, pipe},
    *,
};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{
    collections::BTreeMap, fs::File, io::Read as _, os::fd::AsFd, path::PathBuf, time::Instant,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle,
    protocol::{wl_callback, wl_registry, wl_seat},
};

mod protocol;
use protocol::{Device, Globals, Manager, Offer, SourceProxy};

/// Pending publications per worker.
const PUBLICATIONS: usize = 8;

fn other(message: &str) -> Error {
    Error::Io(message.into())
}

/// A second connection to the named display. `WAYLAND_SOCKET` may belong to the
/// caller's toolkit, so it is never consumed.
fn connection(compositor_pid: Option<u32>) -> Result<Connection, Error> {
    use rustix::net;
    let display = std::env::var_os("WAYLAND_DISPLAY")
        .map(PathBuf::from)
        .ok_or_else(|| other("The clipboard needs a named Wayland display"))?;
    let path = if display.is_absolute() {
        display
    } else {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| other("The clipboard needs an absolute Wayland runtime directory"))?;
        runtime.join(display)
    };
    let socket = net::socket_with(
        net::AddressFamily::UNIX,
        net::SocketType::STREAM,
        net::SocketFlags::NONBLOCK | net::SocketFlags::CLOEXEC,
        None,
    )?;
    // Linux Unix sockets connect immediately or fail (including a full listen
    // queue); NONBLOCK keeps a silent compositor from stalling startup.
    net::connect(&socket, &net::SocketAddrUnix::new(&path)?)?;
    if let Some(pid) = compositor_pid {
        let peer = net::sockopt::socket_peercred(&socket)?.pid.as_raw_nonzero();
        if u32::try_from(peer.get()).ok() != Some(pid) {
            return Err(Error::ForeignCompositor);
        }
    }
    Connection::from_socket(UnixStream::from(socket)).map_err(|error| Error::Io(error.to_string()))
}

fn valid_mime(mime: &str) -> bool {
    !mime.is_empty() && mime.len() <= MAX_MIME_BYTES && !mime.chars().any(char::is_control)
}

/// Types of one offer, as its `offer` events arrive.
#[derive(Default)]
struct Types {
    values: Vec<String>,
    invalid: bool,
    /// The source of this worker that the offer's marker names.
    owned: Option<SourceId>,
}

/// Proxy data of every source this worker created.
struct SourceData {
    id: SourceId,
    marker: String,
    kind: Mutex<Source>,
}
struct Own {
    id: SourceId,
    proxy: SourceProxy,
    data: Arc<SourceData>,
}

enum Waiting {
    Publish(SourceId, Reply<SourceId>),
    Clear(Reply<()>),
}
struct Publication {
    waiting: Waiting,
    deadline: Instant,
}
struct Reading {
    generation: u64,
    parts: Vec<Fill>,
    reply: Reply<Read>,
    deadline: Instant,
    synced: bool,
}
enum Phase {
    /// The paste request's pipe, until the caller claims it.
    Pending(OwnedFd),
    Writing {
        pump: Box<Pump>,
        done: bool,
    },
}
struct Forward {
    source: SourceId,
    phase: Phase,
    expires: Instant,
}

enum Callback {
    Registry,
    Device,
    Published(u64),
    Read(u64),
}

struct Worker {
    snapshots: watch::Sender<Snapshot>,
    events: asynchronous::Sender<Transfer>,
    serials: Serials,
    registry: Option<wl_registry::WlRegistry>,
    globals: Globals,
    manager: Option<Manager>,
    manager_name: Option<u32>,
    seat: Option<wl_seat::WlSeat>,
    seat_name: Option<u32>,
    device: Option<Device>,
    offer: Option<Offer>,
    source: Option<Own>,
    publications: BTreeMap<u64, Publication>,
    reads: BTreeMap<u64, Reading>,
    streams: BTreeMap<u64, Pump>,
    drains: Vec<Drain>,
    forwards: BTreeMap<u32, Forward>,
    nonce: u128,
    next: u64,
    generation: u64,
    ready: bool,
    startup: Option<Instant>,
    failure: Option<Error>,
}

impl Worker {
    fn new(
        snapshots: watch::Sender<Snapshot>,
        events: asynchronous::Sender<Transfer>,
        serials: Serials,
        nonce: u128,
    ) -> Self {
        Self {
            snapshots,
            events,
            serials,
            registry: None,
            globals: Globals::from_environment(),
            manager: None,
            manager_name: None,
            seat: None,
            seat_name: None,
            device: None,
            offer: None,
            source: None,
            publications: BTreeMap::new(),
            reads: BTreeMap::new(),
            streams: BTreeMap::new(),
            drains: Vec::new(),
            forwards: BTreeMap::new(),
            nonce,
            next: 0,
            generation: 0,
            ready: false,
            startup: Some(Instant::now() + DEADLINE),
            failure: None,
        }
    }
    fn next(&mut self) -> Result<u64, Error> {
        self.next = self.next.checked_add(1).ok_or(Error::Exhausted)?;
        Ok(self.next)
    }
    fn transfers(&self) -> usize {
        self.reads
            .values()
            .map(|read| read.parts.len())
            .sum::<usize>()
            + self.streams.len()
            + self.drains.len()
            + self.forwards.len()
    }
    fn types(&self) -> Option<std::sync::MutexGuard<'_, Types>> {
        Some(
            self.offer
                .as_ref()?
                .types()?
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    }
    fn owner(&self) -> Option<SourceId> {
        let own = self.source.as_ref()?;
        (own.proxy.is_alive() && self.types()?.owned == Some(own.id)).then_some(own.id)
    }
    fn snapshot(&self) {
        let (types, invalid) = match self.types() {
            Some(types) if types.invalid => (Arc::from([]), true),
            Some(types) => (types.values.as_slice().into(), false),
            None => (Arc::from([]), false),
        };
        self.snapshots.send_replace(Snapshot {
            ready: self.ready,
            generation: self.generation,
            offered: self.offer.is_some(),
            types,
            invalid,
            owner: self.owner(),
            error: None,
        });
    }
    /// The selection changed: every transfer from the previous offer is void.
    fn changed(&mut self) {
        match self.generation.checked_add(1) {
            Some(generation) => self.generation = generation,
            None => self.failure = Some(Error::Exhausted),
        }
        self.streams.clear();
        self.forwards.clear();
        for (_, read) in std::mem::take(&mut self.reads) {
            let _ = read.reply.send(Err(Error::Changed));
        }
        self.snapshot();
    }
    /// The offered types, validated and in order, or `Unavailable`.
    fn offered(&self, mime: &str) -> Result<(), Error> {
        let types = self.types().ok_or(Error::Unavailable)?;
        if types.invalid {
            return Err(Error::InvalidMetadata);
        }
        types
            .values
            .iter()
            .any(|offered| offered == mime)
            .then_some(())
            .ok_or(Error::Unavailable)
    }

    fn publish(
        &mut self,
        source: Source,
        reply: Reply<SourceId>,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let prepared = (|| {
            if self.publications.len() >= PUBLICATIONS {
                return Err(Error::Busy);
            }
            let types = source.types();
            let mut seen = std::collections::BTreeSet::new();
            if types.is_empty()
                || types.len() > MAX_TYPES
                || types.iter().any(|mime| {
                    !valid_mime(mime) || mime.starts_with(MARKER_PREFIX) || !seen.insert(mime)
                })
            {
                return Err(Error::InvalidMetadata);
            }
            let id = SourceId {
                nonce: self.nonce,
                sequence: self.next()?,
            };
            let token = self.next()?;
            let data = Arc::new(SourceData {
                id,
                marker: id.marker(),
                kind: Mutex::new(source),
            });
            let proxy = self
                .manager
                .as_ref()
                .expect("ready clipboard has a manager")
                .create_data_source(qh, data.clone());
            for mime in types.iter().chain([&data.marker]) {
                proxy.offer(mime.clone());
            }
            self.device
                .as_ref()
                .expect("ready clipboard has a device")
                .set_selection(Some(&proxy));
            // Requests are ordered: the new selection is set before this source goes.
            if let Some(previous) = self.source.replace(Own { id, proxy, data }) {
                previous.proxy.destroy();
                self.forwards
                    .retain(|_, forward| forward.source != previous.id);
            }
            conn.display().sync(qh, Callback::Published(token));
            Ok((id, token))
        })();
        match prepared {
            Ok((id, token)) => {
                self.publications.insert(
                    token,
                    Publication {
                        waiting: Waiting::Publish(id, reply),
                        deadline: Instant::now() + DEADLINE,
                    },
                );
            }
            Err(error) => {
                let _ = reply.send(Err(error));
            }
        }
    }
    fn clear(&mut self, reply: Reply<()>, conn: &Connection, qh: &QueueHandle<Self>) {
        let token = match self.next() {
            Ok(token) if self.publications.len() < PUBLICATIONS => token,
            Ok(_) => return drop(reply.send(Err(Error::Busy))),
            Err(error) => return drop(reply.send(Err(error))),
        };
        self.device
            .as_ref()
            .expect("ready clipboard has a device")
            .set_selection(None);
        if let Some(previous) = self.source.take() {
            previous.proxy.destroy();
            self.forwards
                .retain(|_, forward| forward.source != previous.id);
        }
        conn.display().sync(qh, Callback::Published(token));
        self.publications.insert(
            token,
            Publication {
                waiting: Waiting::Clear(reply),
                deadline: Instant::now() + DEADLINE,
            },
        );
    }
    fn read(&mut self, generation: u64, parts: Vec<(String, usize)>, reply: Reply<Read>) {
        let prepared = (|| {
            // A pending publication would answer with the selection it replaces.
            if !self.publications.is_empty() || self.transfers() + parts.len() > MAX_TRANSFERS {
                return Err(Error::Busy);
            }
            if generation != self.generation {
                return Err(Error::Changed);
            }
            if parts.is_empty() {
                return Err(Error::Unavailable);
            }
            for (mime, _) in &parts {
                self.offered(mime)?;
            }
            let offer = self.offer.as_ref().ok_or(Error::Unavailable)?;
            let mut fills = Vec::with_capacity(parts.len());
            for (mime, limit) in parts {
                let (fill, writer) = Fill::new(limit)?;
                offer.receive(mime, writer.as_fd());
                fills.push(fill);
            }
            Ok(fills)
        })();
        match prepared.and_then(|fills| Ok((fills, self.next()?))) {
            Ok((parts, id)) => {
                self.reads.insert(
                    id,
                    Reading {
                        generation,
                        parts,
                        reply,
                        deadline: Instant::now() + DEADLINE,
                        synced: false,
                    },
                );
            }
            Err(error) => {
                let _ = reply.send(Err(error));
            }
        }
    }
    fn stream(&mut self, generation: u64, mime: String) -> Result<OwnedFd, Error> {
        if generation != self.generation {
            return Err(Error::Changed);
        }
        if !valid_mime(&mime) || mime.starts_with(MARKER_PREFIX) {
            return Err(Error::InvalidMetadata);
        }
        self.offered(&mime)?;
        if self.transfers() >= MAX_TRANSFERS {
            return Err(Error::Busy);
        }
        let id = self.next()?;
        let (source_reader, source_writer) = pipe()?;
        let (app_reader, app_writer) = pipe()?;
        let pump = Pump::new(source_reader, app_writer)?;
        self.offer
            .as_ref()
            .ok_or(Error::Unavailable)?
            .receive(mime, source_writer.as_fd());
        self.streams.insert(id, pump);
        Ok(app_reader)
    }
    fn replace(&mut self, id: SourceId, payload: Option<Payload>) -> Result<bool, Error> {
        let Some(own) = self.source.as_ref().filter(|own| own.id == id) else {
            return Ok(false);
        };
        if self.owner() != Some(id) {
            return Ok(false);
        }
        match payload {
            Some(payload) => {
                let mut kind = own.data.kind.lock().unwrap_or_else(|e| e.into_inner());
                let Source::Payload(current) = &*kind else {
                    return Err(Error::Unavailable);
                };
                // The compositor already advertised the types; only bytes can change.
                if !current.types().eq(payload.types()) {
                    return Err(Error::InvalidMetadata);
                }
                *kind = Source::Payload(payload);
            }
            None => {
                // Destroying this particular source cannot clear a replacement
                // set by another client, even if that replacement is in flight.
                if let Some(own) = self.source.take() {
                    own.proxy.destroy();
                }
                if let Some(offer) = self.offer.take() {
                    offer.destroy();
                }
                self.changed();
            }
        }
        Ok(true)
    }
    fn write(&mut self, serial: u32) -> Result<OwnedFd, Error> {
        let forward = self
            .forwards
            .remove(&serial)
            .ok_or(Error::UnknownTransfer)?;
        let Phase::Pending(target) = forward.phase else {
            self.forwards.insert(serial, forward);
            return Err(Error::UnknownTransfer);
        };
        let (reader, writer) = pipe()?;
        let pump = Pump::new(reader, target)?;
        self.forwards.insert(
            serial,
            Forward {
                source: forward.source,
                phase: Phase::Writing {
                    pump: Box::new(pump),
                    done: false,
                },
                expires: Instant::now() + LIFETIME,
            },
        );
        Ok(writer)
    }
    fn done(&mut self, serial: u32, success: bool) -> Result<(), Error> {
        let forward = self
            .forwards
            .get_mut(&serial)
            .ok_or(Error::UnknownTransfer)?;
        match &mut forward.phase {
            Phase::Writing { done: true, .. } => Err(Error::UnknownTransfer),
            _ if !success => {
                self.forwards.remove(&serial);
                Ok(())
            }
            Phase::Writing { done, .. } => {
                *done = true;
                Ok(())
            }
            Phase::Pending(_) => Err(Error::UnknownTransfer),
        }
    }
    fn request(&mut self, request: Request, conn: &Connection, qh: &QueueHandle<Self>) {
        if !self.ready {
            return request.reject(Error::Starting);
        }
        match request {
            Request::Publish(source, reply) => self.publish(source, reply, conn, qh),
            Request::Clear(reply) => self.clear(reply, conn, qh),
            Request::Read {
                generation,
                parts,
                reply,
            } => self.read(generation, parts, reply),
            Request::Stream {
                generation,
                mime,
                reply,
            } => drop(reply.send(self.stream(generation, mime))),
            Request::Replace { id, payload, reply } => drop(reply.send(self.replace(id, payload))),
            Request::Write { serial, reply } => drop(reply.send(self.write(serial))),
            Request::Done {
                serial,
                success,
                reply,
            } => drop(reply.send(self.done(serial, success))),
        }
    }

    /// Advances every transfer and confirms complete reads with a round trip,
    /// so a selection change already queued is seen before they are answered.
    fn pump(&mut self, conn: &Connection, qh: &QueueHandle<Self>) {
        for id in self.step() {
            conn.display().sync(qh, Callback::Read(id));
        }
    }
    /// Advances every transfer one step and retires finished or expired ones.
    /// Returns the reads whose parts have all arrived.
    fn step(&mut self) -> Vec<u64> {
        let now = Instant::now();
        let mut failed = Vec::new();
        let mut complete = Vec::new();
        for (id, read) in &mut self.reads {
            if read.synced {
                continue;
            }
            if let Err(error) = read.parts.iter_mut().try_for_each(Fill::step) {
                failed.push((*id, error));
            } else if read.parts.iter().all(Fill::done) {
                read.synced = true;
                complete.push(*id);
            }
        }
        for (id, error) in failed {
            if let Some(read) = self.reads.remove(&id) {
                let _ = read.reply.send(Err(error));
            }
        }
        self.drains
            .retain_mut(|drain| now < drain.deadline && !drain.step());
        self.streams
            .retain(|_, pump| now < pump.deadline() && matches!(pump.step(), Ok(false)));
        self.forwards.retain(|_, forward| {
            if now >= forward.expires {
                return false;
            }
            match &mut forward.phase {
                Phase::Pending(_) => true,
                Phase::Writing { pump, done } => {
                    now < pump.deadline()
                        && match pump.step() {
                            Ok(eof) => !eof || !*done,
                            Err(_) => false,
                        }
                }
            }
        });
        complete
    }
    fn expire(&mut self) {
        let now = Instant::now();
        let silent: Vec<_> = self
            .reads
            .iter()
            .filter(|(_, read)| now >= read.deadline)
            .map(|(id, _)| *id)
            .collect();
        for id in silent {
            if let Some(read) = self.reads.remove(&id) {
                let _ = read.reply.send(Err(Error::OwnerSilent));
            }
        }
        let unanswered: Vec<_> = self
            .publications
            .iter()
            .filter(|(_, publication)| now >= publication.deadline)
            .map(|(token, _)| *token)
            .collect();
        for token in unanswered {
            let Some(publication) = self.publications.remove(&token) else {
                continue;
            };
            match publication.waiting {
                Waiting::Publish(id, reply) => {
                    if self.source.as_ref().is_some_and(|own| own.id == id)
                        && let Some(own) = self.source.take()
                    {
                        own.proxy.destroy();
                        self.snapshot();
                    }
                    let _ = reply.send(Err(Error::NotAccepted));
                }
                Waiting::Clear(reply) => {
                    let _ = reply.send(Err(Error::NotAccepted));
                }
            }
        }
    }
    fn deadline(&self) -> Option<Instant> {
        let forwards = self.forwards.values().flat_map(|forward| {
            let pump = match &forward.phase {
                Phase::Writing { pump, .. } => Some(pump.deadline()),
                Phase::Pending(_) => None,
            };
            [Some(forward.expires), pump].into_iter().flatten()
        });
        self.startup
            .into_iter()
            .chain(self.publications.values().map(|value| value.deadline))
            .chain(self.reads.values().map(|read| read.deadline))
            .chain(self.drains.iter().map(|drain| drain.deadline))
            .chain(self.streams.values().map(Pump::deadline))
            .chain(forwards)
            .min()
    }
    /// Answers every pending request before the worker stops.
    fn abandon(&mut self, error: &Error) {
        for (_, publication) in std::mem::take(&mut self.publications) {
            match publication.waiting {
                Waiting::Publish(_, reply) => drop(reply.send(Err(error.clone()))),
                Waiting::Clear(reply) => drop(reply.send(Err(error.clone()))),
            }
        }
        for (_, read) in std::mem::take(&mut self.reads) {
            let _ = read.reply.send(Err(error.clone()));
        }
    }
}

pub(crate) fn run(
    options: &Options,
    receiver: &mpsc::Receiver<Request>,
    wake: UnixStream,
    snapshots: &watch::Sender<Snapshot>,
    events: asynchronous::Sender<Transfer>,
    closing: &AtomicBool,
) -> Result<(), Error> {
    let conn = connection(options.compositor_pid)?;
    let mut queue = conn.new_event_queue();
    let qh = queue.handle();
    let mut nonce = [0u8; 16];
    if rustix::rand::getrandom(&mut nonce, rustix::rand::GetRandomFlags::empty())? != nonce.len() {
        return Err(other("Could not create a clipboard identity"));
    }
    let mut state = Worker::new(
        snapshots.clone(),
        events,
        options.serials.clone(),
        u128::from_ne_bytes(nonce),
    );
    state.registry = Some(conn.display().get_registry(&qh, ()));
    conn.display().sync(&qh, Callback::Registry);
    let result = dispatch(receiver, &conn, &mut queue, &qh, &mut state, wake, closing);
    state.abandon(result.as_ref().err().unwrap_or(&Error::Stopped));
    result
}

fn dispatch(
    receiver: &mpsc::Receiver<Request>,
    conn: &Connection,
    queue: &mut EventQueue<Worker>,
    qh: &QueueHandle<Worker>,
    state: &mut Worker,
    mut wake: UnixStream,
    closing: &AtomicBool,
) -> Result<(), Error> {
    let wayland = |error: wayland_client::DispatchError| Error::Io(error.to_string());
    loop {
        if closing.load(Ordering::Acquire) {
            return Ok(());
        }
        queue.dispatch_pending(state).map_err(wayland)?;
        if let Some(failure) = state.failure.take() {
            return Err(failure);
        }
        if state
            .startup
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            return Err(Error::Silent);
        }
        for _ in 0..8 {
            match receiver.try_recv() {
                Ok(request) => state.request(request, conn, qh),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
            }
        }
        state.pump(conn, qh);
        state.expire();
        let write_pending = match queue.flush() {
            Ok(()) => false,
            Err(wayland_client::backend::WaylandError::Io(error))
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                true
            }
            Err(failure) => return Err(Error::Io(failure.to_string())),
        };
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let mut flags = PollFlags::IN;
        if write_pending {
            flags |= PollFlags::OUT;
        }
        let mut fds = vec![
            PollFd::new(&*queue, flags),
            PollFd::new(&wake, PollFlags::IN),
        ];
        for read in state.reads.values().filter(|read| !read.synced) {
            for file in read.parts.iter().filter_map(|part| part.file.as_ref()) {
                fds.push(PollFd::new(file, PollFlags::IN));
            }
        }
        for drain in &state.drains {
            fds.push(PollFd::new(&drain.file, PollFlags::OUT));
        }
        let pumps = state
            .streams
            .values()
            .chain(
                state
                    .forwards
                    .values()
                    .filter_map(|forward| match &forward.phase {
                        Phase::Writing { pump, .. } => Some(pump.as_ref()),
                        Phase::Pending(_) => None,
                    }),
            );
        for pump in pumps {
            if pump.wants_read() {
                fds.push(PollFd::new(&pump.reader, PollFlags::IN));
            }
            if pump.wants_write() {
                fds.push(PollFd::new(&pump.writer, PollFlags::OUT));
            }
        }
        let timeout = state
            .deadline()
            .map(|deadline| Timespec::try_from(deadline.saturating_duration_since(Instant::now())))
            .transpose()
            .map_err(|_| other("Invalid clipboard deadline"))?;
        match poll(&mut fds, timeout.as_ref()) {
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => {
                drop(guard);
                continue;
            }
            Err(failure) => return Err(failure.into()),
        }
        let readable = fds[0]
            .revents()
            .intersects(PollFlags::IN | PollFlags::ERR | PollFlags::HUP);
        drop(fds);
        if readable {
            match guard.read() {
                Ok(_) => {}
                Err(wayland_client::backend::WaylandError::Io(error))
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) => {}
                Err(failure) => return Err(Error::Io(failure.to_string())),
            }
        } else {
            drop(guard);
        }
        let mut buffer = [0u8; 64];
        while matches!(wake.read(&mut buffer), Ok(count) if count > 0) {}
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for Worker {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name, interface, ..
            } if interface == "wl_seat" => {
                if state.seat.is_some() {
                    state.failure = Some(Error::AmbiguousSeat);
                } else {
                    state.seat = Some(registry.bind(name, 1, qh, ()));
                    state.seat_name = Some(name);
                }
            }
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => state.globals.announce(name, &interface, version),
            wl_registry::Event::GlobalRemove { name }
                if state.manager_name == Some(name) || state.seat_name == Some(name) =>
            {
                state.failure = Some(Error::Removed);
            }
            wl_registry::Event::GlobalRemove { name } => state.globals.remove(name),
            _ => {}
        }
    }
}
wayland_client::delegate_noop!(Worker: ignore wl_seat::WlSeat);

impl Dispatch<wl_callback::WlCallback, Callback> for Worker {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        callback: &Callback,
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match callback {
            Callback::Registry => {
                let bound = state
                    .registry
                    .as_ref()
                    .and_then(|registry| state.globals.bind(registry, qh));
                match (bound, &state.seat) {
                    (Some((manager, name)), Some(seat)) => {
                        state.device = Some(manager.get_data_device(seat, qh));
                        state.manager = Some(manager);
                        state.manager_name = Some(name);
                        conn.display().sync(qh, Callback::Device);
                    }
                    (None, _) => state.failure = Some(Error::Unsupported),
                    (_, None) => state.failure = Some(Error::NoSeat),
                }
            }
            Callback::Device => {
                state.startup = None;
                state.ready = true;
                state.snapshot();
            }
            Callback::Published(token) => {
                let Some(publication) = state.publications.remove(token) else {
                    return;
                };
                match publication.waiting {
                    Waiting::Publish(id, reply) => {
                        let result = if state.owner() == Some(id) {
                            Ok(id)
                        } else {
                            Err(Error::Replaced)
                        };
                        let _ = reply.send(result);
                    }
                    Waiting::Clear(reply) => {
                        let result = if state.offer.is_none() {
                            Ok(())
                        } else {
                            Err(Error::Replaced)
                        };
                        let _ = reply.send(result);
                    }
                }
            }
            Callback::Read(id) => {
                let Some(read) = state.reads.remove(id) else {
                    return;
                };
                let result = if read.generation == state.generation {
                    Ok(Read {
                        generation: read.generation,
                        owner: state.owner(),
                        parts: read.parts.into_iter().map(|part| part.bytes).collect(),
                    })
                } else {
                    Err(Error::Changed)
                };
                let _ = read.reply.send(result);
            }
        }
    }
}

/// Handlers shared by both protocol families (see `protocol`).
impl Worker {
    fn selection(&mut self, offer: Option<Offer>) {
        if let Some(previous) = std::mem::replace(&mut self.offer, offer) {
            previous.destroy();
        }
        self.changed();
    }
    fn offered_type(&self, types: &Mutex<Types>, mime: String) {
        let mut types = types.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(marker) = mime.strip_prefix(MARKER_PREFIX) {
            // Markers of other Canopa clients are as private as ours.
            let ours = format!("{:032x}-", self.nonce);
            if let Some(sequence) = marker
                .strip_prefix(&ours)
                .and_then(|value| value.parse().ok())
            {
                types.owned = Some(SourceId {
                    nonce: self.nonce,
                    sequence,
                });
            }
        } else if types.values.len() >= MAX_TYPES || !valid_mime(&mime) {
            types.invalid = true;
        } else if !types.values.contains(&mime) {
            types.values.push(mime);
        }
    }
    /// Another client pastes from one of our sources.
    fn send(&mut self, data: &SourceData, mime: String, fd: OwnedFd) {
        if mime == data.marker || self.transfers() >= MAX_TRANSFERS {
            return;
        }
        let kind = data.kind.lock().unwrap_or_else(|e| e.into_inner());
        match &*kind {
            Source::Payload(payload) => {
                if let Some(bytes) = payload.get(&mime)
                    && let Ok(drain) = Drain::new(File::from(fd), bytes.clone())
                {
                    self.drains.push(drain);
                }
            }
            Source::Forwarded(types) => {
                let current = self.source.as_ref().is_some_and(|own| own.id == data.id);
                if !current || !types.contains(&mime) {
                    return;
                }
                let Some(serial) = self.serials.next() else {
                    self.failure = Some(Error::Exhausted);
                    return;
                };
                let transfer = Transfer {
                    generation: self.generation,
                    serial,
                    mime,
                };
                if self.events.try_send(transfer).is_ok() {
                    self.forwards.insert(
                        serial,
                        Forward {
                            source: data.id,
                            phase: Phase::Pending(fd),
                            expires: Instant::now() + IDLE,
                        },
                    );
                }
            }
        }
    }
    /// One of our sources lost the selection; its proxy is already destroyed.
    fn cancelled(&mut self, data: &SourceData) {
        if self.source.as_ref().is_some_and(|own| own.id == data.id) {
            self.source = None;
            self.snapshot();
        }
        self.forwards.retain(|_, forward| forward.source != data.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worker() -> Worker {
        let (snapshots, _) = watch::channel(Snapshot::default());
        let (events, _) = asynchronous::channel(MAX_TRANSFERS);
        let mut worker = Worker::new(snapshots, events, Serials::starting_after(0), 1);
        worker.ready = true;
        worker
    }
    fn pending(worker: &mut Worker, serial: u32) -> File {
        let (reader, target) = pipe().unwrap();
        worker.forwards.insert(
            serial,
            Forward {
                source: SourceId {
                    nonce: 1,
                    sequence: 1,
                },
                phase: Phase::Pending(target),
                expires: Instant::now() + IDLE,
            },
        );
        File::from(reader)
    }

    #[test]
    fn replacement_workers_share_serials_without_reusing_exhausted_values() {
        let serials = Serials::starting_after(0);
        assert_eq!(serials.next(), Some(1));
        assert_eq!(serials.clone().next(), Some(2));
        serials.0.store(u32::MAX - 1, Ordering::Release);
        assert_eq!(serials.clone().next(), Some(u32::MAX));
        assert_eq!(serials.next(), None);
        assert_eq!(serials.clone().next(), None);
    }

    #[test]
    fn transfer_serials_are_consumed_once_and_completion_waits_for_eof() {
        let mut worker = worker();
        let mut target = pending(&mut worker, 7);
        rustix::fs::fcntl_setfl(&target, rustix::fs::OFlags::NONBLOCK).unwrap();
        assert!(worker.write(8).is_err());
        assert!(worker.done(7, true).is_err());
        let mut writer = File::from(worker.write(7).unwrap());
        assert!(worker.write(7).is_err());
        writer.write_all(b"exact bytes").unwrap();
        drop(writer);
        for _ in 0..4 {
            worker.step();
        }
        let mut bytes = [0; 64];
        let count = target.read(&mut bytes).unwrap();
        assert_eq!(&bytes[..count], b"exact bytes");
        // End of file is withheld until the caller reports success.
        assert_eq!(
            target.read(&mut bytes).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(worker.forwards.contains_key(&7));
        worker.done(7, true).unwrap();
        assert!(worker.done(7, true).is_err());
        worker.step();
        assert_eq!(target.read(&mut bytes).unwrap(), 0);
        assert!(worker.write(7).is_err());
        assert!(worker.done(7, false).is_err());
    }

    #[test]
    fn declined_unanswered_and_expired_transfers_close_the_peer() {
        let mut worker = worker();
        let mut declined = pending(&mut worker, 1);
        worker.done(1, false).unwrap();
        assert_eq!(declined.read(&mut [0; 1]).unwrap(), 0);
        assert!(worker.write(1).is_err());
        let mut expired = pending(&mut worker, 2);
        worker.forwards.get_mut(&2).unwrap().expires = Instant::now() - Duration::from_secs(1);
        worker.step();
        assert_eq!(expired.read(&mut [0; 1]).unwrap(), 0);
        assert!(worker.write(2).is_err());
    }

    #[test]
    fn rejecting_completion_revokes_a_writer_already_handed_to_the_caller() {
        let mut worker = worker();
        let mut peer = pending(&mut worker, 4);
        let mut writer = File::from(worker.write(4).unwrap());
        worker.done(4, false).unwrap();
        assert_eq!(
            writer.write(b"late bytes").unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
        assert_eq!(peer.read(&mut [0; 1]).unwrap(), 0);
    }

    #[test]
    fn payloads_keep_offer_order_and_the_first_bytes_of_a_type() {
        let payload = Payload::default()
            .with("text/plain", *b"a")
            .with("text/html", *b"<b>a</b>")
            .with("text/plain", *b"b");
        assert_eq!(
            payload.types().collect::<Vec<_>>(),
            ["text/plain", "text/html"]
        );
        assert_eq!(&**payload.get("text/plain").unwrap(), b"a");
    }
}
