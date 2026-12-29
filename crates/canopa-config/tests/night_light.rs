use canopa_config::{
    Code, Component, Document, Format,
    night_light::{NightLight, Schedule, Time},
};

fn parse(block: &str) -> Result<NightLight, Code> {
    let document = Document::parse(
        format!("schema-version 1\nnight-light {{\n{block}\n}}\n"),
        None,
        Format::CanopaV1,
        Component::NightLight,
        "",
    )
    .unwrap();
    NightLight::parse(document.selected()).map_err(|error| error.code)
}

#[test]
fn the_block_has_defaults_and_refuses_what_it_does_not_know() {
    assert_eq!(parse(""), Ok(NightLight::default()));
    let time = |hour, minute| Time::new(hour, minute).unwrap();
    assert_eq!(
        parse("schedule \"times\"; from \"22:30\"; to \"06:05\"; temperature 2700"),
        Ok(NightLight {
            schedule: Schedule::Times,
            from: time(22, 30),
            to: time(6, 5),
            temperature: 2700,
        })
    );
    for invalid in [
        "schedule \"dusk\"",
        "schedule \"off\" \"sunset\"",
        "schedule \"off\"; schedule \"off\"",
        "from \"7:00\"",
        "from \"24:00\"",
        "from \"07:00\"",
        "temperature 900",
        "temperature \"3500\"",
        "brightness 3",
    ] {
        assert_eq!(parse(invalid), Err(Code::Schema), "{invalid}");
    }
}

#[test]
fn writing_keeps_comments_and_adds_only_what_differs() {
    let mut document: kdl::KdlDocument = "// evenings\ntemperature 4000 // not too warm\n"
        .parse()
        .unwrap();
    let mut policy = NightLight::parse(&document).unwrap();
    policy.schedule = Schedule::Sunset;
    policy.temperature = NightLight::default().temperature;
    policy.write(&mut document);
    let text = document.to_string();
    assert!(
        text.contains("// evenings") && text.contains("// not too warm"),
        "{text}"
    );
    assert!(!text.contains("from") && !text.contains("to \""), "{text}");
    assert_eq!(NightLight::parse(&document).unwrap(), policy);
}
