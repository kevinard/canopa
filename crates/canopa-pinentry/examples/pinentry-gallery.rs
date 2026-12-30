//! Render representative PIN/passphrase dialog states to PNG files for design review.
//!
//! `cargo run -p canopa-pinentry --example pinentry-gallery -- OUTPUT_DIR [light|large]`
//! Talks to no agent.
use canopa_config::Request;
use canopa_pinentry::{
    controller::{Controller, GENERATE},
    protocol::{Kind, Request as Pin},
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
        let source = output.join(".pinentry.kdl");
        std::fs::write(
            &source,
            format!("schema-version 1\nappearance {{ {appearance}; }}\n"),
        )?;
        Request::common(source)
    } else {
        Request::Defaults
    };
    let (settings, _) = canopa_pinentry::config::load(&request)?;
    let save = |c: &Controller, name: &str| -> anyhow::Result<()> {
        let (width, height) = c.ui.dialog_size(&settings, Some(760));
        c.ui.render_dialog(&settings, width, height, 1.)?
            .0
            .save_with_format(output.join(format!("{name}.png")), image::ImageFormat::Png)?;
        Ok(())
    };
    let unlock = Pin::sample;
    save(&Controller::new(&settings, unlock())?, "pinentry")?;
    let mut c = Controller::new(&settings, unlock())?;
    c.input("correct horse battery");
    save(&c, "pinentry-typing")?;
    save(
        &Controller::new(
            &settings,
            Pin {
                error: "Bad Passphrase (try 2 of 3)".into(),
                ..unlock()
            },
        )?,
        "pinentry-error",
    )?;
    save(
        &Controller::new(
            &settings,
            Pin {
                prompt: "PIN".into(),
                description:
                    "Please unlock the card\n\nNumber: 0006 1234 5678\nHolder: Alex Morgan".into(),
                ok: "OK".into(),
                error: "Bad PIN (try 3 of 3)".into(),
                ..Default::default()
            },
        )?,
        "pinentry-pin",
    )?;
    save(
        &Controller::new(
            &settings,
            Pin {
                kind: Kind::Pin,
                description: "Please enter the passphrase to protect your new key".into(),
                repeat: Some("Repeat:".into()),
                // GnuPG asks for a quality bar for new passphrases.
                quality: Some("Quality:".into()),
                ok: "OK".into(),
                ..Default::default()
            },
        )?,
        "pinentry-new",
    )?;
    let mut c = Controller::new(
        &settings,
        Pin {
            kind: Kind::Pin,
            description: "Please enter the passphrase to protect your new key".into(),
            repeat: Some("Repeat:".into()),
            quality: Some("Quality:".into()),
            ok: "OK".into(),
            ..Default::default()
        },
    )?;
    c.input("correct horse battery");
    c.quality_query();
    c.inquiry_result(
        c.revision(),
        canopa_pinentry::agent::Answer::Quality(Some(72)),
    );
    c.refresh();
    save(&c, "pinentry-strength")?;
    // A passphrase for something other than a key, with several keyboard layouts.
    let mut c = Controller::new(
        &settings,
        Pin {
            description: "Choose a passphrase for the backup of “Documents”.".into(),
            repeat: Some("Repeat:".into()),
            ok: "OK".into(),
            ..Default::default()
        },
    )?;
    c.ui.layout = "English (US)".into();
    c.ui.can_select_layout = true;
    save(&c, "pinentry-new-other-and-layouts")?;
    // Motion: strength feedback while a new passphrase is typed (30 fps frames).
    let mut c = Controller::new(
        &settings,
        Pin {
            kind: Kind::Pin,
            description: "Please enter the passphrase to protect your new key".into(),
            repeat: Some("Repeat:".into()),
            quality: Some("Quality:".into()),
            ..Default::default()
        },
    )?;
    let directory = output.join("frames-pinentry-strength");
    std::fs::create_dir_all(&directory)?;
    let start = std::time::Instant::now();
    c.ui.motion().enable();
    let phrase = "correct horse battery staple";
    for frame in 0..66usize {
        // The empty dialog first, with its meter already in place.
        let step = frame.wrapping_sub(6);
        if frame >= 6 && step % 2 == 0 && step / 2 < phrase.len() {
            c.input(&phrase[step / 2..step / 2 + 1]);
            c.quality_query();
            let typed = (step / 2 + 1) as i16;
            c.inquiry_result(
                c.revision(),
                canopa_pinentry::agent::Answer::Quality(Some((typed * 4).min(100))),
            );
            c.refresh();
        }
        c.ui.motion().set_clock(Some(
            start + std::time::Duration::from_micros(frame as u64 * 33_333),
        ));
        let (width, height) = c.ui.dialog_size(&settings, Some(760));
        c.ui.render_dialog(&settings, width, height, 1.)?
            .0
            .save(directory.join(format!("{frame:04}.png")))?;
    }
    save(
        &Controller::new(
            &settings,
            Pin {
                kind: Kind::Confirm,
                // GnuPG's text for `gpg --delete-secret-keys`.
                description: "Do you really want to permanently delete the OpenPGP secret key:\n\"Alex Morgan <alex@example.org>\"\n255-bit EDDSA key, ID C6C41BA52B00921E,\ncreated 2024-03-02.\n?".into(),
                ok: "Delete key".into(),
                ..Default::default()
            },
        )?,
        "pinentry-confirm",
    )?;
    // What Canopa has no words of its own for is said as GnuPG says it.
    save(
        &Controller::new(
            &settings,
            Pin {
                kind: Kind::Confirm,
                description: "Wilt u de geheime OpenPGP-sleutel echt permanent verwijderen:\n\"Alex Morgan <alex@example.org>\"\n255-bit EDDSA sleutel, ID C6C41BA52B00921E,\naangemaakt op 2024-03-02.\n?".into(),
                ok: "Sleutel verwijderen".into(),
                cancel: "Annuleren".into(),
                ..Default::default()
            },
        )?,
        "pinentry-other-language",
    )?;
    // Rules the agent enforces, and a passphrase it is asked to generate.
    let mut c = Controller::new(
        &settings,
        Pin {
            description: "Please enter the passphrase to protect your new key".into(),
            repeat: Some("Repeat:".into()),
            constraints: true,
            constraints_hint_short: "At least 12 characters with a digit".into(),
            generate: Some("Suggest".into()),
            ok: "OK".into(),
            ..Default::default()
        },
    )?;
    save(&c, "pinentry-rules")?;
    // Rules and the agent's measure of strength together, while typing.
    let mut rated = Controller::new(
        &settings,
        Pin {
            description: "Please enter the passphrase to protect your new key".into(),
            repeat: Some("Repeat:".into()),
            quality: Some("Quality:".into()),
            constraints: true,
            constraints_hint_short: "At least 12 characters with a digit".into(),
            ok: "OK".into(),
            ..Default::default()
        },
    )?;
    rated.input("correct horse");
    rated.quality_query();
    rated.inquiry_result(
        rated.revision(),
        canopa_pinentry::agent::Answer::Quality(Some(45)),
    );
    rated.refresh();
    save(&rated, "pinentry-rules-strength")?;
    c.action(GENERATE);
    save(&c, "pinentry-generating")?;
    let mut generated = canopa_session_ui::secret::Secret::default();
    generated.push("nqx8 zk4f rw7m 2hvd");
    c.inquiry_result(
        c.revision(),
        canopa_pinentry::agent::Answer::Generated(Some(generated)),
    );
    c.reveal();
    save(&c, "pinentry-generated")?;
    let mut c = Controller::new(
        &settings,
        Pin {
            description: "Please enter the passphrase to protect your new key".into(),
            repeat: Some("Repeat:".into()),
            ok: "OK".into(),
            ..Default::default()
        },
    )?;
    c.input("a long passphrase");
    c.action(2);
    save(&c, "pinentry-repeat")?;
    if appearance.is_some() {
        std::fs::remove_file(output.join(".pinentry.kdl"))?;
    }
    Ok(())
}
