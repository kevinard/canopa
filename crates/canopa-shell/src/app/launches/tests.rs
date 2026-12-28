use super::*;
use crate::notice::Command;

fn application(id: &str) -> DesktopApplication {
    DesktopApplication {
        id: format!("{id}.desktop"),
        name: id.into(),
        ..DesktopApplication::default()
    }
}

fn target(id: &str) -> Target {
    Target {
        application: application(id),
        action: None,
    }
}

fn window(id: u64, app_id: &str) -> niri_ipc::Window {
    serde_json::from_value(serde_json::json!({
        "id": id, "title": null, "app_id": app_id, "pid": null, "workspace_id": null,
        "is_focused": false, "is_floating": false, "is_urgent": false, "focus_timestamp": null,
        "layout": {
            "pos_in_scrolling_layout": null, "tile_size": [0.0, 0.0], "window_size": [0, 0],
            "tile_pos_in_workspace_view": null, "window_offset_in_tile": [0.0, 0.0],
        },
    }))
    .unwrap()
}

fn show(app: &mut App, windows: Vec<niri_ipc::Window>) {
    let _ = app.update(Message::Niri(crate::niri::NiriEvent::Snapshot(
        crate::wayland_windows::Snapshot::niri(vec![], windows),
    )));
}

fn end(app: &mut App, launch: &str, ending: Ending) {
    let (sender, _receiver) = tokio::sync::oneshot::channel();
    let _ = app.update(Message::Ipc(
        super::super::messages::IpcEvent::LaunchEnded {
            launch: launch.into(),
            ending,
            responder: super::super::messages::ipc_responder(sender),
        },
    ));
}

fn starting(app: &App) -> Vec<&str> {
    app.launches.applications().map(|app| &*app.name).collect()
}

#[test]
fn a_launch_ends_with_its_own_new_window() {
    let applications = [application("writer"), application("foot")];
    let pending = |target| Pending {
        launch: "1".into(),
        target,
        windows: [4].into(),
    };
    let writer = pending(target("writer"));
    assert!(writer.opened(&window(5, "writer"), &applications));
    assert!(!writer.opened(&window(4, "writer"), &applications));
    assert!(!writer.opened(&window(5, "foot"), &applications));
    assert!(!writer.opened(&window(5, ""), &applications));
    // LibreOffice's splash screen, or an application without StartupWMClass.
    assert!(writer.opened(&window(5, "soffice"), &applications));

    let mut htop = target("htop");
    htop.application.terminal = true;
    assert!(pending(htop).opened(&window(5, "foot"), &applications));
}

#[test]
fn only_a_failure_before_the_first_window_is_reported() {
    let (mut app, _) = App::boot(crate::config::Config::default(), vec![]);
    show(&mut app, vec![window(1, "other")]);

    let (opened, _) = app.begin_launch(target("opened"));
    assert_eq!(starting(&app), ["opened"]);
    show(&mut app, vec![window(1, "other")]);
    assert_eq!(starting(&app), ["opened"]);
    show(&mut app, vec![window(1, "other"), window(2, "opened")]);
    assert!(starting(&app).is_empty());
    end(&mut app, &opened, Ending::Failed);

    let (finished, _) = app.begin_launch(target("finished"));
    end(&mut app, &finished, Ending::Finished);
    assert!(starting(&app).is_empty());

    let (slow, _) = app.begin_launch(target("slow"));
    let _ = app.update(Message::Launch(Event::TimedOut {
        launch: slow.clone(),
    }));
    assert!(starting(&app).is_empty());
    end(&mut app, &slow, Ending::Failed);
    assert_eq!(app.notices.sent, []);

    let (crashed, _) = app.begin_launch(target("crashed"));
    end(&mut app, &crashed, Ending::Failed);
    let Some(Command::Show(NoticeSlot::Launch, notice)) = app.notices.sent.last() else {
        panic!("a crash must be reported: {:?}", app.notices.sent)
    };
    assert_eq!(notice.summary, "crashed did not start");
    assert_eq!(notice.source.as_ref().unwrap().desktop_entry, "crashed");

    // Try again follows a new launch and takes the old notification away.
    let [again] = &notice.actions[..] else {
        panic!("one button: {notice:?}")
    };
    let _ = app.update(Message::Notice(again.clone()));
    assert_eq!(starting(&app), ["crashed"]);
    assert_eq!(
        app.notices.sent.last(),
        Some(&Command::Clear(NoticeSlot::Launch))
    );
}

#[test]
fn a_refused_launch_says_why() {
    let (mut app, _) = App::boot(crate::config::Config::default(), vec![]);
    let (launch, _) = app.begin_launch(target("gone"));
    let _ = app.update(Message::Launch(Event::Refused {
        launch,
        error: "gone is not installed".into(),
    }));
    assert!(starting(&app).is_empty());
    assert!(matches!(
        app.notices.sent.last(),
        Some(Command::Show(_, notice)) if notice.body == "gone is not installed"
    ));
}
