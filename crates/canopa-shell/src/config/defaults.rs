/// The bundled default configuration, embedded at compile time.
/// Used when no user config file is present at the XDG path, and for whatever
/// a user `shell` block leaves out (see `Config::inherit`).
pub(super) const DEFAULT_CONFIG: &str = include_str!("../../config/default.kdl");

/// The parsed default configuration.
pub(super) fn config() -> super::ConfigResult<super::Config> {
    let source = super::ConfigSource::new(super::ConfigSourceName::EmbeddedDefault, DEFAULT_CONFIG);
    let document = DEFAULT_CONFIG
        .parse()
        .map_err(|error| super::ConfigError::from_kdl(source.clone(), error))?;
    super::parse::parse_document(&document, source)
}
