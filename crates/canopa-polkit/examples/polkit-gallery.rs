//! Render representative authorization-dialog states to PNG files for design review.
//!
//! `cargo run -p canopa-polkit --example polkit-gallery -- OUTPUT_DIR [light|large]`
//! Registers no agent and contacts no authority.
use canopa_config::Request;
use canopa_polkit::{
    controller::{Controller, Subject},
    native::Event,
};
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    canopa_i18n::init();
    let mut args = std::env::args_os().skip(1);
    let output = PathBuf::from(args.next().expect("output directory"));
    // Light colours, or the largest text.
    let appearance = match args.next().and_then(|a| a.into_string().ok()).as_deref() {
        Some("light") => Some("color-scheme \"light\""),
        Some("large") => Some("text-scale 150"),
        _ => None,
    };
    std::fs::create_dir_all(&output)?;
    let request = if let Some(appearance) = appearance {
        let source = output.join(".polkit.kdl");
        std::fs::write(
            &source,
            format!("schema-version 1\nappearance {{ {appearance}; }}\n"),
        )?;
        Request::common(source)
    } else {
        Request::Defaults
    };
    let (settings, _) = canopa_polkit::config::load(&request)?;
    let save = |c: &Controller, name: &str| -> anyhow::Result<()> {
        let (width, height) = c.ui.dialog_size(&settings, Some(760));
        c.ui.render_dialog(&settings, width, height, 1.)?
            .0
            .save_with_format(output.join(format!("{name}.png")), image::ImageFormat::Png)?;
        Ok(())
    };
    let c = Controller::preview(&settings)?;
    save(&c, "polkit")?;
    let mut c = Controller::preview(&settings)?;
    c.input("hunter2");
    save(&c, "polkit-typing")?;
    let mut c = Controller::preview(&settings)?;
    c.input("hunter2");
    c.submit();
    c.event(Event::Failed { generation: 1 });
    c.refresh();
    save(&c, "polkit-failed")?;
    let mut c = Controller::preview(&settings)?;
    c.details();
    save(&c, "polkit-details")?;
    // A request too long for a heading.
    let mut c = Controller::preview(&settings)?;
    c.event(Event::Begin {
        generation: 2,
        action: "org.freedesktop.systemd1.manage-units".into(),
        message: "Authentication is required to restart “canopa-network-diagnostics.service”, \
                  which other services depend on and which interrupts every open connection."
            .into(),
        subject_pid: Some(2481),
        uids: vec![unsafe { libc::getuid() }],
        selected: 0,
    });
    c.event(Event::Prompt {
        generation: 2,
        serial: 1,
        text: "Password: ".into(),
        echo: false,
    });
    let uid = unsafe { libc::getuid() };
    let alex = || canopa_polkit::identity::Identity {
        uid,
        username: "alex".into(),
        name: "Alex Morgan".into(),
        rgba: None,
    };
    c.identity(uid, Some(alex()));
    c.subject(2, Subject::preview());
    save(&c, "polkit-long")?;
    c.details();
    save(&c, "polkit-long-details")?;
    // A request that names no process, with several keyboard layouts.
    let mut c = Controller::preview(&settings)?;
    c.event(Event::Begin {
        generation: 2,
        action: "org.freedesktop.timedate1.set-timezone".into(),
        message: "Authentication is required to set the system timezone.".into(),
        subject_pid: None,
        uids: vec![uid],
        selected: 0,
    });
    c.event(Event::Prompt {
        generation: 2,
        serial: 1,
        text: "Password: ".into(),
        echo: false,
    });
    c.identity(uid, Some(alex()));
    c.ui.layout = "English (US)".into();
    c.ui.can_select_layout = true;
    save(&c, "polkit-unknown-program-and-layouts")?;
    // Several administrators, and another program's request.
    let mut c = Controller::preview(&settings)?;
    c.event(Event::Begin {
        generation: 2,
        action: "org.freedesktop.packagekit.package-install".into(),
        message: "Authentication is required to install software".into(),
        subject_pid: Some(2481),
        uids: vec![unsafe { libc::getuid() }, 0],
        selected: 0,
    });
    c.event(Event::Prompt {
        generation: 2,
        serial: 1,
        text: "Password: ".into(),
        echo: false,
    });
    for (uid, username, name) in [
        (unsafe { libc::getuid() }, "alex", "Alex Morgan"),
        (0, "root", ""),
    ] {
        let identity = canopa_polkit::identity::Identity {
            uid,
            username: username.into(),
            name: name.into(),
            rgba: None,
        };
        c.identity(uid, Some(identity));
    }
    c.subject(2, Subject::preview());
    save(&c, "polkit-accounts")?;
    // Motion, as frame sequences at 30 frames per second.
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
            c.ui.motion().set_clock(Some(
                start + std::time::Duration::from_micros(frame as u64 * 33_333),
            ));
            let (width, height) = c.ui.dialog_size(&settings, Some(760));
            c.ui.render_dialog(&settings, width, height, 1.)?
                .0
                .save(directory.join(format!("{frame:04}.png")))?;
        }
        Ok(())
    };
    let mut c = Controller::preview(&settings)?;
    record("polkit-failure", &mut c, 72, &mut |frame, c| {
        if (2..20).contains(&frame) && frame % 2 == 0 {
            c.input("x");
        }
        if frame == 22 {
            c.submit();
        }
        if frame == 46 {
            let generation = c.generation;
            c.event(Event::Failed { generation });
        }
    })?;
    if appearance.is_some() {
        std::fs::remove_file(output.join(".polkit.kdl"))?;
    }
    Ok(())
}
