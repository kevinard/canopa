use canopa_config::{
    Code, Component, Document, Format,
    idle::{Idle, Stage},
};

fn parse(block: &str) -> Result<Idle, Code> {
    let document = Document::parse(
        format!("schema-version 1\nidle {{\n{block}\n}}\n"),
        None,
        Format::CanopaV1,
        Component::Idle,
        "",
    )
    .unwrap();
    Idle::parse(document.selected()).map_err(|error| error.code)
}

#[test]
fn the_block_has_defaults_and_refuses_what_it_does_not_know() {
    assert_eq!(parse(""), Ok(Idle::default()));
    let mut expected = Idle::default();
    expected.ac[Stage::Lock] = 900;
    expected.battery[Stage::DisplaysOff] = 15;
    expected.battery[Stage::Suspend] = 120;
    assert_eq!(
        parse("ac { lock 900; }\nbattery { displays-off 15; suspend 120; }"),
        Ok(expected)
    );
    for invalid in [
        "lock 300",
        "ac",
        "ac 1 { lock 300; }",
        "ac { lock 300; }; ac { suspend 600; }",
        "ac { lock 300; lock 600; }",
        "ac { lock 4; }",
        "ac { lock 86401; }",
        "ac { lock \"300\"; }",
        "ac { dim 30; }",
        "desktop { lock 300; }",
    ] {
        assert_eq!(parse(invalid), Err(Code::Schema), "{invalid}");
    }
}

#[test]
fn writing_keeps_comments_and_adds_only_what_differs() {
    let mut document: kdl::KdlDocument = "ac {\n    lock 900 // films\n}\n".parse().unwrap();
    let mut idle = Idle::parse(&document).unwrap();
    idle.ac[Stage::Lock] = Idle::default().ac[Stage::Lock];
    idle.battery[Stage::Suspend] = 600;
    idle.write(&mut document);
    let text = document.to_string();
    assert!(text.contains("lock 300 // films"), "{text}");
    assert!(
        !text.contains("displays-off") && text.matches("suspend").count() == 1,
        "{text}"
    );
    assert_eq!(Idle::parse(&text.parse().unwrap()).unwrap(), idle);
}
