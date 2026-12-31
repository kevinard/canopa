mod bar;
mod defaults;
mod error;
mod messages;
mod module;
pub(crate) mod notice;
mod parse;
pub mod style;
mod template;
pub mod tooltip_defaults;
mod validate;

pub use bar::{
    BarAlignment, BarConfig, BarLayer, BarLength, BarModules, BarVisibility, DrawerMode, Edge,
    OutputTarget, PanelAnimationConfig, PanelConfig, PanelModules, PanelPresentation,
};
pub(crate) use error::{
    ConfigDiagnostic, ConfigDiagnosticKind, ConfigError, ConfigResult, ConfigSource,
    ConfigSourceName,
};
#[cfg(test)]
pub(crate) use module::streaming_module_for_test;
#[allow(unused_imports)]
pub use module::{
    ActionBinding, ActionTrigger, ActionsConfig, BatteryConfig, ButtonConfig, ClockConfig,
    CommandPolicy, CompositorAction, ConfiguredCommand, FocusedWindowConfig, IconRulesConfig,
    IconThreshold, IdleBackend, IdleInhibitorConfig, KeyboardLayoutConfig, MediaConfig, MenuConfig,
    MenuItemConfig, MenuSourceConfig, MenuSourceKind, MinimapConfig, ModuleActionsConfig,
    ModuleConfig, ModuleParams, NetworkConfig, NotificationsConfig, PanelAction,
    PanelProviderConfig, ScriptConfig, ScriptMode, StateRule, StatesConfig, TaskbarConfig,
    TrayConfig, VolumeConfig, WorkspaceLabelConfig, WorkspacesConfig,
};
pub(crate) use module::{CommandPolicyError, ConfiguredCommandSpec};
#[allow(unused_imports)]
pub use template::{
    ContentRotation, FormatConfig, FormatMode, FormatTemplate, ResolvedContentRotation,
    StyledSegment, TextTemplate, TooltipSetting,
};
#[cfg(test)]
pub(crate) use validate::validate;
pub(crate) use validate::validate_with_source;

#[allow(unused_imports)]
pub use style::{ColorValue, ResolvedStyle, SegmentStyles, Style, ThemeToken, Weight};

pub type FormatValue<'a> = (&'static str, std::borrow::Cow<'a, str>);

fn is_known_config_module_type(module_type: &str) -> bool {
    crate::modules::ModuleKind::from_config_name(module_type).is_some()
}

fn module_descriptor_for_config_name(
    config_name: &str,
) -> Option<&'static crate::modules::ModuleDescriptor> {
    crate::modules::MODULE_DESCRIPTORS
        .iter()
        .find(|descriptor| descriptor.config_name == config_name)
}

fn bar_module_placements(bar: &BarConfig) -> [(crate::modules::Zone, &[String]); 3] {
    [
        (crate::modules::Zone::Start, &bar.modules.start),
        (crate::modules::Zone::Center, &bar.modules.center),
        (crate::modules::Zone::End, &bar.modules.end),
    ]
}

/// Parsed configuration for canopa-shell.
/// Fully populated before any surface is created (AR7).
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub appearance: canopa_theme::Appearance,
    pub element_ui: ElementUi,
    /// All named bar sections. At least one is always present: a `shell` block that
    /// declares none keeps the embedded default bars.
    pub bars: Vec<BarConfig>,
    pub modules: Vec<ModuleConfig>,
    pub menus: Vec<MenuConfig>,
    pub panel_providers: Vec<PanelProviderConfig>,
    pub osd: OsdConfig,
    pub windows: WindowsConfig,
    pub templates: Vec<TemplateConfig>,
}

/// A workspace template: applications opened together, one column each, on
/// a new workspace (`canopa-shell --open-template NAME`).
#[derive(Debug, Clone, PartialEq)]
pub struct TemplateConfig {
    pub name: String,
    pub apps: Vec<TemplateApp>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TemplateApp {
    /// The desktop ID it is started from.
    pub desktop_id: String,
    /// The column's width as a percentage of the working area, like Niri's
    /// `proportion`; Niri's default width when absent.
    pub width_percent: Option<f64>,
}

/// Application windows across sessions (the `windows` block).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowsConfig {
    /// Start the applications of the last session again, in their places.
    pub restore: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            appearance: Default::default(),
            element_ui: Default::default(),
            bars: vec![BarConfig::default()],
            modules: vec![],
            menus: vec![],
            panel_providers: vec![],
            osd: OsdConfig::default(),
            windows: WindowsConfig::default(),
            templates: vec![],
        }
    }
}

/// Device-key steps and the on-screen display (the `osd` block).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsdConfig {
    /// Show the display; the keys work either way.
    pub enabled: bool,
    /// Volume step per key press, 1–100 %.
    pub volume_step: u8,
    /// Perceptual brightness step per key press, 1–50 %.
    pub brightness_step: u8,
    /// How long the display stays after the last change, 500–10000 ms.
    pub timeout_ms: u64,
}

impl Default for OsdConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            volume_step: 5,
            brightness_step: 5,
            timeout_ms: 1500,
        }
    }
}

impl OsdConfig {
    pub fn steps(&self) -> canopa_shell::device_keys::Steps {
        canopa_shell::device_keys::Steps {
            volume: self.volume_step,
            brightness: self.brightness_step,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ElementUi {
    pub modules: std::collections::BTreeMap<String, canopa_theme::UiStyle>,
    pub menus: std::collections::BTreeMap<String, canopa_theme::UiStyle>,
}

impl Config {
    /// Fill in what a user `shell` block leaves out from the embedded defaults:
    /// their bars when it declares none, and every module and menu it does not
    /// declare. A declaration with a default's name replaces that default.
    fn inherit(&mut self, defaults: Config, declares_bars: bool) {
        if !declares_bars {
            self.bars = defaults.bars;
        }
        inherit_named(&mut self.modules, defaults.modules, |module| &module.name);
        inherit_named(&mut self.menus, defaults.menus, |menu| &menu.name);
    }

    /// Return all bar configs whose Output Target matches the given Output name.
    #[cfg(test)]
    pub fn bars_for_output(&self, output_name: &str) -> Vec<&BarConfig> {
        self.bars
            .iter()
            .filter(|b| b.matches_output(output_name))
            .collect()
    }
}

/// Append the `defaults` whose names `own` does not declare.
fn inherit_named<T>(own: &mut Vec<T>, defaults: Vec<T>, name: impl Fn(&T) -> &str) {
    let missing: Vec<T> = defaults
        .into_iter()
        .filter(|default| !own.iter().any(|item| name(item) == name(default)))
        .collect();
    own.extend(missing);
}

/// Prepare and validate a complete candidate without changing the running shell.
pub fn load(
    request: &canopa_config::Request,
    show_source: bool,
) -> ConfigResult<(Config, canopa_config::SourceInfo)> {
    let input = canopa_config::Input::load(
        request,
        canopa_config::Component::Shell,
        defaults::DEFAULT_CONFIG,
    )
    .map_err(ConfigError::Intake)?;
    let document = input
        .select(canopa_config::Component::Shell, defaults::DEFAULT_CONFIG)
        .map_err(|error| {
            if show_source
                && error.code == canopa_config::Code::Syntax
                && let Err(detail) = input.text().parse::<kdl::KdlDocument>()
            {
                let name = input
                    .path()
                    .map(|path| ConfigSourceName::UserFile(path.into()))
                    .unwrap_or(ConfigSourceName::EmbeddedDefault);
                return ConfigError::from_kdl(ConfigSource::new(name, input.text()), detail);
            }
            ConfigError::Intake(error)
        })?;
    let source_name = if document.info().defaults {
        ConfigSourceName::EmbeddedDefault
    } else {
        document
            .info()
            .path
            .clone()
            .map(ConfigSourceName::UserFile)
            .unwrap_or(ConfigSourceName::EmbeddedDefault)
    };
    let source = ConfigSource::new(source_name, document.text());
    let mut config = parse::parse_document(document.selected(), source.clone())?;
    if !document.info().defaults {
        let declares_bars = document.selected().get("bar").is_some();
        config.inherit(defaults::config()?, declares_bars);
    }
    config.appearance = document.appearance();
    validate_with_source(&config, source)?;
    Ok((config, document.info().clone()))
}

pub mod states {
    pub const NETWORK: &[&str] = &["full", "limited", "none", "unknown", "connected", "portal"];
    pub const WORKSPACES: &[&str] = &["focused", "active", "inactive", "urgent"];
    pub const EMPTY: &[&str] = &[];
    /// The module names its own states.
    pub const ANY: &[&str] = &["*"];
}

#[cfg(test)]
mod tests;
