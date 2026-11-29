//! Airplane mode through the kernel's rfkill device.
//!
//! `/dev/rfkill` reports every radio (Wi-Fi, Bluetooth, mobile broadband, …)
//! with its soft block (software switch) and hard block (a switch or key the
//! software cannot override): one `ADD` event per radio when it is opened,
//! then `ADD`, `DEL` and `CHANGE` as radios come, go and change. Writing one
//! `CHANGE_ALL` event soft-blocks or unblocks every radio at once. systemd's
//! `uaccess` rule lets the active session write it; elsewhere [`set`] fails
//! with [`Error::NotAuthorized`].
//!
//! [`DEVICE_VARIABLE`] (`CANOPA_RFKILL_DEVICE`) names another device for
//! tests and harnesses, so they never touch real radios. It may name a Unix
//! socket that speaks the device's protocol, such as the one in
//! `testing::rfkill`; a path that does not exist means there are no radios.
//!
//! ```no_run
//! use canopa_services::{ServiceState, rfkill};
//! use futures_util::StreamExt;
//! # async fn page() -> Result<(), canopa_services::Error> {
//! let mut states = rfkill::watch();
//! if let Some(ServiceState::Available(airplane)) = states.next().await
//!     && airplane.radios
//! {
//!     rfkill::set(!airplane.enabled).await?;
//! }
//! # Ok(()) }
//! ```
use crate::{Error, bus::StateStream};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tokio::{
    io::{Interest, unix::AsyncFd},
    sync::mpsc,
};

/// The kernel's rfkill device.
pub const DEVICE: &str = "/dev/rfkill";
/// Names another device or a Unix socket speaking its protocol.
pub const DEVICE_VARIABLE: &str = "CANOPA_RFKILL_DEVICE";

/// Every radio, in events that address them all.
pub(crate) const TYPE_ALL: u8 = 0;
pub(crate) const TYPE_WLAN: u8 = 1;
#[cfg(any(test, feature = "test-support"))]
pub(crate) const TYPE_BLUETOOTH: u8 = 2;
pub(crate) const ADD: u8 = 0;
pub(crate) const DEL: u8 = 1;
pub(crate) const CHANGE: u8 = 2;
pub(crate) const CHANGE_ALL: u8 = 3;
/// More radios than any machine has; events beyond are ignored.
const LIMIT: usize = 128;

/// Airplane mode, from every radio's blocks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Airplane {
    /// Every radio is soft-blocked, and they are of two kinds or more
    /// ([`Self::radios`]): one blocked kind is that radio's switch, not airplane mode.
    pub enabled: bool,
    /// A switch or key keeps a radio off; software cannot turn it on.
    pub hard_blocked: bool,
    /// A switch or key keeps a Wi-Fi radio off, so its software switch cannot help.
    pub wifi_hard_blocked: bool,
    /// Radios of two kinds or more exist (Wi-Fi and Bluetooth), so airplane
    /// mode means more than one radio's switch. With a single kind, turning
    /// that radio off would read as airplane mode; surfaces hide the control.
    pub radios: bool,
}

/// The first 8 bytes of a `struct rfkill_event` (`idx` u32, `type`, `op`,
/// `soft`, `hard`), which every kernel sends. Newer kernels append fields
/// (`rfkill_event_ext`); a read of 8 bytes gets the event without them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Event {
    pub index: u32,
    pub kind: u8,
    pub op: u8,
    pub soft: bool,
    pub hard: bool,
}

impl Event {
    pub const SIZE: usize = 8;

    pub fn parse(bytes: [u8; Self::SIZE]) -> Self {
        Self {
            index: u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            kind: bytes[4],
            op: bytes[5],
            soft: bytes[6] != 0,
            hard: bytes[7] != 0,
        }
    }

    pub fn to_bytes(self) -> [u8; Self::SIZE] {
        let [a, b, c, d] = self.index.to_ne_bytes();
        [
            a,
            b,
            c,
            d,
            self.kind,
            self.op,
            u8::from(self.soft),
            u8::from(self.hard),
        ]
    }
}

/// Each radio's type, soft and hard block, by index.
#[derive(Default)]
struct Radios(BTreeMap<u32, (u8, bool, bool)>);

impl Radios {
    fn apply(&mut self, event: Event) {
        match event.op {
            ADD | CHANGE if self.0.len() < LIMIT || self.0.contains_key(&event.index) => {
                self.0
                    .insert(event.index, (event.kind, event.soft, event.hard));
            }
            DEL => {
                self.0.remove(&event.index);
            }
            _ => {}
        }
    }

    fn airplane(&self) -> Airplane {
        let radios = self
            .0
            .values()
            .map(|(kind, _, _)| kind)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            >= 2;
        Airplane {
            enabled: radios && self.0.values().all(|(_, soft, _)| *soft),
            hard_blocked: self.0.values().any(|(_, _, hard)| *hard),
            wifi_hard_blocked: self
                .0
                .values()
                .any(|(kind, _, hard)| *kind == TYPE_WLAN && *hard),
            radios,
        }
    }
}

/// Collects one event from reads that may return part of it (a socket).
#[derive(Default)]
struct Frame {
    bytes: [u8; Event::SIZE],
    filled: usize,
}

impl Frame {
    /// One read: an event once 8 bytes arrived. The end of the stream is an
    /// error, since the device never ends.
    fn read(&mut self, mut source: impl Read) -> io::Result<Option<Event>> {
        let read = source.read(&mut self.bytes[self.filled..])?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.filled += read;
        if self.filled < Event::SIZE {
            return Ok(None);
        }
        self.filled = 0;
        Ok(Some(Event::parse(self.bytes)))
    }
}

/// [`DEVICE`], or the path in [`DEVICE_VARIABLE`].
pub fn device() -> PathBuf {
    std::env::var_os(DEVICE_VARIABLE).map_or_else(|| DEVICE.into(), PathBuf::from)
}

/// Open the device, or connect to a socket that speaks its protocol. Reads
/// do not block.
fn open(path: &Path, write: bool) -> io::Result<File> {
    use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
    if std::fs::metadata(path)?.file_type().is_socket() {
        let stream = std::os::unix::net::UnixStream::connect(path)?;
        stream.set_nonblocking(!write)?;
        return Ok(File::from(std::os::fd::OwnedFd::from(stream)));
    }
    let mut options = std::fs::OpenOptions::new();
    if write {
        options.write(true);
    } else {
        options.read(true).custom_flags(libc::O_NONBLOCK);
    }
    options.open(path)
}

/// Observe airplane mode on [`device`].
pub fn watch() -> StateStream<Airplane> {
    watch_at(device())
}

/// Observe airplane mode on the device at `path`. A missing device means no
/// radios; another failure is [`crate::ServiceState::Unavailable`] until it
/// opens again.
pub fn watch_at(path: PathBuf) -> StateStream<Airplane> {
    crate::bus::recovering(move |tx| {
        let path = path.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = tx.closed() => {}
                result = observe(&path, &tx) => {
                    if result.is_err() {
                        let _ = tx.send(Err(()));
                    }
                }
            }
        });
    })
}

/// Send the state after the initial dump and after each burst of events.
async fn observe(path: &Path, tx: &mpsc::UnboundedSender<Result<Airplane, ()>>) -> io::Result<()> {
    let file = match open(path, false) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let _ = tx.send(Ok(Airplane::default()));
            return std::future::pending().await;
        }
        file => file?,
    };
    // SAFETY: the `File` owns its descriptor and keeps it open for the
    // lifetime of the `AsyncFd`, which owns the `File`.
    let device = unsafe { AsyncFd::register_with_interest(file, Interest::READABLE) }?;
    let (mut radios, mut frame) = (Radios::default(), Frame::default());
    // The device queues one ADD per radio at open; none when there are none.
    loop {
        match frame.read(device.get_ref()) {
            Ok(event) => event.into_iter().for_each(|event| radios.apply(event)),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
            Err(error) => return Err(error),
        }
    }
    let mut last = radios.airplane();
    if tx.send(Ok(last)).is_err() {
        return Ok(());
    }
    loop {
        let mut ready = device.readable().await?;
        // Until drained, which clears readiness until the next event.
        while let Ok(event) = ready.try_io(|device| frame.read(device.get_ref())) {
            event?.into_iter().for_each(|event| radios.apply(event));
        }
        let now = radios.airplane();
        if last.enabled && !now.enabled {
            // Airplane mode ended (here or by another tool): its record is
            // spent, unless airplane mode came back meanwhile.
            let path = path.to_owned();
            let _ = tokio::task::spawn_blocking(move || forget_spent(&path)).await;
        }
        if now != last {
            if tx.send(Ok(now)).is_err() {
                return Ok(());
            }
            last = now;
        }
    }
}

/// Turn airplane mode on (soft-block every radio) or off on [`device`].
///
/// Turning it off restores the radios that were on when this session turned
/// it on, as Windows and macOS do: a radio switched off before stays off. The
/// choice is kept for the session in [`restore_path`] (the first request's;
/// repeats keep it; see [`plan`] for how it is replayed). Without a record
/// (airplane mode came from a key or another tool) every radio is unblocked.
pub async fn set(enabled: bool) -> Result<(), Error> {
    set_at(device(), enabled).await
}

/// [`set`] on the device at `path`.
pub async fn set_at(path: PathBuf, enabled: bool) -> Result<(), Error> {
    tokio::task::spawn_blocking(move || switch(&path, enabled))
        .await
        .map_err(|_| Error::Refused("the rfkill write stopped".into()))?
        .map_err(|error| match error.kind() {
            io::ErrorKind::PermissionDenied => Error::NotAuthorized,
            io::ErrorKind::NotFound => Error::Unavailable,
            _ => Error::Refused(crate::bus::bounded_text(&error.to_string(), 200)),
        })
}

/// Where the radios to restore are kept: the session's runtime directory for
/// the real device, beside any other device (a test's or harness's socket).
fn restore_path(device: &Path) -> Option<PathBuf> {
    if device == Path::new(DEVICE) {
        std::env::var_os("XDG_RUNTIME_DIR")
            .map(|runtime| PathBuf::from(runtime).join("canopa/airplane-radios"))
    } else {
        let mut name = device.file_name()?.to_owned();
        name.push(".airplane-radios");
        Some(device.with_file_name(name))
    }
}

fn change(index: u32, kind: u8, op: u8, soft: bool) -> [u8; Event::SIZE] {
    Event {
        index,
        kind,
        op,
        soft,
        hard: false,
    }
    .to_bytes()
}

/// One blocking switch: the kernel switches each radio's driver before a
/// write returns.
fn switch(path: &Path, enabled: bool) -> io::Result<()> {
    let restore = restore_path(path);
    // One switch at a time across the session's callers (Shell, Settings),
    // so two requests cannot interleave their records and writes.
    let _lock = restore.as_deref().and_then(|restore| lock(restore).ok());
    let radios = current(path)?;
    if enabled {
        open(path, true)?.write_all(&change(0, TYPE_ALL, CHANGE_ALL, true))?;
        // Remember the radios that were on, once the block took effect. When
        // every radio was already blocked (a repeat, or a key's airplane
        // mode) the record that describes the earlier state stays.
        if let Some(restore) = restore.as_deref()
            && radios.iter().any(|radio| !radio.soft)
        {
            let record: Vec<String> = radios
                .iter()
                .map(|radio| {
                    let state = if radio.soft { "off" } else { "on" };
                    format!("{} {} {state}", radio.index, radio.kind)
                })
                .collect();
            // Without a record, leaving airplane mode unblocks every radio.
            let _ = restore
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(restore, record.join("\n")));
        }
        return Ok(());
    }
    // Off is a no-op unless every radio is blocked: a repeated request (or a
    // stale one) must not unblock radios the person switched off since.
    if !radios.iter().all(|radio| radio.soft) {
        return Ok(());
    }
    let saved = restore
        .as_deref()
        .and_then(|restore| std::fs::read_to_string(restore).ok());
    let mut device = open(path, true)?;
    for (index, kind, op) in plan(saved.as_deref(), &radios) {
        device.write_all(&change(index, kind, op, false))?;
    }
    if let Some(restore) = &restore {
        let _ = std::fs::remove_file(restore);
    }
    Ok(())
}

/// Remove the restore record once airplane mode has ended, under the switch
/// lock and only if radios are still unblocked: a "turn on" that ran in the
/// meantime wrote a record that must stay.
fn forget_spent(device: &Path) {
    let Some(restore) = restore_path(device) else {
        return;
    };
    let _lock = lock(&restore).ok();
    if current(device).is_ok_and(|radios| radios.iter().any(|radio| !radio.soft)) {
        let _ = std::fs::remove_file(restore);
    }
}

/// Hold an exclusive advisory lock beside `restore` until the file is dropped.
fn lock(restore: &Path) -> io::Result<File> {
    use std::os::fd::AsRawFd;
    let mut name = restore.as_os_str().to_owned();
    name.push(".lock");
    if let Some(parent) = restore.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(PathBuf::from(name))?;
    // SAFETY: `flock` on a descriptor this function owns; the lock ends when
    // the returned file closes it.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(file)
}

/// The unblocks (index, type, op) that leave airplane mode from `record`
/// (each radio's index, type and whether it was on when airplane mode began).
///
/// A type whose radios were all on is unblocked as a type: that also covers
/// a radio replugged since (it comes back with a new index) and clears the
/// kernel's default for radios added later. In a type with radios that were
/// off, only those that were on and still exist are unblocked. Without a
/// record (airplane mode came from a key or another tool) every radio is.
fn plan(record: Option<&str>, radios: &[Radio]) -> Vec<(u32, u8, u8)> {
    let entries: Vec<(u32, u8, bool)> = record
        .into_iter()
        .flat_map(str::lines)
        .filter_map(|line| {
            let mut fields = line.split(' ');
            let index = fields.next()?.parse().ok()?;
            let kind = fields.next()?.parse().ok()?;
            let on = match fields.next()? {
                "on" => true,
                "off" => false,
                _ => return None,
            };
            Some((index, kind, on))
        })
        .collect();
    if !entries.iter().any(|(_, _, on)| *on) {
        return vec![(0, TYPE_ALL, CHANGE_ALL)];
    }
    let kinds: std::collections::BTreeSet<u8> = entries.iter().map(|(_, kind, _)| *kind).collect();
    let present = |index: u32, kind: u8| {
        radios
            .iter()
            .any(|radio| radio.index == index && radio.kind == kind)
    };
    let mut writes = Vec::new();
    for kind in &kinds {
        let kind = *kind;
        let of_kind = || entries.iter().filter(move |(_, entry, _)| *entry == kind);
        if of_kind().all(|(_, _, on)| *on) {
            writes.push((0, kind, CHANGE_ALL));
        } else {
            writes.extend(
                of_kind()
                    .filter(|(index, _, on)| *on && present(*index, kind))
                    .map(|(index, kind, _)| (*index, *kind, CHANGE)),
            );
        }
    }
    // A type that appeared during airplane mode (a dongle plugged in) has no
    // earlier choice to keep: it comes back on, and the kernel's default for
    // that type is cleared.
    let mut new_kinds: Vec<u8> = radios
        .iter()
        .map(|radio| radio.kind)
        .filter(|kind| !kinds.contains(kind))
        .collect();
    new_kinds.sort_unstable();
    new_kinds.dedup();
    writes.extend(new_kinds.into_iter().map(|kind| (0, kind, CHANGE_ALL)));
    // Nothing left to restore (the radios that were on are gone): leaving
    // airplane mode must still end it, so every radio comes back.
    // A type-wide write counts only for a type that is present: one for a
    // radio unplugged since clears the kernel default but restores nothing.
    let restores_one = writes.iter().any(|(index, kind, op)| {
        if *op == CHANGE_ALL {
            radios.iter().any(|radio| radio.kind == *kind)
        } else {
            present(*index, *kind)
        }
    });
    if !restores_one {
        return vec![(0, TYPE_ALL, CHANGE_ALL)];
    }
    writes
}

/// One radio as the device reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Radio {
    index: u32,
    kind: u8,
    soft: bool,
}

/// Every radio now, from the device's opening dump.
fn current(path: &Path) -> io::Result<Vec<Radio>> {
    use std::os::unix::fs::FileTypeExt;
    let mut radios = Radios::default();
    let mut frame = Frame::default();
    let socket = std::fs::metadata(path)?.file_type().is_socket();
    let mut source: Box<dyn Read> = if socket {
        // A socket's dump arrives after the connection; wait for it briefly.
        let stream = std::os::unix::net::UnixStream::connect(path)?;
        stream.set_read_timeout(Some(std::time::Duration::from_millis(200)))?;
        Box::new(stream)
    } else {
        Box::new(open(path, false)?)
    };
    loop {
        match frame.read(&mut source) {
            Ok(event) => event.into_iter().for_each(|event| radios.apply(event)),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                break;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(radios
        .0
        .into_iter()
        .map(|(index, (kind, soft, _))| Radio { index, kind, soft })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ServiceState, testing::rfkill::FakeRfkill};
    use futures_util::StreamExt;

    fn event(index: u32, op: u8, soft: bool, hard: bool) -> Event {
        Event {
            index,
            kind: TYPE_WLAN,
            op,
            soft,
            hard,
        }
    }

    #[test]
    fn airplane_mode_needs_every_radio_of_two_kinds_blocked() {
        let bluetooth = |index, op, soft, hard| Event {
            kind: TYPE_BLUETOOTH,
            ..event(index, op, soft, hard)
        };
        let mut radios = Radios::default();
        assert_eq!(radios.airplane(), Airplane::default());
        // A single kind of radio: switching it off is not airplane mode.
        radios.apply(event(0, ADD, true, false));
        assert!(!radios.airplane().radios && !radios.airplane().enabled);
        radios.apply(bluetooth(1, ADD, false, true));
        assert_eq!(
            radios.airplane(),
            Airplane {
                enabled: false,
                hard_blocked: true,
                wifi_hard_blocked: false,
                radios: true
            }
        );
        radios.apply(bluetooth(1, CHANGE, true, false));
        assert!(radios.airplane().enabled);
        radios.apply(event(0, CHANGE, true, true));
        assert!(radios.airplane().wifi_hard_blocked);
        let bytes = event(7, CHANGE, true, false).to_bytes();
        assert_eq!(Event::parse(bytes), event(7, CHANGE, true, false));
    }

    #[test]
    fn a_frame_collects_events_split_across_reads() {
        let bytes = event(3, ADD, true, false).to_bytes();
        let mut frame = Frame::default();
        assert_eq!(frame.read(&bytes[..5]).unwrap(), None);
        assert_eq!(
            frame.read(&bytes[5..]).unwrap(),
            Some(event(3, ADD, true, false))
        );
        assert!(frame.read(&[][..]).is_err(), "the device never ends");
    }

    async fn until(states: &mut StateStream<Airplane>, wanted: Airplane) {
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while states.next().await != Some(ServiceState::Available(wanted)) {}
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn watch_follows_switches_from_any_client() {
        let rfkill = FakeRfkill::serve_demo();
        let mut states = watch_at(rfkill.path.clone());
        let on = Airplane {
            enabled: false,
            radios: true,
            ..Airplane::default()
        };
        until(&mut states, on).await;
        set_at(rfkill.path.clone(), true).await.unwrap();
        until(
            &mut states,
            Airplane {
                enabled: true,
                ..on
            },
        )
        .await;
        assert_eq!(rfkill.soft_blocks(), [true, true]);
        set_at(rfkill.path.clone(), false).await.unwrap();
        until(&mut states, on).await;
    }

    #[tokio::test]
    async fn leaving_airplane_mode_restores_only_the_radios_that_were_on() {
        let rfkill = FakeRfkill::serve_demo();
        let switch = |enabled| {
            let path = rfkill.path.clone();
            async move {
                set_at(path, enabled).await.unwrap();
                settle().await;
            }
        };
        // Bluetooth (radio 1) was off before airplane mode.
        set_one(&rfkill.path, 1, true).await;
        switch(true).await;
        assert_eq!(rfkill.soft_blocks(), [true, true]);
        switch(false).await;
        assert_eq!(rfkill.soft_blocks(), [false, true], "Bluetooth stays off");
        // A repeated "off" changes nothing: Bluetooth stays off.
        switch(false).await;
        assert_eq!(rfkill.soft_blocks(), [false, true], "a repeat is a no-op");
        // A repeated request keeps the first record (every radio is blocked
        // by then), and the record follows the radios, not a stale file.
        switch(true).await;
        switch(true).await;
        switch(false).await;
        assert_eq!(rfkill.soft_blocks(), [false, true], "still only Wi-Fi");
        // Without a record (airplane mode from a key), every radio comes back.
        set_one(&rfkill.path, 0, true).await;
        switch(false).await;
        assert_eq!(rfkill.soft_blocks(), [false, false]);
        // A Wi-Fi radio replugged during airplane mode (a new index) still
        // comes back, and Bluetooth, off before, stays off.
        switch(true).await;
        std::fs::write(restore_path(&rfkill.path).unwrap(), "7 1 on\n1 2 off").unwrap();
        switch(false).await;
        assert_eq!(rfkill.soft_blocks(), [false, true]);
        set_one(&rfkill.path, 1, false).await;
        // A record left behind (another tool left airplane mode while no
        // watcher ran) is replaced by the next "on", which sees radios on.
        switch(true).await;
        set_one(&rfkill.path, 0, false).await;
        set_one(&rfkill.path, 1, false).await;
        set_one(&rfkill.path, 1, true).await;
        switch(true).await;
        switch(false).await;
        assert_eq!(
            rfkill.soft_blocks(),
            [false, true],
            "today's choice, not the old one"
        );
    }

    #[test]
    fn leaving_airplane_mode_restores_by_type_and_skips_what_was_off() {
        let radio = |index, kind| Radio {
            index,
            kind,
            soft: true,
        };
        let radios = [
            radio(0, TYPE_WLAN),
            radio(2, TYPE_BLUETOOTH),
            radio(3, TYPE_BLUETOOTH),
        ];
        // Wi-Fi was on: its whole type, even after a replug changed its index.
        // One Bluetooth radio of two was on: only that one, if still present.
        assert_eq!(
            plan(Some("5 1 on\n2 2 on\n3 2 off\n4 2 on"), &radios),
            [(0, TYPE_WLAN, CHANGE_ALL), (2, TYPE_BLUETOOTH, CHANGE)]
        );
        // No record, an unreadable one, or nothing that was on: every radio.
        let all = [(0, TYPE_ALL, CHANGE_ALL)];
        // Wi-Fi alone was on and is gone (its type-wide write reaches no
        // radio): airplane mode still ends.
        let bluetooth_only = [radio(2, TYPE_BLUETOOTH), radio(3, TYPE_BLUETOOTH)];
        assert_eq!(plan(Some("7 1 on\n2 2 off\n3 2 off"), &bluetooth_only), all);
        // The only radio that was on is gone: airplane mode still ends.
        assert_eq!(
            plan(Some("0 1 off\n9 2 on\n2 2 off\n3 2 off"), &radios),
            all
        );
        // A type plugged in during airplane mode comes back on.
        assert_eq!(
            plan(Some("0 1 on"), &radios),
            [(0, TYPE_WLAN, CHANGE_ALL), (0, TYPE_BLUETOOTH, CHANGE_ALL)]
        );
        assert_eq!(plan(None, &radios), all);
        assert_eq!(plan(Some("garbage"), &radios), all);
        assert_eq!(plan(Some("0 1 off"), &radios), all);
    }

    /// The fake applies writes asynchronously.
    async fn settle() {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }

    /// Soft-block one radio as another tool would.
    async fn set_one(path: &Path, index: u32, soft: bool) {
        let path = path.to_owned();
        tokio::task::spawn_blocking(move || {
            open(&path, true)?.write_all(&change(index, TYPE_ALL, CHANGE, soft))
        })
        .await
        .unwrap()
        .unwrap();
        settle().await;
    }

    #[tokio::test]
    async fn a_missing_device_has_no_radios_and_cannot_be_switched() {
        let missing = tempfile::tempdir().unwrap().path().join("rfkill");
        let mut states = watch_at(missing.clone());
        until(&mut states, Airplane::default()).await;
        assert_eq!(set_at(missing, true).await, Err(Error::Unavailable));
    }
}
