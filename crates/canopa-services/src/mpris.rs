//! MPRIS 2 media players on the session bus.
//!
//! Players are identified by bus name, unique owner and bus-server GUID, so a
//! control never reaches a replacement process. Discovery reads only the bus
//! daemon; [`Registry`] bounds the property reads that follow (64 players, 16
//! reads at once) and keeps the last valid reading through a failed read.
//! The Shell owns which player is current and shares it as
//! `org.canopa.Shell.Media`; `canopa_widgets::media::observe` follows that.
//!
//! ```no_run
//! use canopa_services::mpris::{self, Operation};
//! # async fn page() -> Result<(), canopa_services::Error> {
//! let session = canopa_services::bus::session().await?;
//! for player in mpris::players(&session).await? {
//!     println!("{}: {} ({})", player.name, player.label(), player.status);
//!     if player.allows(Operation::Pause) {
//!         // Revalidates owner, track and capability before calling.
//!         mpris::control(&session, &player.id, &player.track, Operation::Pause).await.ok();
//!     }
//! }
//! # Ok(()) }
//! ```
use crate::Error;
use futures_util::{
    StreamExt, TryStreamExt,
    future::BoxFuture,
    stream::{self, FuturesUnordered},
};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc, time::Duration};
use zbus::zvariant::OwnedValue;

pub const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
pub const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
pub const ROOT: &str = "org.mpris.MediaPlayer2";
/// Every player's bus name starts with this.
pub const PREFIX: &str = "org.mpris.MediaPlayer2.";
/// The deadline for discovery, one player's read and one control.
pub const DEADLINE: Duration = Duration::from_millis(800);
/// At most this many players are discovered.
pub const MAX_PLAYERS: usize = 64;
const CONCURRENT_READS: usize = 16;
/// The largest artwork address kept: players may embed the picture itself.
const MAX_ART_BYTES: usize = 8 * 1024 * 1024;
/// A new reading this close to where the last one leads is the same playback.
const POSITION_TOLERANCE_MS: u64 = 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerId {
    pub bus: String,
    pub owner: String,
    pub server: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Player {
    pub id: PlayerId,
    pub name: String,
    pub title: String,
    pub artist: String,
    pub track: String,
    pub status: String,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_next: bool,
    pub can_previous: bool,
    /// Where the track was and how fast it moves, when the player says.
    #[serde(default)]
    pub position: Option<Position>,
    /// The track's length, 0 when unknown (a live stream).
    #[serde(default)]
    pub length_ms: u64,
    #[serde(default)]
    pub can_seek: bool,
    /// `mpris:artUrl` as sent: a file, web or data address of up to 8 MiB.
    /// It stays in this process; [`Player`]s sent elsewhere have none.
    #[serde(skip)]
    pub art: Option<Arc<str>>,
}

/// A playback position on this machine's monotonic clock, so any process can
/// tell where the track is now without asking the player again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub ms: u64,
    /// When the player reported it, as [`monotonic_ms`].
    pub at_ms: u64,
    /// Thousandths of normal speed; 0 while the track does not move.
    pub rate: i32,
}

impl Position {
    /// The position at `monotonic_ms`, within the track.
    pub fn at(self, monotonic_ms: u64, length_ms: u64) -> u64 {
        let elapsed = i128::from(monotonic_ms.saturating_sub(self.at_ms));
        let now = i128::from(self.ms) + elapsed * i128::from(self.rate) / 1000;
        let end = if length_ms == 0 { u64::MAX } else { length_ms };
        now.clamp(0, i128::from(end)) as u64
    }
}

/// The monotonic clock every process on this machine shares.
pub fn monotonic_ms() -> u64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    now.tv_sec as u64 * 1000 + now.tv_nsec as u64 / 1_000_000
}

impl Player {
    /// Whether [`seek`] can address the current track.
    pub fn seekable(&self) -> bool {
        self.can_seek && self.position.is_some() && self.length_ms > 0 && !self.track.is_empty()
    }
    pub fn allows(&self, operation: Operation) -> bool {
        match operation {
            Operation::Play => self.can_play,
            Operation::Pause => self.can_pause,
            Operation::Next => self.can_next,
            Operation::Previous => self.can_previous,
            // MPRIS gates Stop on CanControl alone; a player that can neither
            // play nor pause has nothing to stop.
            Operation::Stop => self.can_play || self.can_pause,
        }
    }
    /// The track's title, or the player's name without one.
    pub fn heading(&self) -> &str {
        if self.title.is_empty() {
            &self.name
        } else {
            &self.title
        }
    }
    /// What goes under [`Self::heading`]: the artist, else the player's name.
    pub fn byline(&self) -> &str {
        match (&*self.artist, &*self.title) {
            ("", "") => "",
            ("", _) => &self.name,
            (artist, _) => artist,
        }
    }
    /// Keep `previous`'s position where this reading only confirms it, so
    /// readings that follow a playing track are not changes.
    fn keep_position(&mut self, previous: &Player) {
        if let (Some(new), Some(old)) = (self.position, previous.position)
            && self.track == previous.track
            && new.rate == old.rate
            && old.at(new.at_ms, self.length_ms).abs_diff(new.ms) < POSITION_TOLERANCE_MS
        {
            self.position = Some(old);
        }
    }
    pub fn label(&self) -> String {
        if self.title.is_empty() {
            self.name.clone()
        } else if self.artist.is_empty() {
            self.title.clone()
        } else {
            format!("{} — {}", self.artist, self.title)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    Previous,
    Play,
    Pause,
    Next,
    Stop,
}

/// Why a control was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MprisError {
    /// The owner or the track changed since the reading the request names.
    #[error("{}", fl!("services-mpris-changed"))]
    Changed,
    /// The player does not currently advertise the operation.
    #[error("{}", fl!("services-mpris-unsupported"))]
    Unsupported,
    /// The player sent invalid properties; the detail is English, for logs.
    #[error("{}", fl!("services-mpris-invalid", detail = .0.to_string()))]
    Invalid(&'static str),
    #[error(transparent)]
    Bus(#[from] Error),
}

impl From<zbus::Error> for MprisError {
    fn from(error: zbus::Error) -> Self {
        Self::Bus(error.into())
    }
}

impl From<zbus::fdo::Error> for MprisError {
    fn from(error: zbus::fdo::Error) -> Self {
        Self::Bus(error.into())
    }
}

/// Plain text without control characters, at most 512 characters.
pub fn bounded(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control())
        .take(512)
        .collect()
}

/// Read the player that currently owns `bus`.
pub async fn read_player(conn: &zbus::Connection, bus: String) -> Result<Player, MprisError> {
    let dbus = zbus::fdo::DBusProxy::new(conn).await?;
    let owner = dbus
        .get_name_owner(
            bus.as_str()
                .try_into()
                .map_err(|_| MprisError::Invalid("Invalid player name"))?,
        )
        .await?
        .to_string();
    read_owned_player(
        conn,
        PlayerId {
            bus,
            owner,
            server: conn.server_guid().to_string(),
        },
    )
    .await
}

/// Read the player at `id`'s unique owner.
pub async fn read_owned_player(
    conn: &zbus::Connection,
    id: PlayerId,
) -> Result<Player, MprisError> {
    let props = zbus::fdo::PropertiesProxy::builder(conn)
        .destination(id.owner.clone())?
        .path(MPRIS_PATH)?
        .build()
        .await?;
    let values = props
        .get_all(zbus::names::InterfaceName::from_static_str_unchecked(
            PLAYER,
        ))
        .await?;
    let root = props
        .get_all(zbus::names::InterfaceName::from_static_str_unchecked(ROOT))
        .await
        .unwrap_or_default();
    let metadata = values
        .get("Metadata")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| HashMap::<String, OwnedValue>::try_from(v).ok())
        .unwrap_or_default();
    let string = |map: &HashMap<String, OwnedValue>, key: &str| {
        map.get(key)
            .and_then(|v| <&str>::try_from(v).ok())
            .map(bounded)
            .unwrap_or_default()
    };
    let enabled = |key: &str| {
        values
            .get(key)
            .and_then(|v| bool::try_from(v).ok())
            .unwrap_or(false)
    };
    let can_control = enabled("CanControl");
    let artists = metadata
        .get("xesam:artist")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| Vec::<String>::try_from(v).ok())
        .unwrap_or_default();
    let name = string(&root, "Identity");
    let status = string(&values, "PlaybackStatus");
    if !matches!(status.as_str(), "Playing" | "Paused" | "Stopped") {
        return Err(MprisError::Invalid("Invalid playback state"));
    }
    let track = metadata
        .get("mpris:trackid")
        .and_then(|v| <&zbus::zvariant::ObjectPath<'_>>::try_from(v).ok())
        .map(ToString::to_string)
        .unwrap_or_default();
    let time = |map: &HashMap<String, OwnedValue>, key: &str| {
        // Microseconds, signed by the specification; some players send unsigned.
        map.get(key)
            .and_then(|v| {
                i64::try_from(v)
                    .ok()
                    .or_else(|| u64::try_from(v).ok()?.try_into().ok())
            })
            .and_then(|us| u64::try_from(us / 1000).ok())
    };
    let rate = values
        .get("Rate")
        .and_then(|v| f64::try_from(v).ok())
        .filter(|rate| rate.is_finite())
        .unwrap_or(1.0);
    let position = time(&values, "Position").map(|ms| Position {
        ms,
        at_ms: monotonic_ms(),
        rate: if status == "Playing" {
            (rate.clamp(-100.0, 100.0) * 1000.0) as i32
        } else {
            0
        },
    });
    let art = metadata
        .get("mpris:artUrl")
        .and_then(|v| <&str>::try_from(v).ok())
        .filter(|art| !art.is_empty() && art.len() <= MAX_ART_BYTES)
        .map(Arc::from);
    if track.len() > 2048 {
        return Err(MprisError::Invalid("Media track identifier too long"));
    }
    let name = if name.is_empty() {
        bounded(id.bus.trim_start_matches(PREFIX))
    } else {
        name
    };
    Ok(Player {
        id,
        name,
        title: string(&metadata, "xesam:title"),
        artist: bounded(&artists.into_iter().take(16).collect::<Vec<_>>().join(", ")),
        track,
        status,
        can_play: can_control && enabled("CanPlay"),
        can_pause: can_control && enabled("CanPause"),
        can_next: can_control && enabled("CanGoNext"),
        can_previous: can_control && enabled("CanGoPrevious"),
        position,
        length_ms: time(&metadata, "mpris:length").unwrap_or(0),
        can_seek: can_control && enabled("CanSeek"),
        art,
    })
}

/// Inventory reads only the bus daemon. Slow player properties are separate work.
pub async fn discover_owners(conn: &zbus::Connection) -> Result<Vec<PlayerId>, Error> {
    tokio::time::timeout(DEADLINE, async {
        let dbus = zbus::fdo::DBusProxy::new(conn).await?;
        let mut names: Vec<String> = dbus
            .list_names()
            .await?
            .into_iter()
            .map(|name| name.to_string())
            .filter(|name| name.starts_with(PREFIX))
            .collect();
        names.sort();
        let dbus = &dbus;
        let owners: Vec<Option<PlayerId>> = stream::iter(names.into_iter().take(MAX_PLAYERS))
            .map(|bus| async move {
                let name = zbus::names::BusName::try_from(bus.as_str())
                    .map_err(|_| Error::Invalid("Invalid player name"))?;
                match dbus.get_name_owner(name).await {
                    Ok(owner) => Ok(Some(PlayerId {
                        bus,
                        owner: owner.to_string(),
                        server: conn.server_guid().to_string(),
                    })),
                    // The name can disappear between ListNames and GetNameOwner.
                    Err(zbus::fdo::Error::NameHasNoOwner(_)) => Ok(None),
                    Err(error) => Err(Error::from(error)),
                }
            })
            .buffer_unordered(CONCURRENT_READS)
            .try_collect()
            .await?;
        Ok::<_, Error>(owners.into_iter().flatten().collect())
    })
    .await?
}

struct PlayerRecord {
    id: PlayerId,
    player: Option<Player>,
    dirty: bool,
    reading: Option<u64>,
    initialized: bool,
}

/// A finished read for [`Registry::finish_read`].
pub type ReadResult = (PlayerId, u64, Option<Player>);

/// Discovered players and their bounded, signal-driven property reads.
///
/// Feed it inventories ([`discover_owners`]) and signals; it starts at most
/// 16 reads at once, one per player, and keeps a player's last valid reading
/// when a read fails. A read retired by a newer one never replaces data.
#[derive(Default)]
pub struct Registry {
    records: HashMap<String, PlayerRecord>,
    next_read: u64,
}

impl Registry {
    pub fn reconcile_owners(&mut self, owners: Vec<PlayerId>) {
        let mut previous = std::mem::take(&mut self.records);
        self.records = owners
            .into_iter()
            .map(|id| {
                let record = previous
                    .remove(&id.bus)
                    .filter(|record| record.id == id)
                    .unwrap_or_else(|| PlayerRecord {
                        id: id.clone(),
                        player: None,
                        dirty: true,
                        reading: None,
                        initialized: false,
                    });
                (id.bus, record)
            })
            .collect();
    }

    pub fn dirty(&mut self, bus: &str) {
        if let Some(record) = self.records.get_mut(bus) {
            record.dirty = true;
        }
    }

    pub fn properties_changed(&mut self, owner: &str) {
        for record in self
            .records
            .values_mut()
            .filter(|record| record.id.owner == owner)
        {
            record.dirty = true;
        }
    }

    /// Apply a [`seeked_rule`] signal: the player jumped to `position_us`.
    pub fn seeked(&mut self, owner: &str, position_us: i64) -> bool {
        let mut moved = false;
        for position in self
            .records
            .values_mut()
            .filter(|record| record.id.owner == owner)
            .filter_map(|record| record.player.as_mut()?.position.as_mut())
        {
            position.ms = u64::try_from(position_us / 1000).unwrap_or(0);
            position.at_ms = monotonic_ms();
            moved = true;
        }
        moved
    }

    pub fn start_reads(
        &mut self,
        conn: &zbus::Connection,
        reads: &mut FuturesUnordered<BoxFuture<'static, ReadResult>>,
    ) {
        for record in self.records.values_mut() {
            if reads.len() == CONCURRENT_READS {
                break;
            }
            if !record.dirty || record.reading.is_some() {
                continue;
            }
            record.dirty = false;
            self.next_read = self.next_read.wrapping_add(1);
            let read_id = self.next_read;
            record.reading = Some(read_id);
            let id = record.id.clone();
            let conn = conn.clone();
            reads.push(Box::pin(async move {
                let player = tokio::time::timeout(DEADLINE, read_owned_player(&conn, id.clone()))
                    .await
                    .ok()
                    .and_then(Result::ok);
                (id, read_id, player)
            }));
        }
    }

    pub fn finish_read(&mut self, (id, read_id, player): ReadResult) -> bool {
        let Some(record) = self
            .records
            .get_mut(&id.bus)
            .filter(|record| record.id == id && record.reading == Some(read_id))
        else {
            return false;
        };
        record.reading = None;
        let initial_read = !record.initialized;
        record.initialized = true;
        // One read per live record may advance the display even during a burst.
        // Signals received during that read retain the next refresh obligation.
        if let Some(mut player) = player {
            if let Some(previous) = &record.player {
                player.keep_position(previous);
            }
            if record.player.as_ref() != Some(&player) {
                record.player = Some(player);
                return true;
            }
        }
        // A failed metadata read is not evidence of departure. Retain the last
        // valid presentation (including manual selection) until ownership changes.
        initial_read
    }

    pub fn initial_reads_complete(&self) -> bool {
        !self.records.is_empty() && self.records.values().all(|record| record.initialized)
    }

    pub fn players(&self) -> Vec<Player> {
        self.records
            .values()
            .filter_map(|record| record.player.clone())
            .collect()
    }
}

/// Every discovered player, read once.
pub async fn players(conn: &zbus::Connection) -> Result<Vec<Player>, Error> {
    let owners = discover_owners(conn).await?;
    let mut players: Vec<Player> = stream::iter(owners)
        .map(|id| async move {
            tokio::time::timeout(DEADLINE, read_owned_player(conn, id))
                .await
                .ok()
                .and_then(Result::ok)
        })
        .buffer_unordered(CONCURRENT_READS)
        .filter_map(std::future::ready)
        .collect()
        .await;
    players.sort_by(|a, b| a.id.bus.cmp(&b.id.bus));
    Ok(players)
}

/// Re-read `player`: the owner must be the same process and the track the one shown.
async fn unchanged(
    conn: &zbus::Connection,
    player: &PlayerId,
    track: &str,
) -> Result<Player, MprisError> {
    let current = read_player(conn, player.bus.clone()).await?;
    if current.id != *player || current.track != track {
        return Err(MprisError::Changed);
    }
    Ok(current)
}

/// Move `track` to `position_ms` after the same checks as [`control`].
pub async fn seek(
    conn: &zbus::Connection,
    player: &PlayerId,
    track: &str,
    position_ms: u64,
) -> Result<(), MprisError> {
    let current = unchanged(conn, player, track).await?;
    if !current.seekable() {
        return Err(MprisError::Unsupported);
    }
    let track = zbus::zvariant::ObjectPath::try_from(track)
        .map_err(|_| MprisError::Invalid("Invalid media track identifier"))?;
    // A position past the end is one players ignore.
    let position = position_ms.min(current.length_ms).saturating_mul(1000);
    conn.call_method(
        Some(player.owner.as_str()),
        MPRIS_PATH,
        Some(PLAYER),
        "SetPosition",
        &(track, i64::try_from(position).unwrap_or(i64::MAX)),
    )
    .await?;
    Ok(())
}

/// Ask `player` for `operation` after re-reading it: the owner must be the
/// same process, the track the one shown, and the operation still allowed.
pub async fn control(
    conn: &zbus::Connection,
    player: &PlayerId,
    track: &str,
    operation: Operation,
) -> Result<(), MprisError> {
    let current = unchanged(conn, player, track).await?;
    if !current.allows(operation) {
        return Err(MprisError::Unsupported);
    }
    let method = match operation {
        Operation::Previous => "Previous",
        Operation::Play => "Play",
        Operation::Pause => "Pause",
        Operation::Next => "Next",
        Operation::Stop => "Stop",
    };
    // Address the captured unique owner. Never redirect a late click to a replacement process.
    conn.call_method(
        Some(player.owner.as_str()),
        MPRIS_PATH,
        Some(PLAYER),
        method,
        &(),
    )
    .await?;
    Ok(())
}

/// Properties of any player. Install before discovery to close the startup race.
pub fn properties_rule() -> zbus::Result<zbus::MatchRule<'static>> {
    Ok(zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(MPRIS_PATH)?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .build())
}

/// Jumps within a track, which players announce apart from their properties.
pub fn seeked_rule() -> zbus::Result<zbus::MatchRule<'static>> {
    Ok(zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(MPRIS_PATH)?
        .interface(PLAYER)?
        .member("Seeked")?
        .build())
}

/// Bus name ownership; players come and go with their names.
pub fn owners_rule() -> zbus::Result<zbus::MatchRule<'static>> {
    Ok(zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.DBus")?
        .interface("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .build())
}

#[cfg(test)]
mod tests;
