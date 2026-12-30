//! Render representative login-screen states to PNG files for design review.
//!
//! `cargo run -p canopa-greeter --example greeter-gallery -- OUTPUT_DIR [light|large]`
//! Uses a fixed sample configuration with two accounts, one desktop, power
//! actions and a switchable keyboard layout. Starts no compositor, greetd or
//! account lookup.
use canopa_config::Request;
use canopa_greeter::{
    accounts::Account,
    config::Config,
    controller::{Choice, Controller},
    power::Capabilities,
    protocol::{Event, Kind},
};
use std::path::PathBuf;

const CONFIG: &str = r#"schema-version 1
appearance { APPEARANCE; }
greeter {
    discover-users #false
    discover-sessions #false
    session "canopa" {
        label "Canopa"
        command "/bin/true"
    }
    session "recovery" {
        label "Recovery session"
        command "/bin/true"
    }
    view {
        widgets "avatar" "keyboard" "battery"
        auth-timeout 120
        dim 65
        layout {
            margin 42
            gap 18
            center "clock" "date" "avatar" "authentication" "keyboard"
            bottom-center "battery" flow="row"
        }
    }
}
"#;

fn main() -> anyhow::Result<()> {
    canopa_i18n::init();
    let mut args = std::env::args_os().skip(1);
    let output = PathBuf::from(args.next().expect("output directory"));
    // Light colours, the largest text, or a larger or upright display.
    let mode = args.next().and_then(|a| a.into_string().ok());
    let (width, height) = match mode.as_deref() {
        Some("hd") => (1920, 1080),
        Some("portrait") => (1080, 1920),
        _ => (1280, 800),
    };
    let appearance = match mode.as_deref() {
        Some("light") => "color-scheme \"light\"",
        Some("large") => "text-scale 150",
        _ => "color-scheme \"dark\"",
    };
    std::fs::create_dir_all(&output)?;
    let source = output.join(".greeter.kdl");
    std::fs::write(&source, CONFIG.replace("APPEARANCE", appearance))?;
    let (mut config, _) = Config::load(&Request::common(source.clone()))?;
    // Desktop entries carry a comment; the sample sessions get theirs here.
    config.sessions[0].comment = Some("Shell, Files and Settings".into());
    config.sessions[1].comment = Some("A minimal desktop for troubleshooting".into());
    std::fs::remove_file(&source)?;
    let account = |username: &str, name: &str, uid| Account {
        username: username.into(),
        display_name: name.into(),
        uid: Some(uid),
        icon_file: None,
    };
    let fresh = || -> anyhow::Result<Controller> {
        let mut c = Controller::new(&config)?;
        c.power_capabilities = Capabilities {
            suspend: true,
            shutdown: true,
            restart: true,
            sessions: true,
        };
        c.apply_accounts(
            &config,
            vec![
                account("alex", "Alex Morgan", 1000),
                account("sam", "Sam Rivera", 1001),
                account("jordan", "Jordan Lee", 1002),
            ],
        );
        c.ui.layout = "English (US)".into();
        c.ui.can_select_layout = true;
        c.ui.set_avatar_initials(Some("AM".into()));
        c.ui.battery = Some(canopa_widgets::battery::BatteryState {
            percentage: 82.,
            power_state: Default::default(),
            present: true,
            ..Default::default()
        });
        c.refresh(&config);
        Ok(c)
    };
    let save = |c: &Controller, name: &str| -> anyhow::Result<()> {
        c.ui.render(&config.view, "gallery", width, height)?
            .save_with_format(output.join(format!("{name}.png")), image::ImageFormat::Png)?;
        Ok(())
    };
    let c = fresh()?;
    save(&c, "greeter")?;
    // Before anyone is known.
    let mut looking = config.clone();
    looking.discover_users = true;
    let known = fresh()?;
    let mut c = Controller::new(&looking)?;
    c.power_capabilities = known.power_capabilities;
    c.ui.layout = known.ui.layout.clone();
    c.ui.can_select_layout = true;
    c.ui.battery = known.ui.battery.clone();
    c.refresh(&looking);
    save(&c, "greeter-looking")?;
    let mut c = fresh()?;
    c.enter_username();
    c.input("jor");
    c.refresh(&config);
    save(&c, "greeter-username")?;

    let mut c = fresh()?;
    let generation = match c.submit() {
        Some(canopa_greeter::protocol::Command::Begin { generation, .. }) => generation,
        _ => anyhow::bail!("sample sign-in did not begin"),
    };
    let prompt = |c: &mut Controller| {
        c.event(
            Event {
                generation: c.generation,
                kind: Kind::Prompt {
                    text: "Password:".into(),
                    echo: false,
                },
            },
            &config,
        );
    };
    prompt(&mut c);
    c.refresh(&config);
    save(&c, "greeter-password")?;
    c.input("correct horse");
    c.refresh(&config);
    save(&c, "greeter-typing")?;
    // Submitting waits for the authentication service, which rejects the
    // password and asks again.
    c.submit();
    c.refresh(&config);
    save(&c, "greeter-verifying")?;
    // One that takes long can be cancelled.
    c.ui.follow_check();
    std::thread::sleep(std::time::Duration::from_secs(3));
    c.refresh(&config);
    save(&c, "greeter-verifying-slow")?;
    // greetd reports the rejection; the field stays for the next attempt.
    c.event(
        Event {
            generation,
            kind: Kind::Refused,
        },
        &config,
    );
    c.refresh(&config);
    save(&c, "greeter-error")?;
    c.ui.caps = true;
    c.input("correct h");
    c.refresh(&config);
    save(&c, "greeter-caps")?;

    // A one-time code after the password, with the keyboard on the submit button.
    let mut c = fresh()?;
    let generation = match c.submit() {
        Some(canopa_greeter::protocol::Command::Begin { generation, .. }) => generation,
        _ => anyhow::bail!("sample sign-in did not begin"),
    };
    prompt(&mut c);
    c.input("correct horse");
    c.submit();
    c.event(
        Event {
            generation,
            kind: Kind::Prompt {
                text: "Verification code:".into(),
                echo: false,
            },
        },
        &config,
    );
    c.input("417 0");
    c.ui.set_focus(Some(3));
    c.refresh(&config);
    save(&c, "greeter-code")?;

    let mut c = fresh()?;
    let more = [
        "Alex Morgan",
        "Robin Diaz",
        "Noor Haddad",
        "Kim Park",
        "Lee Wong",
        "Ana Silva",
        "Max Berg",
    ]
    .iter()
    .enumerate()
    .map(|(index, name)| {
        let login = name.split(' ').next().unwrap_or(name).to_lowercase();
        account(&login, name, 1000 + index as u64)
    })
    .collect();
    c.apply_accounts(&config, more);
    c.refresh(&config);
    save(&c, "greeter-many")?;
    // Each choice further down stays in view.
    c.open_chooser(Choice::Account);
    c.refresh(&config);
    save(&c, "greeter-many-accounts")?;
    c.find_choice("n");
    c.refresh(&config);
    save(&c, "greeter-many-accounts-found")?;

    let mut c = fresh()?;
    c.open_chooser(Choice::Account);
    c.refresh(&config);
    save(&c, "greeter-accounts")?;
    let mut c = fresh()?;
    c.open_chooser(Choice::Desktop);
    c.refresh(&config);
    save(&c, "greeter-desktops")?;
    let mut c = fresh()?;
    c.power_action(20);
    c.refresh(&config);
    save(&c, "greeter-power")?;
    // Choosing an action asks once more, with Back focused.
    c.power_action(21);
    c.refresh(&config);
    save(&c, "greeter-power-confirm")?;

    // Motion, as frame sequences at 30 frames per second.
    let background = canopa_session_ui::view::SessionView::prepare_background(
        &config.view,
        "gallery",
        960,
        600,
    )?;
    let record = |name: &str,
                  c: &mut Controller,
                  frames: usize,
                  script: &mut dyn FnMut(usize, &mut Controller)|
     -> anyhow::Result<()> {
        let directory = output.join(format!("frames-{name}"));
        std::fs::create_dir_all(&directory)?;
        let start = std::time::Instant::now();
        c.ui.motion().set_clock(Some(start));
        c.ui.motion().enable();
        for frame in 0..frames {
            script(frame, c);
            c.refresh(&config);
            c.ui.motion().set_clock(Some(
                start + std::time::Duration::from_micros(frame as u64 * 33_333),
            ));
            c.ui.render_on_output(&config.view, "gallery", background.clone())?
                .0
                .save(directory.join(format!("{frame:04}.png")))?;
        }
        Ok(())
    };
    record("greeter-appear", &mut fresh()?, 24, &mut |_, _| {})?;
    record(
        "greeter-choose-account",
        &mut fresh()?,
        48,
        &mut |frame, c| {
            if frame == 18 {
                c.sign_in_as(1);
            }
            if frame == 22 {
                let generation = c.generation;
                let kind = Kind::Prompt {
                    text: "Password:".into(),
                    echo: false,
                };
                c.event(Event { generation, kind }, &config);
            }
        },
    )?;
    record("greeter-power-menu", &mut fresh()?, 48, &mut |frame, c| {
        if frame == 18 {
            c.power_action(20);
        }
    })?;
    let mut c = fresh()?;
    let generation = match c.submit() {
        Some(canopa_greeter::protocol::Command::Begin { generation, .. }) => generation,
        _ => anyhow::bail!("sample sign-in did not begin"),
    };
    record("greeter-failure", &mut c, 72, &mut |frame, c| {
        let event = |kind| Event { generation, kind };
        if frame == 0 {
            c.event(
                event(Kind::Prompt {
                    text: "Password:".into(),
                    echo: false,
                }),
                &config,
            );
        }
        if (2..20).contains(&frame) && frame % 2 == 0 {
            c.input("x");
        }
        if frame == 22 {
            c.submit();
        }
        if frame == 48 {
            c.event(event(Kind::Refused), &config);
        }
    })?;
    Ok(())
}
