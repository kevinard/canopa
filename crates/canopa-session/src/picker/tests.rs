use super::*;

fn output(name: &str, x: i32) -> ipc::Output {
    ipc::Output {
        name: name.into(),
        make: "Dell Inc.".into(),
        model: "U2720Q".into(),
        background: Background::default(),
        x,
        y: 0,
        width: 1920,
        height: 1080,
        scale: 1,
        built_in: false,
    }
}
fn picker(pictures: &[&str]) -> Picker {
    let settings = Settings::load(
        &canopa_config::Request::Defaults,
        canopa_config::Component::Wallpaper,
    )
    .unwrap()
    .0;
    let mut picker = Picker::new(settings, Vec::new());
    drop(
        picker.update(Message::Scanned(
            pictures
                .iter()
                .map(|path| (path.into(), SystemTime::UNIX_EPOCH))
                .collect(),
        )),
    );
    drop(picker.update(Message::Status(Ok(Box::new(ipc::Response {
        outputs: vec![output("DP-1", 0), output("DP-2", 1920)],
        choices: Some(Choices::default()),
        ..ipc::Response::ok()
    })))));
    picker
}
fn images(picker: &Picker) -> Vec<Option<&str>> {
    picker
        .displays
        .iter()
        .map(|d| d.output.background.image.as_ref().and_then(|p| p.to_str()))
        .collect()
}

#[test]
fn a_choice_applies_to_the_target_and_revert_restores_the_opening_wallpaper() {
    let mut picker = picker(&["/w/a.jpg", "/w/b.jpg"]);
    let index = |picker: &Picker, path: &str| {
        picker
            .pictures
            .iter()
            .position(|p| p.path == Some(path.into()))
            .unwrap()
    };
    let (a, b) = (index(&picker, "/w/a.jpg"), index(&picker, "/w/b.jpg"));
    drop(picker.update(Message::Choose(a)));
    assert_eq!(images(&picker), [Some("/w/a.jpg"); 2]);
    assert!(picker.sending.is_some() && !picker.stale);
    // A second choice waits for the first instead of queueing behind it.
    drop(picker.update(Message::Target(Some("DP-2".into()))));
    drop(picker.update(Message::Choose(b)));
    assert_eq!(images(&picker), [Some("/w/a.jpg"), Some("/w/b.jpg")]);
    assert!(picker.stale);
    // Closing the window waits for both.
    drop(picker.update(Message::Close));
    assert!(picker.closing);
    picker.closing = false;
    drop(picker.update(Message::Applied(Ok(()))));
    assert!(picker.sending.is_some() && !picker.stale);
    assert_eq!(picker.selected(), Some(b));
    drop(picker.update(Message::Target(None)));
    assert_eq!(picker.selected(), None, "the displays differ");
    assert_eq!(picker.focus, Focus::Target(0), "not the file chooser");
    assert!(picker.changed());
    drop(picker.update(Message::Revert));
    assert_eq!(images(&picker), [None; 2]);
    assert!(!picker.changed() && picker.choices == Choices::default());
    // Undo takes back one change at a time, the Revert first.
    drop(picker.undo());
    assert_eq!(images(&picker), [Some("/w/a.jpg"), Some("/w/b.jpg")]);
    drop(picker.undo());
    assert_eq!(images(&picker), [Some("/w/a.jpg"); 2]);
}

#[test]
fn enter_after_a_click_acts_on_what_was_clicked() {
    let mut picker = picker(&["/w/a.jpg"]);
    let index = picker.pictures.iter().position(|p| p.path.is_some());
    drop(picker.update(Message::Choose(index.unwrap())));
    picker.focus = Focus::Revert;
    drop(picker.update(Message::Fit(Fit::Center)));
    drop(picker.activate());
    assert_eq!(images(&picker), [Some("/w/a.jpg"); 2], "not reverted");
}

#[test]
fn undo_passes_over_a_choice_the_daemon_refused() {
    let mut picker = picker(&["/w/a.jpg", "/w/b.jpg", "/w/c.jpg"]);
    let own = |picker: &Picker, path: &str| {
        let path = Some(PathBuf::from(path));
        picker.pictures.iter().position(|p| p.path == path).unwrap()
    };
    let [a, b, c] = ["/w/a.jpg", "/w/b.jpg", "/w/c.jpg"].map(|path| own(&picker, path));
    drop(picker.update(Message::Choose(a)));
    let kept = picker.choices.clone();
    advance(&mut picker, kept.clone(), ["/w/a.jpg"; 2]);
    drop(picker.update(Message::Choose(b)));
    drop(picker.update(Message::Applied(Err("unreadable".into()))));
    report(&mut picker, kept, ["/w/a.jpg"; 2]);
    // Also when another was chosen before the refusal arrived.
    drop(picker.update(Message::Choose(b)));
    drop(picker.update(Message::Choose(c)));
    drop(picker.update(Message::Applied(Err("unreadable".into()))));
    drop(picker.update(Message::Applied(Ok(()))));
    drop(picker.undo());
    assert_eq!(images(&picker), [Some("/w/a.jpg"); 2]);
    drop(picker.undo());
    assert_eq!(images(&picker), [None; 2]);
}

/// What the daemon says after it changed the displays itself.
fn advance(picker: &mut Picker, choices: Choices, images: [&str; 2]) {
    drop(picker.update(Message::Applied(Ok(()))));
    report(picker, choices, images);
}
fn report(picker: &mut Picker, choices: Choices, images: [&str; 2]) {
    let mut outputs: Vec<_> = picker.displays.iter().map(|d| d.output.clone()).collect();
    for (output, image) in outputs.iter_mut().zip(images) {
        output.background.image = Some(image.into());
    }
    drop(picker.update(Message::Status(Ok(Box::new(ipc::Response {
        outputs,
        choices: Some(choices),
        ..ipc::Response::ok()
    })))));
}
#[test]
fn a_fit_applies_to_the_slideshow_and_a_picture_ends_it() {
    let mut picker = picker(&["/w/a.jpg", "/w/b.jpg"]);
    let show = Slideshow {
        directory: "/w".into(),
        interval: 300,
        output: None,
        fit: Fit::Fill,
    };
    let at = |image: &str| {
        let mut state = Saved::default();
        let image = Some(image.into());
        let fit = Fit::Fill;
        state.set(None, Background { image, fit }).unwrap();
        state.slideshow = Some(show.clone());
        state
    };
    let (saved, live) = (at("/w/a.jpg"), at("/w/a.jpg"));
    picker.opening = None;
    advance(&mut picker, Choices { saved, live }, ["/w/a.jpg"; 2]);
    // Looking at it again follows it, and leaves the keyboard where it is.
    picker.keyboard = true;
    picker.focus = Focus::Fit(Fit::Fill);
    let mut choices = picker.choices.clone();
    choices.live = at("/w/b.jpg");
    advance(&mut picker, choices, ["/w/b.jpg"; 2]);
    assert_eq!(images(&picker), [Some("/w/b.jpg"); 2]);
    assert_eq!(picker.focus, Focus::Fit(Fit::Fill));
    assert!(!picker.changed(), "the slideshow moved on by itself");
    drop(picker.update(Message::Fit(Fit::Center)));
    let Choices { saved, live } = &picker.choices;
    for state in [saved, live] {
        assert_eq!(state.slideshow.as_ref().unwrap().fit, Fit::Center);
    }
    // Its fit is not one display's to change.
    let shown = picker.selected().unwrap();
    drop(picker.update(Message::Target(Some("DP-1".into()))));
    assert!(!picker.offers_fits());
    // Even the picture it shows now stays; it goes on on the other display.
    drop(picker.update(Message::Choose(shown)));
    let slideshow = picker.choices.saved.slideshow.as_ref().unwrap();
    assert_eq!(slideshow.output.as_deref(), Some("DP-2"));
    assert_eq!(images(&picker), [Some("/w/b.jpg"); 2]);
    // One on another display is left alone.
    drop(picker.update(Message::Fit(Fit::Fit)));
    let slideshow = picker.choices.live.slideshow.as_ref().unwrap();
    assert_eq!(slideshow.fit, Fit::Center);
}
#[test]
fn a_temporary_picture_on_another_display_stays_temporary() {
    let mut picker = picker(&["/w/a.jpg", "/w/b.jpg"]);
    let mut choices = Choices::default();
    let image = Some("/w/a.jpg".into());
    let fit = Fit::Fill;
    let temporary = Background { image, fit };
    choices.live.set(Some("DP-1"), temporary).unwrap();
    picker.opening = None;
    advance(&mut picker, choices, ["/w/a.jpg", "/w/a.jpg"]);
    drop(picker.update(Message::Target(Some("DP-2".into()))));
    drop(picker.update(Message::Key(
        keyboard::Key::Named(keyboard::key::Named::ArrowRight),
        keyboard::Modifiers::empty(),
    )));
    let Choices { saved, live } = &picker.choices;
    assert!(saved.outputs.contains_key("DP-2") && !saved.outputs.contains_key("DP-1"));
    assert!(live.outputs.contains_key("DP-1"));
    drop(picker.update(Message::Revert));
    assert!(picker.choices.saved.outputs.is_empty());
    assert!(picker.choices.live.outputs.contains_key("DP-1"));
}

#[test]
fn arrows_move_through_the_grid_and_keep_the_column() {
    let names: Vec<_> = (0..12).map(|i| format!("/w/{i:02}.jpg")).collect();
    let mut picker = picker(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let press = |picker: &mut Picker, key| {
        drop(picker.update(Message::Key(
            keyboard::Key::Named(key),
            keyboard::Modifiers::empty(),
        )));
        picker.focus
    };
    use keyboard::key::Named;
    // The default picture leads the installed ones, under the "add" tile.
    picker.focus = Focus::Add;
    assert_eq!(press(&mut picker, Named::ArrowDown), Focus::Picture(0));
    assert_eq!(press(&mut picker, Named::ArrowRight), Focus::Picture(1));
    assert_eq!(images(&picker), [Some("/w/00.jpg"); 2]);
    let below = press(&mut picker, Named::ArrowDown);
    assert!(matches!(below, Focus::Picture(index) if index > 2));
    assert_eq!(press(&mut picker, Named::ArrowUp), Focus::Picture(1));
    assert_eq!(press(&mut picker, Named::ArrowUp), Focus::Add);
}

#[test]
fn a_failed_start_says_so_and_a_later_one_shows_the_picture_in_use() {
    let mut picker = picker(&["/w/a.jpg"]);
    drop(picker.update(Message::Status(Err("no daemon".into()))));
    assert!(picker.unavailable && picker.problem.is_none());
    drop(picker.update(Message::Retry));
    drop(picker.update(Message::Status(Err("no daemon".into()))));
    assert_eq!(picker.problem, Some(fl!("wallpaper-start-failed")));
    drop(picker.update(Message::Retry));
    drop(picker.update(Message::Status(Ok(Box::new(ipc::Response {
        outputs: vec![output("DP-1", 0)],
        ..ipc::Response::ok()
    })))));
    assert!(!picker.unavailable && picker.problem.is_none() && !picker.used);
    assert_eq!(picker.focus, Focus::Picture(0));
}
