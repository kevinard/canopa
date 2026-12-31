use super::{link::testing::Shell, *};

fn state() -> Snapshot {
    let p = media::Player {
        id: media::PlayerId {
            bus: "org.mpris.MediaPlayer2.test".into(),
            owner: ":1.42".into(),
            server: "test".into(),
        },
        name: "Player".into(),
        title: "Song".into(),
        artist: "Artist".into(),
        track: "/track/one".into(),
        status: "Playing".into(),
        can_play: true,
        can_pause: true,
        can_next: false,
        can_previous: false,
        position: None,
        length_ms: 0,
        can_seek: false,
        art: None,
    };
    Snapshot {
        available: true,
        selected: Some(p.id.clone()),
        players: vec![p],
        pinned: false,
        artwork: None,
    }
}

fn event(target: InteractionTarget, key: &str, value: Option<&str>) -> Event {
    Event::Rich {
        event: InteractionEvent::Invoke {
            target,
            action_key: key.into(),
            value: value.map(str::to_owned),
        },
        activation_token: None,
    }
}

#[test]
fn only_supported_actions_are_advertised_and_each_asks_for_its_player() {
    let mut panel = MediaPanel::default();
    let mut state = state();
    let mut second = state.players[0].clone();
    second.id.bus.push('2');
    state.players.push(second);
    let content = panel.content(&state, None);
    content.validate().unwrap();
    let track = &content.sections[0].items[0];
    assert_eq!(track.title, "Song");
    let keys: Vec<_> = track.actions.iter().map(|a| a.key.as_str()).collect();
    assert_eq!(keys, ["pause"]);
    let pause = event(
        InteractionTarget::Item { id: "track".into() },
        "pause",
        None,
    );
    assert!(matches!(
        panel.request(&pause),
        Some(Request::Control {
            operation: Operation::Pause,
            ..
        })
    ));
    let select = event(
        InteractionTarget::Section {
            id: "players".into(),
        },
        "player",
        Some("0"),
    );
    assert!(matches!(
        panel.request(&select),
        Some(Request::Select(Some(_)))
    ));
}

#[test]
fn a_track_shows_its_picture_and_moves_within_its_length() {
    let mut panel = MediaPanel::default();
    let mut state = state();
    state.artwork = Some("/run/cover".into());
    let content = panel.content(&state, None);
    assert_eq!(content.sections.len(), 1, "one player leaves no choice");
    let track = &content.sections[0].items[0];
    assert_eq!(track.body.as_deref(), Some("Artist"));
    assert!(track.slider.is_none(), "a stream has nowhere to move to");

    let player = &mut state.players[0];
    player.length_ms = 247_900;
    player.can_seek = true;
    player.position = Some(Position {
        ms: 83_400,
        at_ms: 7,
        rate: 1000,
    });
    let content = panel.content(&state, None);
    let track = &content.sections[0].items[0];
    let playback = track.playback.as_ref().unwrap();
    assert_eq!(playback.artwork.as_deref(), Some("/run/cover"));
    assert_eq!((playback.position_ms, playback.at_ms), (83_400, 7));
    let slider = track.slider.as_ref().unwrap();
    assert_eq!((slider.value, slider.max), (83, 247));
    let seek = |value| {
        event(
            InteractionTarget::Item { id: "track".into() },
            "seek",
            Some(value),
        )
    };
    assert!(matches!(
        panel.request(&seek("120")),
        Some(Request::Seek {
            position_ms: 120_000,
            ..
        })
    ));
}

#[tokio::test]
async fn the_panel_follows_what_the_bar_reads() {
    let _english = crate::i18n_testing::english();
    let (snapshots, source) = watch::channel(Some(Snapshot::default()));
    let (link, host) = link();
    let mut shell = Shell::new(link);
    tokio::spawn(run(host, source));
    let title = |content: &PanelContent| content.sections[0].items[0].title.clone();
    let (_, content) = shell.rich(|_| true).await;
    assert!(title(&content).contains("unavailable"));
    snapshots.send_replace(Some(state()));
    shell.rich(|content| title(content) == "Song").await;
}
