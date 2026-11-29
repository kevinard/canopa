use crate::clipboard::{MAX_MIME_BYTES, MAX_TYPES, OWNER_PREFIX, validate_types};

#[test]
fn malformed_or_reserved_metadata_is_rejected_without_normalizing_valid_types() {
    for types in [
        vec!["".into()],
        vec!["text/plain\n".into()],
        vec![format!("{OWNER_PREFIX}forged")],
        vec!["x".repeat(MAX_MIME_BYTES + 1)],
        vec!["text/plain".into(); MAX_TYPES + 1],
        vec!["text/plain".into(), "text/plain".into()],
    ] {
        assert!(validate_types(&types).is_err());
    }
    assert!(validate_types(&[]).is_ok());
    assert!(
        validate_types(&[
            "text/plain;charset=utf-8".into(),
            "application/octet-stream".into()
        ])
        .is_ok()
    );
}

#[test]
fn portal_limits_match_the_clipboard_worker() {
    // Remote peers must not forge any worker's ownership marker.
    assert_eq!(OWNER_PREFIX, canopa_clipboard::MARKER_PREFIX);
    assert_eq!(MAX_TYPES, canopa_clipboard::MAX_TYPES);
    assert_eq!(MAX_MIME_BYTES, canopa_clipboard::MAX_MIME_BYTES);
}
