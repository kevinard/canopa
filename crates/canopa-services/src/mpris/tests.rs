use super::*;
use crate::testing::{
    TestBus,
    mpris::{export, player},
};

#[test]
fn text_is_bounded_and_handles_missing_metadata() {
    assert_eq!(bounded("a\nb\tc"), "abc");
    assert_eq!(bounded(&"é".repeat(1000)).chars().count(), 512);
    let mut p = player("Radio", "Playing");
    p.title.clear();
    p.artist.clear();
    assert_eq!(p.label(), "Radio");
}

#[tokio::test]
async fn players_are_read_and_controls_revalidate_owner_track_and_capability() {
    let bus = TestBus::new();
    let client = bus.connect().await;
    assert!(players(&client).await.unwrap().is_empty());
    let (_a, a) = export(&bus, player("a", "Playing")).await;
    let (_b, _) = export(&bus, player("b", "Paused")).await;
    let found = players(&client).await.unwrap();
    assert_eq!(
        found.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        ["a", "b"]
    );
    let current = &found[0];
    assert_ne!(current.id.owner, ":1.a", "the real owner is read back");
    control(&client, &current.id, &current.track, Operation::Pause)
        .await
        .unwrap();
    assert_eq!(*a.1.lock().unwrap(), ["Pause"]);
    control(&client, &current.id, &current.track, Operation::Stop)
        .await
        .unwrap();
    assert_eq!(*a.1.lock().unwrap(), ["Pause", "Stop"]);
    assert_eq!(
        control(&client, &current.id, &current.track, Operation::Previous).await,
        Err(MprisError::Unsupported)
    );
    assert_eq!(
        control(&client, &current.id, "/track/two", Operation::Play).await,
        Err(MprisError::Changed)
    );
    let mut replaced = current.id.clone();
    replaced.owner = found[1].id.owner.clone();
    assert_eq!(
        control(&client, &replaced, &current.track, Operation::Play).await,
        Err(MprisError::Changed)
    );
    assert_eq!(a.1.lock().unwrap().len(), 2);
}

#[test]
fn a_position_moves_at_its_rate_and_stays_within_the_track() {
    let playing = Position {
        ms: 10_000,
        at_ms: 500,
        rate: 1000,
    };
    assert_eq!(playing.at(2500, 60_000), 12_000);
    assert_eq!(playing.at(2500, 0), 12_000, "a stream has no end");
    assert_eq!(playing.at(90_000, 60_000), 60_000);
    assert_eq!(Position { rate: 0, ..playing }.at(2500, 60_000), 10_000);
    let double = Position {
        rate: 2000,
        ..playing
    };
    assert_eq!(double.at(2500, 60_000), 14_000);
    let rewinding = Position {
        rate: -8000,
        ..playing
    };
    assert_eq!(rewinding.at(2500, 60_000), 0);
}

#[tokio::test]
async fn seeking_addresses_the_shown_track_and_signals_move_the_position() {
    let bus = TestBus::new();
    let client = bus.connect().await;
    let mut shown = player("a", "Playing");
    shown.length_ms = 60_000;
    shown.can_seek = true;
    shown.art = Some("https://example.org/cover.jpg".into());
    let (_a, a) = export(&bus, shown).await;
    let read = players(&client).await.unwrap().remove(0);
    assert_eq!(read.length_ms, 60_000);
    assert_eq!(read.art.as_deref(), Some("https://example.org/cover.jpg"));
    assert_eq!(read.position.unwrap().rate, 1000);
    seek(&client, &read.id, &read.track, 30_000).await.unwrap();
    seek(&client, &read.id, &read.track, 90_000).await.unwrap();
    assert_eq!(
        *a.1.lock().unwrap(),
        [
            "SetPosition /track/one 30000000",
            "SetPosition /track/one 60000000"
        ]
    );
    assert_eq!(
        seek(&client, &read.id, "/track/two", 0).await,
        Err(MprisError::Changed)
    );
    a.0.lock().unwrap().can_seek = false;
    assert_eq!(
        seek(&client, &read.id, &read.track, 0).await,
        Err(MprisError::Unsupported)
    );

    let mut registry = Registry::default();
    registry.reconcile_owners(vec![read.id.clone()]);
    let mut reads = FuturesUnordered::new();
    registry.start_reads(&client, &mut reads);
    assert!(registry.finish_read(reads.next().await.unwrap()));
    // The same playback read again a moment later is not a change.
    registry.properties_changed(&read.id.owner);
    registry.start_reads(&client, &mut reads);
    assert!(!registry.finish_read(reads.next().await.unwrap()));
    assert!(registry.seeked(&read.id.owner, 42_000_000));
    assert!(!registry.seeked(":1.999", 0));
    assert_eq!(registry.players()[0].position.unwrap().ms, 42_000);
}
