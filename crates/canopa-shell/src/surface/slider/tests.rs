use super::*;
use iced::advanced::renderer::Headless;

fn spec() -> PanelSlider {
    PanelSlider {
        key: "level".into(),
        label: "Level".into(),
        min: 0,
        max: 100,
        step: 1,
        value: 40,
        unit: "%".into(),
    }
}
/// A panel slider: commits arrive as `VolumeSet`, a grab as `VolumeToggleMute`.
fn slider<'a>(playback: Option<Playback>) -> NumericSlider<'a> {
    NumericSlider {
        spec: spec(),
        focused: true,
        commit: Box::new(|value| Some(Message::VolumeSet(value as u8))),
        grabbed: Some(Message::VolumeToggleMute),
        playback,
    }
}
fn event(
    tree: &mut Tree,
    renderer: &Renderer,
    generation: u64,
    input: Event,
    point: iced::Point,
) -> Vec<Message> {
    let mut view = slider(None).identified(generation.to_string());
    tree.diff(view.as_widget());
    let viewport = Rectangle::with_size(Size::new(320.0, 90.0));
    let layout = view.as_widget_mut().layout(
        tree,
        renderer,
        &layout::Limits::new(Size::ZERO, viewport.size()),
    );
    let mut messages = Vec::new();
    view.as_widget_mut().update(
        tree,
        &input,
        Layout::new(&layout),
        mouse::Cursor::Available(point),
        renderer,
        &mut iced::advanced::clipboard::Null,
        &mut Shell::new(&mut messages),
        &viewport,
    );
    messages
}
fn values(messages: &[Message]) -> Vec<u16> {
    messages
        .iter()
        .filter_map(|message| {
            let Message::VolumeSet(value) = message else {
                return None;
            };
            Some(u16::from(*value))
        })
        .collect()
}
#[tokio::test]
async fn slider_drag_commits_the_final_value_once_and_replacement_cancels_it() {
    let renderer = Renderer::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some("tiny-skia"))
        .await
        .unwrap();
    let mut tree = Tree::empty();
    let start = iced::Point::new(100.0, 40.0);
    let end = iced::Point::new(400.0, 40.0);
    let down = event(
        &mut tree,
        &renderer,
        1,
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        start,
    );
    assert!(values(&down).is_empty());
    assert!(matches!(down.as_slice(), [Message::VolumeToggleMute]));
    assert!(
        values(&event(
            &mut tree,
            &renderer,
            1,
            Event::Mouse(mouse::Event::CursorMoved { position: end }),
            end
        ))
        .is_empty()
    );
    let released = event(
        &mut tree,
        &renderer,
        1,
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        end,
    );
    assert_eq!(values(&released), [100]);
    assert!(
        values(&event(
            &mut tree,
            &renderer,
            1,
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            end
        ))
        .is_empty()
    );
    event(
        &mut tree,
        &renderer,
        1,
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        start,
    );
    assert!(
        values(&event(
            &mut tree,
            &renderer,
            2,
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            end
        ))
        .is_empty()
    );
}
#[tokio::test]
async fn slider_keyboard_repeats_preview_then_commit_and_home_end_reach_bounds() {
    use iced::keyboard::{self, Key, key::Named};
    let renderer = Renderer::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some("tiny-skia"))
        .await
        .unwrap();
    let mut tree = Tree::empty();
    let key = |named, pressed, repeat| {
        let key = Key::Named(named);
        if pressed {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                physical_key: keyboard::key::Physical::Code(keyboard::key::Code::ArrowRight),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::empty(),
                text: None,
                repeat,
            })
        } else {
            Event::Keyboard(keyboard::Event::KeyReleased {
                key: key.clone(),
                modified_key: key,
                physical_key: keyboard::key::Physical::Code(keyboard::key::Code::ArrowRight),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::empty(),
            })
        }
    };
    // The pointer is outside the control: keyboard focus, not hover, owns these keys.
    let point = iced::Point::new(900.0, 900.0);
    for repeat in [false, true] {
        assert!(
            values(&event(
                &mut tree,
                &renderer,
                1,
                key(Named::ArrowRight, true, repeat),
                point
            ))
            .is_empty()
        );
    }
    assert_eq!(
        values(&event(
            &mut tree,
            &renderer,
            1,
            key(Named::ArrowRight, false, false),
            point
        )),
        [42]
    );
    // A second release must win even when it returns to the advertised value
    // before the first command's authoritative replacement has arrived.
    for repeat in [false, true] {
        event(
            &mut tree,
            &renderer,
            1,
            key(Named::ArrowLeft, true, repeat),
            point,
        );
    }
    assert_eq!(
        values(&event(
            &mut tree,
            &renderer,
            1,
            key(Named::ArrowLeft, false, false),
            point
        )),
        [40]
    );
    for (named, value) in [(Named::Home, 0), (Named::End, 100)] {
        event(&mut tree, &renderer, 1, key(named, true, false), point);
        assert_eq!(
            values(&event(
                &mut tree,
                &renderer,
                1,
                key(named, false, false),
                point
            )),
            [value]
        );
    }
    event(
        &mut tree,
        &renderer,
        1,
        key(Named::ArrowLeft, true, false),
        point,
    );
    event(
        &mut tree,
        &renderer,
        2,
        key(Named::ArrowLeft, true, true),
        point,
    );
    assert!(
        values(&event(
            &mut tree,
            &renderer,
            2,
            key(Named::ArrowLeft, false, false),
            point
        ))
        .is_empty(),
        "replacement cancels the held key, including later OS repeats"
    );
    event(
        &mut tree,
        &renderer,
        2,
        key(Named::ArrowLeft, true, false),
        point,
    );
    assert_eq!(
        values(&event(
            &mut tree,
            &renderer,
            2,
            key(Named::ArrowLeft, false, false),
            point
        )),
        [39],
        "a fresh key press still works after replacement"
    );
}

#[test]
fn a_playing_track_moves_and_a_seek_leads_until_it_settles() {
    let start = monotonic_ms();
    let playback = |ms, rate| {
        Some(Playback {
            position: Position {
                ms,
                at_ms: start.saturating_sub(5000),
                rate,
            },
            length_ms: 100_000,
        })
    };
    let playing = slider(playback(10_000, 1000));
    assert!((15..=16).contains(&playing.resting(None)));
    assert_eq!(slider(playback(10_000, 0)).resting(None), 10);
    assert_eq!(slider(playback(98_000, 1000)).resting(None), 100);

    let mut state = State {
        value: 60,
        pointer: false,
        keyboard: false,
        submitted: None,
        sought: None,
    };
    let mut messages = Vec::new();
    playing.commit(&mut state, &mut Shell::new(&mut messages));
    assert_eq!(values(&messages), [60]);
    assert!((60..=61).contains(&playing.resting(state.sought)));
    // A player that never confirms leaves the slider where the track is.
    state.sought.as_mut().unwrap().1 = Instant::now() - SEEK_SETTLES;
    assert!((15..=16).contains(&playing.resting(state.sought)));
}
