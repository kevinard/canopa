use canopa_settings::{
    display::{Monitor, Saved, TrialRequest, Vrr, automatic_scale},
    input::Input,
    niri::Client,
    preferences::{IdleTimes, Personal},
    profiles::{Book, Switching},
    session::Paths,
    storage::Snapshot,
};
use niri_ipc::{LogicalOutput, Mode, Output, OutputAction, Request, Response, Transform};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    os::unix::{fs::symlink, net::UnixListener},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[test]
fn idle_acknowledgements_reject_native_exit_zero_errors() {
    use canopa_settings::preferences::validate_idle_reply;
    assert!(validate_idle_reply("paused").is_ok());
    assert!(validate_idle_reply("Reloaded successfully").is_ok());
    for reply in ["", "ERROR: Invalid configuration", "Stasis is not running"] {
        assert!(validate_idle_reply(reply).is_err(), "{reply}");
    }
}

#[test]
fn subprocess_output_is_bounded_and_failure_is_reported() {
    use canopa_settings::storage::command;
    assert!(
        command("python3", &["-c".into(), "print('x' * 1048577)".into()])
            .unwrap_err()
            .to_string()
            .contains("budget")
    );
    assert!(
        command(
            "python3",
            &[
                "-c".into(),
                "import sys;sys.stderr.write('owner rejected');sys.exit(1)".into()
            ]
        )
        .unwrap_err()
        .to_string()
        .contains("owner rejected")
    );
    assert!(
        command(
            "python3",
            &[
                "-c".into(),
                "print('invalid clock format');raise SystemExit(1)".into()
            ]
        )
        .unwrap_err()
        .to_string()
        .contains("invalid clock format")
    );
}
#[test]
fn launched_application_errors_are_reported_and_success_is_reaped() {
    use canopa_settings::storage::application;
    application(
        "python3",
        &["-c".into(), "print('application closed')".into()],
    )
    .unwrap();
    assert!(
        application(
            "python3",
            &[
                "-c".into(),
                "import sys;sys.stderr.write('no wallpaper images');sys.exit(1)".into()
            ]
        )
        .unwrap_err()
        .to_string()
        .contains("no wallpaper images")
    );
}

fn paths(root: &std::path::Path) -> Paths {
    let paths = Paths {
        directory: root.join("config/canopa"),
    };
    paths
        .initialize(Some(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../packaging/niri/defaults.kdl")
                .canonicalize()
                .unwrap(),
        ))
        .unwrap();
    paths
}
#[test]
#[ignore = "requires a native Niri parser; the desktop workflow runs this check"]
fn separate_session_defaults_validate_and_existing_files_are_preserved() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    canopa_settings::niri::validate(&paths.niri()).unwrap();
    let connected = output();
    let mut monitor = Monitor::from_output(&connected);
    monitor.scale = 1.5;
    monitor.mode = Some(1);
    monitor.x = 120;
    monitor.vrr = Some(Vrr::OnDemand);
    monitor.main = Some(true);
    let outputs = HashMap::from([(connected.name.clone(), connected)]);
    let source = Snapshot::load(paths.displays()).unwrap();
    let text = canopa_settings::display::text(&source, &[monitor], &outputs).unwrap();
    source
        .save(&text, |candidate| {
            canopa_settings::niri::validate_fragment(&paths, "niri-displays.kdl", candidate)
        })
        .unwrap();
    canopa_settings::niri::validate(&paths.niri()).unwrap();
    std::fs::write(paths.input(), "// user note\n").unwrap();
    paths.initialize(None).unwrap();
    assert_eq!(
        std::fs::read_to_string(paths.input()).unwrap(),
        "// user note\n"
    );
    assert!(!root.path().join("config/niri/config.kdl").exists());
}
#[test]
#[ignore = "requires a native Niri parser; the desktop workflow runs this check"]
fn application_window_rules_validate() {
    use canopa_settings::niri::{Opening, validate, with_application_rule};
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    let mut text = std::fs::read_to_string(paths.niri()).unwrap();
    for (id, opening) in ["firefox", "C++ (dev)", "a|b", "é", "org.x.Y-z"]
        .into_iter()
        .zip(Opening::ALL)
    {
        text = with_application_rule(&text, vec![id.into(), "Other.Class".into()], Some(opening)).0;
    }
    std::fs::write(paths.niri(), &text).unwrap();
    validate(&paths.niri()).unwrap();
    assert_eq!(text.matches("window-rule {").count(), Opening::ALL.len());
}
#[test]
fn input_cursor_round_trips_and_custom_cursor_settings_stay_read_only() {
    let input = Input {
        cursor_size: Some(64),
        cursor_theme: Some("Bibata-Ice".into()),
        ..Default::default()
    };
    let text = input.text().unwrap();
    assert!(text.contains("cursor {\n    xcursor-theme \"Bibata-Ice\"\n    xcursor-size 64\n}"));
    assert_eq!(Input::parse(&text).unwrap(), input);
    assert_eq!(
        Input::parse(&Input::default().text().unwrap())
            .unwrap()
            .cursor_size,
        None
    );
    let custom = format!(
        "{}cursor {{ hide-when-typing; }}\n",
        Input::default().text().unwrap()
    );
    assert!(Input::parse(&custom).is_err());
    assert!(
        Input {
            cursor_size: Some(4),
            ..Default::default()
        }
        .text()
        .is_err()
    );
}
#[test]
#[ignore = "requires a native Niri parser; the desktop workflow runs this check"]
fn input_round_trips_and_actual_niri_validates_the_generated_include() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    let input = Input {
        layouts: "us,fr".into(),
        options: "grp:alt_shift_toggle".into(),
        mouse_speed: -0.4,
        cursor_size: Some(48),
        sticky_keys: true,
        slow_keys: Some(300),
        bounce_keys: Some(150),
        zoom: 150,
        cursor_theme: Some("Adwaita".into()),
        ..Default::default()
    };
    let source = Snapshot::load(paths.input()).unwrap();
    let text = input.text().unwrap();
    assert_eq!(Input::parse(&text).unwrap(), input);
    source
        .save(&text, |candidate| {
            canopa_settings::niri::validate_fragment(&paths, "niri-input.kdl", candidate)
        })
        .unwrap();
    let current = Snapshot::load(paths.input()).unwrap();
    assert!(
        current
            .save("input { not-a-niri-setting; }\n", |candidate| {
                canopa_settings::niri::validate_fragment(&paths, "niri-input.kdl", candidate)
            })
            .is_err()
    );
    assert_eq!(std::fs::read_to_string(paths.input()).unwrap(), text);
    let invalid = Input {
        layouts: "not_a_real_layout".into(),
        ..Default::default()
    };
    assert!(invalid.validate().is_err());
}
#[test]
#[ignore = "requires a native Niri parser; the desktop workflow runs this check"]
fn migrated_shortcut_changes_and_generated_defaults_validate_with_niri() {
    use canopa_settings::{niri::validate, shortcuts::refresh};
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    let defaults = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packaging/niri/defaults.kdl")
        .canonicalize()
        .unwrap();
    // The former first save copied the defaults of that release into niri.kdl;
    // one key changed. Migration recognizes those frozen legacy defaults, not
    // the current ones, which have since gained sections.
    let legacy =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/shortcuts/legacy-defaults.kdl");
    let copied = std::fs::read_to_string(legacy)
        .unwrap()
        .replace("    Mod+Space {", "    Mod+Shift+Space {");
    std::fs::write(
        paths.niri(),
        format!(
            "// Canopa session; your ordinary Niri configuration is separate.\n{copied}include \"niri-input.kdl\"\ninclude \"niri-displays.kdl\"\ninclude \"niri-custom.kdl\"\n"
        ),
    )
    .unwrap();
    validate(&paths.niri()).unwrap();
    assert!(
        refresh(&paths, Some(&defaults), validate)
            .unwrap()
            .is_some()
    );
    validate(&paths.niri()).unwrap();
    let generated = std::fs::read_to_string(paths.generated_shortcuts()).unwrap();
    assert!(generated.contains("Mod+Shift+Space"));
    assert!(!generated.contains("Mod+Space {"));
    assert!(
        std::fs::read_to_string(paths.niri())
            .unwrap()
            .contains("include \"niri-shortcuts.kdl\"")
    );
    assert!(
        refresh(&paths, Some(&defaults), validate)
            .unwrap()
            .is_none()
    );
}
#[test]
fn stale_sources_validation_errors_and_symlinks_cannot_destroy_configuration() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("config.kdl");
    std::fs::write(&path, "schema-version 1\n").unwrap();
    let snapshot = Snapshot::load(&path).unwrap();
    assert!(
        snapshot
            .save("new", |_| anyhow::bail!("rejected by owner"))
            .is_err()
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), snapshot.text);
    std::fs::write(&path, "// external\nschema-version 1\n").unwrap();
    assert!(
        snapshot
            .save("new", |_| Ok(()))
            .unwrap_err()
            .to_string()
            .contains("outside this editor")
    );
    std::fs::remove_file(&path).unwrap();
    let original = root.path().join("original");
    std::fs::write(&original, "keep").unwrap();
    symlink(&original, &path).unwrap();
    let refused = Snapshot::load(&path).unwrap_err().to_string();
    // The page explains why a dotfile-managed link is read-only.
    assert!(refused.contains("symbolic link"), "{refused}");
    assert_eq!(std::fs::read_to_string(original).unwrap(), "keep");
}
#[test]
fn personalization_preserves_other_namespaces_comments_and_custom_lock_fields() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("config.kdl");
    std::fs::write(&path,"schema-version 1\n// retained note\nnotifications { sound enabled=#false; }\nlockscreen { auth-timeout 42;\n// widget note\nwidgets \"keyboard\"; }\n").unwrap();
    let snapshot = Snapshot::load(&path).unwrap();
    let mut value = Personal::load(&snapshot).unwrap();
    value.appearance.color_scheme = canopa_theme::ColorScheme::Light;
    value.lock.dim = 72;
    let text = value.text(&snapshot).unwrap();
    assert!(text.contains("retained note"));
    assert!(text.contains("widget note"));
    assert!(text.contains("auth-timeout 42"));
    let document = canopa_config::Document::parse(
        text.clone(),
        Some(path),
        canopa_config::Format::CanopaV1,
        canopa_config::Component::Lockscreen,
        "",
    )
    .unwrap();
    let parsed = canopa_session_ui::settings::Settings::parse(
        document.selected(),
        document.appearance(),
        None,
        canopa_config::Component::Lockscreen,
    )
    .unwrap();
    assert_eq!(parsed.dim, 72);
    assert_eq!(parsed.auth_timeout, 42);
    assert!(text.contains("enabled=#false"));
}
#[test]
fn repeated_personalization_edits_remain_valid_for_the_owning_schema() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("config.kdl");
    let source = Snapshot::load(&path).unwrap();
    let mut preferences = Personal::load(&source).unwrap();
    preferences.appearance.color_scheme = canopa_theme::ColorScheme::Light;
    std::fs::write(&path, preferences.text(&source).unwrap()).unwrap();
    let source = Snapshot::load(&path).unwrap();
    let mut preferences = Personal::load(&source).unwrap();
    preferences.lock.clock_format = "%H:%M:%S".into();
    std::fs::write(&path, preferences.text(&source).unwrap()).unwrap();
    let reloaded = Personal::load(&Snapshot::load(&path).unwrap()).unwrap();
    assert_eq!(reloaded.lock.clock_format, "%H:%M:%S");
    assert_eq!(
        reloaded.appearance.color_scheme,
        canopa_theme::ColorScheme::Light
    );
}
#[test]
fn personalization_writes_only_the_fonts_chosen_and_unpins_the_interface_font() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("config.kdl");
    std::fs::write(
        root.path().join("theme.kdl"),
        "typography { family \"Hack\" \"Noto Sans\" \"sans-serif\"; }\n",
    )
    .unwrap();
    // Earlier versions always wrote the lock screen's font.
    std::fs::write(
        &path,
        "schema-version 1\nappearance { theme \"theme.kdl\"; }\nlockscreen { font \"Hack\"; }\n",
    )
    .unwrap();
    let source = Snapshot::load(&path).unwrap();
    let mut value = Personal::load(&source).unwrap();
    assert_eq!(value.interface_font(), "Hack");
    assert_eq!(value.lock_font, None);
    let text = value.text(&source).unwrap();
    assert!(
        !text.contains("typography") && !text.contains("Hack"),
        "{text}"
    );

    value.set_monospace_font(Some("Cousine".into()));
    let text = value.text(&source).unwrap();
    assert!(
        !text.contains("family") && text.contains("monospace Cousine"),
        "{text}"
    );

    value.set_interface_font("Inter".into());
    value.lock_font = Some("C059".into());
    std::fs::write(&path, value.text(&source).unwrap()).unwrap();
    let source = Snapshot::load(&path).unwrap();
    let mut value = Personal::load(&source).unwrap();
    // The theme's other families stay as fallbacks.
    assert_eq!(
        value.appearance.typography().family,
        ["Inter", "Noto Sans", "sans-serif"]
    );
    assert_eq!(value.lock.font, "C059");
    value.set_monospace_font(None);
    assert!(!value.text(&source).unwrap().contains("monospace"));
}
#[test]
fn idle_edits_only_numeric_tokens_and_preserves_commands_and_profiles() {
    let original = include_str!("../../../packaging/stasis/stasis.rune");
    let mut times = IdleTimes::parse(original).unwrap();
    times.ac[0] = 900;
    times.battery[2] = 120;
    let text = times.text(original).unwrap();
    assert_eq!(IdleTimes::parse(&text).unwrap(), times);
    assert_eq!(
        original
            .lines()
            .filter(|l| !l.trim_start().starts_with("timeout"))
            .collect::<Vec<_>>(),
        text.lines()
            .filter(|l| !l.trim_start().starts_with("timeout"))
            .collect::<Vec<_>>()
    );
    assert!(
        times
            .text("default:\n lock_screen:\n timeout 30\n end\nend\n")
            .is_err()
    );
}

#[test]
fn idle_timeouts_save_without_a_running_idle_daemon() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("stasis.rune");
    let original = include_str!("../../../packaging/stasis/stasis.rune");
    std::fs::write(&path, original).unwrap();
    let source = Snapshot::load(&path).unwrap();
    let mut times = IdleTimes::parse(original).unwrap();
    times.ac[1] = 120;
    // Stasis is optional: the file is saved for it to read when it starts.
    let saved = times.save_with(&source, false).unwrap();
    assert_eq!(IdleTimes::parse(&saved.text).unwrap(), times);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), saved.text);
}

fn output() -> Output {
    Output {
        name: "TEST-1".into(),
        make: "Canopa".into(),
        model: "Fixture".into(),
        serial: Some("one".into()),
        physical_size: Some((300, 200)),
        modes: vec![
            Mode {
                width: 1280,
                height: 800,
                refresh_rate: 60000,
                is_preferred: true,
            },
            Mode {
                width: 1024,
                height: 768,
                refresh_rate: 60000,
                is_preferred: false,
            },
        ],
        current_mode: Some(0),
        is_custom_mode: false,
        vrr_supported: false,
        vrr_enabled: false,
        logical: Some(LogicalOutput {
            x: 0,
            y: 0,
            width: 1280,
            height: 800,
            scale: 1.,
            transform: Transform::Normal,
        }),
        max_bpc: None,
        path: None,
    }
}
#[test]
fn login_screen_request_carries_the_applied_layout_and_the_helper_accepts_it() {
    let mut on = output();
    on.current_mode = Some(1);
    on.logical.as_mut().unwrap().scale = 1.25;
    on.logical.as_mut().unwrap().transform = Transform::_90;
    let mut off = output();
    off.name = "TEST-2".into();
    off.current_mode = None;
    off.logical = None;
    let outputs = HashMap::from([(on.name.clone(), on), (off.name.clone(), off)]);
    let request = canopa_settings::display::login_request(&outputs);
    assert_eq!(
        request,
        serde_json::json!({"outputs": [
            {"name": "TEST-1", "mode": {"width": 1024, "height": 768, "refresh": 60.0, "custom": false},
             "scale": 1.25, "transform": "90", "position": {"x": 0, "y": 0}},
            {"name": "TEST-2", "off": true},
        ]})
    );
    let text = canopa_greeter::displays::render(
        &canopa_greeter::displays::parse(request.to_string().as_bytes()).unwrap(),
    )
    .unwrap();
    assert!(text.contains("output \"TEST-1\" {\n    mode \"1024x768@60.000\"\n    scale 1.25\n"));
    assert!(text.contains("output \"TEST-2\" {\n    off\n}"));
}

#[test]
fn display_saves_preserve_unmanaged_output_options_and_disconnected_outputs() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("displays.kdl");
    std::fs::write(&path, "output \"TEST-1\" {\n // user option\n variable-refresh-rate\n scale 2\n}\noutput \"other\" { off; }\n").unwrap();
    let source = Snapshot::load(&path).unwrap();
    let output = output();
    let monitors = [Monitor::from_output(&output)];
    let outputs = HashMap::from([(output.name.clone(), output)]);
    let text = canopa_settings::display::text(&source, &monitors, &outputs).unwrap();
    assert!(text.contains("user option"));
    assert!(text.contains("variable-refresh-rate"));
    assert!(text.contains("\"other\""));
    let parsed = kdl::KdlDocument::parse_v1(&text).unwrap();
    let managed = parsed
        .nodes()
        .iter()
        .find(|node| node.get(0).and_then(|v| v.as_string()) == Some("TEST-1"))
        .unwrap();
    assert_eq!(
        managed
            .children()
            .unwrap()
            .get("scale")
            .unwrap()
            .get(0)
            .unwrap()
            .as_integer(),
        Some(1)
    );
}
#[test]
fn niris_own_scale_is_expected_from_the_display_size() {
    // Figures from Niri's own tests of its choice.
    for (size, (width, height), scale) in [
        (Some((286, 179)), (2560, 1600), 1.75),
        (Some((290, 180)), (3840, 2400), 2.5),
        (Some((509, 286)), (1920, 1080), 1.),
        (Some((598, 336)), (3840, 2160), 1.5),
        // Not enough room left at the ideal scale.
        (Some((65, 129)), (720, 1440), 1.5),
        (Some((0, 0)), (3840, 2160), 1.),
        (None, (3840, 2160), 1.),
    ] {
        let display = Output {
            physical_size: size,
            ..output()
        };
        let mode = Mode {
            width,
            height,
            refresh_rate: 60000,
            is_preferred: true,
        };
        assert_eq!(automatic_scale(&display, &mode), scale, "{size:?}");
    }
}

#[test]
fn automatic_scale_variable_refresh_and_the_main_display_are_kept_after_a_trial() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    std::fs::write(
        paths.displays(),
        "output \"TEST-1\" { scale 1; }\noutput \"away\" { focus-at-startup; }\n",
    )
    .unwrap();
    let peer = Peer::start(root.path());
    peer.output.lock().unwrap().vrr_supported = true;
    let trial = |answer: &[u8]| {
        let mut monitor = Monitor::read(&peer.output.lock().unwrap(), &Saved::load(&paths));
        monitor.automatic_scale = true;
        monitor.vrr = Some(Vrr::On);
        monitor.main = Some(true);
        let mut child = peer.start_guard(&paths);
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        serde_json::to_writer(
            &mut input,
            &TrialRequest {
                directory: paths.directory.clone(),
                monitors: vec![monitor],
            },
        )
        .unwrap();
        input.write_all(b"\n").unwrap();
        assert_eq!(reply(&mut output)["state"], "ready");
        assert!(peer.output.lock().unwrap().vrr_enabled);
        input.write_all(answer).unwrap();
        let answer = reply(&mut output)["state"].clone();
        wait(&mut child);
        answer
    };
    let source = std::fs::read_to_string(paths.displays()).unwrap();
    assert_eq!(trial(b"revert\n"), "reverted");
    assert!(!peer.output.lock().unwrap().vrr_enabled);
    assert_eq!(std::fs::read_to_string(paths.displays()).unwrap(), source);

    assert_eq!(trial(b"keep\n"), "kept");
    let monitor = Monitor::read(&peer.output.lock().unwrap(), &Saved::load(&paths));
    assert!(monitor.automatic_scale);
    assert_eq!((monitor.vrr, monitor.main), (Some(Vrr::On), Some(true)));
    // A display that is not connected keeps its place as a main display.
    let text = std::fs::read_to_string(paths.displays()).unwrap();
    assert_eq!(text.matches("focus-at-startup").count(), 2, "{text}");
}

struct Peer {
    path: std::path::PathBuf,
    output: Arc<Mutex<Output>>,
    fail_scale: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}
impl Peer {
    fn start(root: &std::path::Path) -> Self {
        let path = root.join("niri.sock");
        let listener = UnixListener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        let output = Arc::new(Mutex::new(output()));
        let current = output.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let fail_scale = Arc::new(AtomicBool::new(false));
        let fail = fail_scale.clone();
        let join = std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut line = String::new();
                if BufReader::new(stream.try_clone().unwrap())
                    .read_line(&mut line)
                    .is_err()
                {
                    continue;
                }
                let request: Request = serde_json::from_str(&line).unwrap();
                let reply: niri_ipc::Reply = match request {
                    Request::Outputs => Ok(Response::Outputs(HashMap::from([(
                        "TEST-1".into(),
                        current.lock().unwrap().clone(),
                    )]))),
                    Request::Output {
                        output: name,
                        action,
                    } => {
                        assert_eq!(name, "TEST-1");
                        let mut output = current.lock().unwrap();
                        let failed = matches!(action,OutputAction::Scale{scale:niri_ipc::ScaleToSet::Specific(value)} if value==1.5)
                            && fail.swap(false, Ordering::Relaxed);
                        if failed {
                            Err("fixture scale failure".into())
                        } else {
                            match action {
                                OutputAction::Off => {
                                    output.current_mode = None;
                                    output.logical = None;
                                }
                                OutputAction::On => {
                                    output.current_mode.get_or_insert(0);
                                    output.logical.get_or_insert(output::logical());
                                }
                                OutputAction::Mode {
                                    mode: niri_ipc::ModeToSet::Specific(mode),
                                }
                                | OutputAction::CustomMode { mode } => {
                                    output.current_mode = output.modes.iter().position(|m| {
                                        m.width == mode.width && m.height == mode.height
                                    });
                                }
                                OutputAction::Scale {
                                    scale: niri_ipc::ScaleToSet::Specific(value),
                                } => output.logical.as_mut().unwrap().scale = value,
                                OutputAction::Scale {
                                    scale: niri_ipc::ScaleToSet::Automatic,
                                } => {
                                    let mode = output.modes[output.current_mode.unwrap()];
                                    let scale = automatic_scale(&output, &mode);
                                    output.logical.as_mut().unwrap().scale = scale;
                                }
                                OutputAction::Vrr { vrr } => output.vrr_enabled = vrr.vrr,
                                OutputAction::Transform { transform } => {
                                    output.logical.as_mut().unwrap().transform = transform
                                }
                                OutputAction::Position {
                                    position: niri_ipc::PositionToSet::Specific(position),
                                } => {
                                    let logical = output.logical.as_mut().unwrap();
                                    logical.x = position.x;
                                    logical.y = position.y;
                                }
                                _ => {}
                            }
                            Ok(Response::OutputConfigChanged(
                                niri_ipc::OutputConfigChanged::Applied,
                            ))
                        }
                    }
                    Request::Action(_) => Ok(Response::Handled),
                    _ => Err("unexpected fixture request".into()),
                };
                serde_json::to_writer(&mut stream, &reply).unwrap();
                let _ = stream.write_all(b"\n");
            }
        });
        Self {
            path,
            output,
            fail_scale,
            stop,
            join: Some(join),
        }
    }
    fn start_guard(&self, paths: &Paths) -> std::process::Child {
        self.start_guard_with(paths, &[])
    }
    fn start_guard_with(&self, paths: &Paths, args: &[&str]) -> std::process::Child {
        Command::new(assert_cmd::cargo::cargo_bin!("canopa-settings"))
            .arg("display-guard")
            .args(args)
            // Messages the test may read stay English on any machine.
            .env("CANOPA_LANGUAGE", "en")
            .env("NIRI_SOCKET", &self.path)
            .env("NIRI_CONFIG", paths.niri())
            .env("XDG_RUNTIME_DIR", self.path.parent().unwrap())
            // This peer models IPC, not Niri's parser. Native parser checks
            // above and the real desktop fixture validate the actual syntax.
            .env("CANOPA_NIRI_BIN", "/usr/bin/true")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }
    fn send_request(&self, paths: &Paths, input: &mut std::process::ChildStdin) {
        let mut monitor = Monitor::from_output(&self.output.lock().unwrap());
        monitor.scale = 1.5;
        monitor.mode = Some(1);
        monitor.x = 120;
        serde_json::to_writer(
            &mut *input,
            &TrialRequest {
                directory: paths.directory.clone(),
                monitors: vec![monitor],
            },
        )
        .unwrap();
        input.write_all(b"\n").unwrap();
        input.flush().unwrap();
    }
    fn trial(
        &self,
        paths: &Paths,
    ) -> (
        std::process::Child,
        std::process::ChildStdin,
        BufReader<std::process::ChildStdout>,
    ) {
        let mut child = self.start_guard(paths);
        let mut input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        self.send_request(paths, &mut input);
        (child, input, output)
    }
}
#[test]
fn gui_disappearing_before_readiness_rolls_back_without_a_broken_pipe_panic() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    let peer = Peer::start(root.path());
    let before = serde_json::to_value(&*peer.output.lock().unwrap()).unwrap();
    let source = std::fs::read(paths.displays()).unwrap();
    let mut child = peer.start_guard(&paths);
    let mut input = child.stdin.take().unwrap();
    // Close the reader before sending any request: readiness cannot race this.
    drop(child.stdout.take().unwrap());
    peer.send_request(&paths, &mut input);
    drop(input);
    wait(&mut child);
    assert_eq!(
        serde_json::to_value(&*peer.output.lock().unwrap()).unwrap(),
        before
    );
    assert_eq!(std::fs::read(paths.displays()).unwrap(), source);
    assert_eq!(child.wait().unwrap().code(), Some(1));
}
mod output {
    pub fn logical() -> niri_ipc::LogicalOutput {
        super::output().logical.unwrap()
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.join.take().unwrap().join().unwrap();
    }
}
fn reply(reader: &mut BufReader<std::process::ChildStdout>) -> serde_json::Value {
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}
fn wait(child: &mut std::process::Child) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "display helper stuck");
        std::thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn gui_disconnect_restores_runtime_and_never_saves_the_trial() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    let peer = Peer::start(root.path());
    let original = std::fs::read(paths.displays()).unwrap();
    let (mut child, input, mut output) = peer.trial(&paths);
    let ready = reply(&mut output);
    assert_eq!(ready["state"], "ready", "{ready}");
    assert_eq!(peer.output.lock().unwrap().logical.unwrap().scale, 1.5);
    drop(input);
    assert_eq!(reply(&mut output)["state"], "reverted");
    wait(&mut child);
    assert_eq!(peer.output.lock().unwrap().logical.unwrap().scale, 1.);
    assert_eq!(peer.output.lock().unwrap().current_mode, Some(0));
    assert_eq!(std::fs::read(paths.displays()).unwrap(), original);
}
#[test]
fn explicit_keep_validates_and_persists_but_concurrent_trials_are_refused() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    let peer = Peer::start(root.path());
    let (mut first, mut input, mut output) = peer.trial(&paths);
    let ready = reply(&mut output);
    assert_eq!(ready["state"], "ready", "{ready}");
    let (mut second, other, mut rejected) = peer.trial(&paths);
    assert_eq!(reply(&mut rejected)["state"], "error");
    drop(other);
    wait(&mut second);
    input.write_all(b"keep\n").unwrap();
    assert_eq!(reply(&mut output)["state"], "kept");
    wait(&mut first);
    let text = std::fs::read_to_string(paths.displays()).unwrap();
    assert!(text.contains("scale 1.5"));
    assert!(text.contains("1024x768@60.000"));
    kdl::KdlDocument::parse_v1(&text).unwrap();
}
#[test]
fn partial_apply_failure_restores_earlier_changes() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    let peer = Peer::start(root.path());
    peer.fail_scale.store(true, Ordering::Relaxed);
    let (mut child, input, mut output) = peer.trial(&paths);
    assert_eq!(reply(&mut output)["state"], "error");
    drop(input);
    wait(&mut child);
    assert_eq!(peer.output.lock().unwrap().current_mode, Some(0));
    assert_eq!(peer.output.lock().unwrap().logical.unwrap().scale, 1.);
}
#[test]
fn external_display_changes_during_a_trial_are_preserved() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    let peer = Peer::start(root.path());
    let (mut child, input, mut output) = peer.trial(&paths);
    assert_eq!(reply(&mut output)["state"], "ready");
    peer.output.lock().unwrap().logical.as_mut().unwrap().scale = 2.;
    drop(input);
    let result = reply(&mut output);
    assert_eq!(result["state"], "error");
    wait(&mut child);
    assert!(result["message"].as_str().unwrap().contains("preserved"));
    assert_eq!(peer.output.lock().unwrap().logical.unwrap().scale, 2.);
    assert!(
        !std::fs::read_to_string(paths.displays())
            .unwrap()
            .contains("scale 1.5")
    );
}
#[test]
fn timeout_reverts_without_a_gui_decision_and_compositor_identity_is_bound() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    let peer = Peer::start(root.path());
    let (mut child, _input, mut output) = peer.trial(&paths);
    let ready = reply(&mut output);
    assert_eq!(ready["state"], "ready", "{ready}");
    assert_eq!(reply(&mut output)["state"], "reverted");
    wait(&mut child);
    assert_eq!(peer.output.lock().unwrap().logical.unwrap().scale, 1.);
    let client = Client::connect(peer.path.clone()).unwrap();
    std::fs::remove_file(&peer.path).unwrap();
    let _other = UnixListener::bind(&peer.path).unwrap();
    assert!(
        client
            .outputs()
            .unwrap_err()
            .to_string()
            .contains("restarted")
    );
}

#[test]
fn display_profiles_round_trip_without_connector_lock_in_or_overwriting_edits() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    std::fs::write(paths.profiles(), "// retained comment\nstartup #false\n").unwrap();
    let book = Book::load(&paths).unwrap();
    let mut original = output();
    let mut layout = Monitor::from_output(&original);
    layout.mode = Some(1);
    layout.scale = 1.5;
    layout.transform = Transform::_90;
    layout.x = -128;
    let saved = book
        .save_layout(
            "Docked",
            &[layout],
            &HashMap::from([(original.name.clone(), original.clone())]),
        )
        .unwrap();
    assert!(saved.source.text.contains("retained comment"));
    assert!(!saved.startup);
    assert!(book.set_switching(Switching::Manual).is_err());

    original.name = "DP-6".into();
    let connected = HashMap::from([(original.name.clone(), original)]);
    let resolved = saved.get("Docked").unwrap().resolve(&connected).unwrap();
    assert_eq!(resolved[0].name, "DP-6");
    assert_eq!(resolved[0].mode, Some(1));
    assert_eq!(resolved[0].scale, 1.5);
    assert_eq!(resolved[0].transform, Transform::_90);
    assert_eq!(resolved[0].x, -128);
    assert!(saved.save_layout("Docked", &resolved, &connected).is_err());
    let configured = saved.set_switching(Switching::Automatic).unwrap();
    assert_eq!(configured.switching, Switching::Automatic);
    assert!(configured.source.text.contains("retained comment"));
    assert!(configured.remove("Docked").unwrap().profiles.is_empty());
}

#[test]
fn identical_monitors_are_saved_by_connector_so_niri_renaming_them_keeps_the_layout() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    // niri names whichever twin connects first and unnames the other.
    let connect = |named: &str, unnamed: &str| {
        let mut first = output();
        first.name = named.into();
        let mut second = output();
        second.name = unnamed.into();
        second.make = "Unknown".into();
        second.model = "Unknown".into();
        second.serial = None;
        HashMap::from([(first.name.clone(), first), (second.name.clone(), second)])
    };
    let before = connect("DP-1", "HDMI-A-1");
    let layout = ["DP-1", "HDMI-A-1"].map(|name| {
        let mut monitor = Monitor::from_output(&before[name]);
        monitor.x = if name == "DP-1" { 1280 } else { 0 };
        monitor
    });
    let saved = Book::load(&paths)
        .unwrap()
        .save_layout("Desk", &layout, &before)
        .unwrap();
    assert!(
        !saved.source.text.contains("make="),
        "{}",
        saved.source.text
    );

    let after = connect("HDMI-A-1", "DP-1");
    let resolved = saved.get("Desk").unwrap().resolve(&after).unwrap();
    let x = |name: &str| resolved.iter().find(|m| m.name == name).unwrap().x;
    assert_eq!((x("DP-1"), x("HDMI-A-1")), (1280, 0));
}

#[test]
fn identical_monitors_behind_a_dock_are_saved_by_its_ports() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    // The dock's connectors are named in the order the monitors appear, and niri
    // names the first of them.
    let connect = |first_port: &str, second_port: &str| {
        let mut first = output();
        first.name = "DP-5".into();
        first.path = Some(first_port.into());
        let mut second = output();
        second.name = "DP-6".into();
        second.path = Some(second_port.into());
        second.make = "Unknown".into();
        second.model = "Unknown".into();
        second.serial = None;
        HashMap::from([(first.name.clone(), first), (second.name.clone(), second)])
    };
    let before = connect("mst:95-1", "mst:95-2");
    let layout = ["DP-5", "DP-6"].map(|name| {
        let mut monitor = Monitor::from_output(&before[name]);
        monitor.x = if name == "DP-5" { 1280 } else { 0 };
        monitor
    });
    let saved = Book::load(&paths)
        .unwrap()
        .save_layout("Dock", &layout, &before)
        .unwrap();
    let text = &saved.source.text;
    assert!(text.contains(r#"path="mst:95-1""#), "{text}");
    assert!(text.contains(r#"path="mst:95-2""#), "{text}");
    for key in ["connector=", "make=", "model=", "serial="] {
        assert!(!text.contains(key), "{text}");
    }

    // The names swap after the monitors slept; each layout stays with its port.
    let after = connect("mst:95-2", "mst:95-1");
    let resolved = saved.get("Dock").unwrap().resolve(&after).unwrap();
    let x = |name: &str| resolved.iter().find(|m| m.name == name).unwrap().x;
    assert_eq!((x("DP-5"), x("DP-6")), (0, 1280));

    // Another dock is not this one.
    let elsewhere = connect("mst:102-1", "mst:102-2");
    assert!(saved.get("Dock").unwrap().resolve(&elsewhere).is_err());
}

#[test]
fn matching_requires_a_complete_unique_assignment_and_respects_hotplug_priority() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    let mut left = output();
    left.name = "DP-1".into();
    let mut right = left.clone();
    right.name = "DP-2".into();
    let connected = HashMap::from([(left.name.clone(), left), (right.name.clone(), right)]);
    std::fs::write(
        paths.profiles(),
        r#"
profile "General" {
    output path="*"
    output connector="DP-2" enabled=#false
}
profile "Priority" priority=5 {
    output connector="DP-1"
    output connector="DP-2"
}
profile "Manual" priority=10 hotplug=#false {
    output connector="DP-1"
    output connector="DP-2"
}
profile "Ambiguous" {
    output connector="*"
    output connector="*"
}
"#,
    )
    .unwrap();
    let book = Book::load(&paths).unwrap();
    assert_eq!(
        book.matching(&connected).unwrap().unwrap().0.name,
        "Priority"
    );
    let general = book.get("General").unwrap().resolve(&connected).unwrap();
    assert_eq!(general[0].name, "DP-1");
    assert!(!general[1].enabled);
    assert!(
        book.get("Ambiguous")
            .unwrap()
            .resolve(&connected)
            .unwrap_err()
            .to_string()
            .contains("ambiguous")
    );
    let single = HashMap::from([("DP-1".into(), connected["DP-1"].clone())]);
    assert!(book.matching(&single).unwrap().is_none());

    let tied = book
        .source
        .text
        .replace("priority=10 hotplug=#false", "priority=5");
    std::fs::write(paths.profiles(), tied).unwrap();
    assert!(Book::load(&paths).unwrap().matching(&connected).is_err());
}

#[test]
fn profile_guard_keeps_live_layouts_separate_and_rolls_back_stale_automatic_changes() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    let peer = Peer::start(root.path());
    let baseline = std::fs::read(paths.displays()).unwrap();
    let profile = "profile \"Desk\" { output connector=\"TEST-1\" scale=1.5; }\n";
    std::fs::write(paths.profiles(), profile).unwrap();

    let start = |args: &[&str]| {
        let outputs = Client::connect(peer.path.clone())
            .unwrap()
            .outputs()
            .unwrap();
        let book = Book::load(&paths).unwrap();
        let monitors = book.get("Desk").unwrap().resolve(&outputs).unwrap();
        let mut child = peer.start_guard_with(&paths, args);
        let mut input = child.stdin.take().unwrap();
        let reader = BufReader::new(child.stdout.take().unwrap());
        serde_json::to_writer(
            &mut input,
            &TrialRequest {
                directory: paths.directory.clone(),
                monitors,
            },
        )
        .unwrap();
        input.write_all(b"\n").unwrap();
        (child, input, reader)
    };
    let (mut child, _, mut reader) = start(&["--profile=Desk", "--automatic"]);
    let error = reply(&mut reader);
    assert_eq!(error["state"], "error");
    assert!(error["message"].as_str().unwrap().contains("disabled"));
    wait(&mut child);

    let (mut child, mut input, mut reader) = start(&["--profile=Desk"]);
    assert_eq!(reply(&mut reader)["state"], "ready");
    input.write_all(b"keep\n").unwrap();
    assert_eq!(reply(&mut reader)["state"], "kept");
    wait(&mut child);
    assert_eq!(peer.output.lock().unwrap().logical.unwrap().scale, 1.5);
    assert_eq!(std::fs::read(paths.displays()).unwrap(), baseline);

    let modified = profile.replace("1.5", "1.25");
    std::fs::write(
        paths.profiles(),
        format!("switching \"automatic\"\n{modified}"),
    )
    .unwrap();
    let (mut child, mut input, mut reader) = start(&["--profile=Desk", "--automatic"]);
    assert_eq!(reply(&mut reader)["state"], "ready");
    std::fs::write(paths.profiles(), &modified).unwrap();
    input.write_all(b"keep\n").unwrap();
    assert_eq!(reply(&mut reader)["state"], "error");
    wait(&mut child);
    assert_eq!(peer.output.lock().unwrap().logical.unwrap().scale, 1.5);
    assert_eq!(std::fs::read(paths.displays()).unwrap(), baseline);
}

#[test]
fn titlebar_style_is_generated_and_included_before_custom_options() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    // Sessions initialized before the generated include existed lack its line.
    let niri = std::fs::read_to_string(paths.niri())
        .unwrap()
        .replace("include \"niri-appearance.kdl\"\n", "");
    std::fs::write(paths.niri(), &niri).unwrap();
    std::fs::write(
        paths.common(),
        "schema-version 1\nappearance {\n    color-scheme \"light\"\n}\n",
    )
    .unwrap();

    let appearance = canopa_settings::titlebar::appearance(&paths).unwrap();
    let accept = |_: &std::path::Path| Ok(());
    assert!(canopa_settings::titlebar::refresh(&paths, &appearance, accept).unwrap());
    let generated = std::fs::read_to_string(paths.titlebar_appearance()).unwrap();
    assert!(
        generated.contains("active-color \"#d0dfd5\""),
        "{generated}"
    );
    let niri = std::fs::read_to_string(paths.niri()).unwrap();
    assert!(niri.contains("include \"niri-appearance.kdl\"\ninclude \"niri-custom.kdl\"\n"));
    assert!(!canopa_settings::titlebar::refresh(&paths, &appearance, accept).unwrap());
}

#[test]
#[ignore = "requires the Canopa Niri parser; the desktop workflow runs this check"]
fn generated_titlebar_style_validates_with_niri() {
    let root = tempfile::tempdir().unwrap();
    let paths = paths(root.path());
    let appearance = canopa_settings::titlebar::appearance(&paths).unwrap();
    canopa_settings::titlebar::refresh(&paths, &appearance, canopa_settings::niri::validate)
        .unwrap();
    canopa_settings::niri::validate(&paths.niri()).unwrap();
}
