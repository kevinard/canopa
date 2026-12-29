//! The active keyboard layout, as a short code: click or scroll to switch.
//! Niri owns the layouts and reports them on its IPC event stream; the module
//! hides with a single layout and on other compositors.
use super::data_source::{
    ModuleDataSourceIdentity, ModuleDataSourceMapper, ModuleDataSourceState, ModuleInstanceOutcome,
};
use super::interaction::ModuleInteractionHandler;
use super::render::ModuleRender;
use super::view::{IconLabel, IconLabelLayout};
use super::{InteractionEvent, Module, ModuleId, ModuleKind, ModuleState};
use crate::app::{Message, messages::ModuleRuntimeEvent};
use crate::config::{KeyboardLayoutConfig, Style};
use niri_ipc::{KeyboardLayouts, LayoutSwitchTarget};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::UnixStream;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// The XKB layout code in capitals, such as `FR`; numbered when two
    /// layouts share it (`US₁`, `US₂`).
    pub label: String,
    /// The full name, such as `English (US, intl., with dead keys)`.
    pub name: String,
}

/// The configured layouts, and which one types now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layouts {
    layouts: Vec<Layout>,
    current: usize,
}

impl Layouts {
    /// `rules` is the XKB registry list that gives names their code.
    pub(super) fn new(reported: KeyboardLayouts, rules: &str) -> Self {
        let codes: Vec<String> = (reported.names.iter())
            .map(|name| short_code(rules, name))
            .collect();
        let layouts = (reported.names.into_iter().enumerate())
            .map(|(index, name)| {
                let code = &codes[index];
                let label = if codes.iter().filter(|other| *other == code).count() > 1 {
                    let nth = codes[..=index]
                        .iter()
                        .filter(|other| *other == code)
                        .count();
                    format!("{code}{}", subscript(nth))
                } else {
                    code.clone()
                };
                Layout { label, name }
            })
            .collect();
        Self {
            layouts,
            current: reported.current_idx.into(),
        }
    }

    fn current(&self) -> Option<&Layout> {
        self.layouts.get(self.current)
    }
}

fn subscript(number: usize) -> String {
    number
        .to_string()
        .chars()
        .filter_map(|digit| char::from_u32('₀' as u32 + digit.to_digit(10)?))
        .collect()
}

/// The code of the layout called `name`, in capitals. XKB's list has a
/// `! layout` section of `code  name` lines and a `! variant` section of
/// `variant  code: name` lines. An unlisted layout keeps its first letters.
fn short_code(rules: &str, name: &str) -> String {
    let mut section = "";
    for line in rules.lines() {
        if let Some(heading) = line.strip_prefix('!') {
            section = heading.trim();
            continue;
        }
        let Some((key, description)) = line.trim().split_once(char::is_whitespace) else {
            continue;
        };
        let description = description.trim();
        let code = match section {
            "layout" if description == name => key,
            "variant" => match description.split_once(": ") {
                Some((code, variant)) if variant == name => code,
                _ => continue,
            },
            _ => continue,
        };
        return code.to_uppercase();
    }
    name.chars().take(2).collect::<String>().to_uppercase()
}

fn registry() -> String {
    let root = std::env::var_os("XKB_CONFIG_ROOT")
        .map_or_else(|| PathBuf::from("/usr/share/X11/xkb"), PathBuf::from);
    std::fs::read_to_string(root.join("rules/evdev.lst")).unwrap_or_default()
}

pub(super) struct KeyboardLayoutModule {
    pub(super) id: ModuleId,
    pub(super) config: KeyboardLayoutConfig,
}

impl Module for KeyboardLayoutModule {
    fn id(&self) -> ModuleId {
        self.id.clone()
    }
    fn kind(&self) -> ModuleKind {
        ModuleKind::KeyboardLayout
    }
    fn subscription(&self) -> iced::Subscription<Message> {
        iced::Subscription::none()
    }
    fn data_source(&self) -> Option<&dyn ModuleDataSourceMapper> {
        Some(self)
    }
    fn interaction_handler(&self) -> Option<&dyn ModuleInteractionHandler> {
        Some(self)
    }
}

impl ModuleInteractionHandler for KeyboardLayoutModule {
    fn on_interaction(&self, event: InteractionEvent) -> Option<Message> {
        let target = match event {
            InteractionEvent::Clicked
            | InteractionEvent::Activated(_)
            | InteractionEvent::ScrollDown => LayoutSwitchTarget::Next,
            InteractionEvent::ScrollUp => LayoutSwitchTarget::Prev,
            InteractionEvent::RightClicked(_) => return None,
        };
        Some(Message::Modules(ModuleRuntimeEvent::SwitchKeyboardLayout(
            target,
        )))
    }
}

impl ModuleDataSourceMapper for KeyboardLayoutModule {
    fn data_source_identity(&self) -> ModuleDataSourceIdentity {
        ModuleDataSourceIdentity::KeyboardLayout
    }
    fn map_data_source_state(&self, state: &ModuleDataSourceState) -> ModuleInstanceOutcome {
        match state {
            // One layout leaves nothing to tell or switch.
            ModuleDataSourceState::KeyboardLayout(layouts) if layouts.layouts.len() < 2 => {
                ModuleInstanceOutcome::Empty
            }
            ModuleDataSourceState::KeyboardLayout(layouts) => {
                ModuleInstanceOutcome::Visible(ModuleState::KeyboardLayout(layouts.clone()))
            }
            _ => ModuleInstanceOutcome::Unavailable,
        }
    }
}

fn current(state: &ModuleState) -> Option<&Layout> {
    match state {
        ModuleState::KeyboardLayout(layouts) => layouts.current(),
        _ => None,
    }
}

impl IconLabel for KeyboardLayoutModule {
    fn content_rotation(&self) -> crate::config::ContentRotation {
        self.config.content_rotation
    }

    /// The code is the mark: there is no separate icon.
    fn icon(&self, state: &ModuleState) -> String {
        current(state).map_or_else(String::new, |layout| layout.label.clone())
    }

    fn label(&self, state: &ModuleState) -> String {
        current(state).map_or_else(String::new, |layout| layout.name.clone())
    }

    fn fallback_view(
        &self,
        state: &ModuleState,
        layout: IconLabelLayout,
        style: &Style,
    ) -> iced::Element<'_, Message> {
        use iced::{Alignment, Length};
        if layout == IconLabelLayout::Expanded {
            return super::view::default_icon_label_view(self, state, layout, style);
        }
        let resolved = super::view::fallback_resolved_style(style);
        let code = super::view::styled_segment_text(
            self.icon(state),
            crate::theme::label_size() as u32,
            self.color(state),
            crate::config::ResolvedStyle {
                weight: resolved.weight.or(Some(crate::config::Weight::Bold)),
                ..resolved
            },
        );
        let container = iced::widget::container(code)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center);
        if layout == IconLabelLayout::Horizontal {
            container.height(Length::Fill).padding([0, 6]).into()
        } else {
            container.width(Length::Fill).height(20).into()
        }
    }

    fn styled_segments_for_layout(
        &self,
        state: &ModuleState,
        layout: IconLabelLayout,
        style: &Style,
    ) -> Option<Vec<(String, crate::config::ResolvedStyle)>> {
        let values = self
            .tooltip_values(state)
            .into_iter()
            .map(|(key, value)| (key, std::borrow::Cow::Owned(value)))
            .collect::<Vec<_>>();
        super::view::render_format_segments(
            &self.config.format,
            layout.into(),
            &values,
            None,
            style,
        )
    }
}

impl ModuleRender for KeyboardLayoutModule {
    fn presentation(&self) -> Option<&dyn IconLabel> {
        Some(self)
    }

    fn tooltip_values(&self, state: &ModuleState) -> Vec<(&'static str, String)> {
        vec![
            ("icon", self.icon(state)),
            ("value", self.icon(state)),
            ("label", self.label(state)),
        ]
    }
}

/// The layouts as Niri reports them, `None` while it cannot be reached. One
/// source serves every instance; dropping the subscription closes its socket.
pub(crate) fn subscription() -> iced::Subscription<Message> {
    iced::Subscription::run(|| {
        let socket = std::env::var_os(niri_ipc::socket::SOCKET_PATH_ENV).map(PathBuf::from);
        iced::futures::stream::unfold(Source::new(socket), |mut source| async move {
            let layouts = source.next().await;
            Some((
                Message::Modules(ModuleRuntimeEvent::KeyboardLayouts(layouts)),
                source,
            ))
        })
    })
}

const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(60);

struct Source {
    socket: Option<PathBuf>,
    events: Option<Lines<BufReader<UnixStream>>>,
    reported: Option<KeyboardLayouts>,
    /// How long to wait before connecting; zero for the first attempt.
    retry: Duration,
}

impl Source {
    fn new(socket: Option<PathBuf>) -> Self {
        Self {
            socket,
            events: None,
            reported: None,
            retry: Duration::ZERO,
        }
    }

    /// The next change, or `None` once each time Niri becomes unreachable.
    async fn next(&mut self) -> Option<Layouts> {
        loop {
            if let Some(events) = &mut self.events {
                let Ok(Some(line)) = events.next_line().await else {
                    self.events = None;
                    self.reported = None;
                    self.retry = FIRST_RETRY;
                    return None;
                };
                if let Some(reported) = apply(&mut self.reported, &line) {
                    return Some(Layouts::new(reported, &registry()));
                }
                continue;
            }
            tokio::time::sleep(self.retry).await;
            let first = self.retry.is_zero();
            self.retry = (self.retry * 2).clamp(FIRST_RETRY, LAST_RETRY);
            self.events = match &self.socket {
                Some(socket) => connect(socket).await.ok(),
                // Another compositor: there will never be a socket.
                None if first => None,
                None => std::future::pending().await,
            };
            if first && self.events.is_none() {
                return None;
            }
        }
    }
}

async fn connect(socket: &Path) -> std::io::Result<Lines<BufReader<UnixStream>>> {
    let mut stream = UnixStream::connect(socket).await?;
    let mut request = serde_json::to_vec(&niri_ipc::Request::EventStream)?;
    request.push(b'\n');
    stream.write_all(&request).await?;
    Ok(BufReader::new(stream).lines())
}

/// The layouts after the event on `line`, or `None` when it changes nothing
/// here. Every other event is skipped unread, as the stream carries them all.
fn apply(reported: &mut Option<KeyboardLayouts>, line: &str) -> Option<KeyboardLayouts> {
    if !line.starts_with(r#"{"KeyboardLayout"#) {
        return None;
    }
    match serde_json::from_str(line).ok()? {
        niri_ipc::Event::KeyboardLayoutsChanged { keyboard_layouts } => {
            *reported = Some(keyboard_layouts);
        }
        niri_ipc::Event::KeyboardLayoutSwitched { idx } => {
            reported.as_mut()?.current_idx = idx;
        }
        _ => return None,
    }
    reported.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: &str = "\
! model
  pc104           Generic 104-key PC
! layout
  us              English (US)
  fr              French
! variant
  intl            us: English (US, intl., with dead keys)
  bepo            fr: French (BEPO)
! option
  grp:toggle      French
";

    fn reported(names: &[&str], current_idx: u8) -> KeyboardLayouts {
        KeyboardLayouts {
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            current_idx,
        }
    }

    fn labels(names: &[&str]) -> Vec<String> {
        Layouts::new(reported(names, 0), RULES)
            .layouts
            .into_iter()
            .map(|layout| layout.label)
            .collect()
    }

    #[test]
    fn layouts_are_labelled_by_their_code_and_numbered_when_it_repeats() {
        assert_eq!(labels(&["English (US)", "French (BEPO)"]), ["US", "FR"]);
        assert_eq!(
            labels(&[
                "English (US)",
                "French",
                "English (US, intl., with dead keys)"
            ]),
            ["US₁", "FR", "US₂"]
        );
        assert_eq!(labels(&["Élan"]), ["ÉL"], "not in the registry");
    }

    #[test]
    fn a_single_layout_has_nothing_to_show() {
        let module = KeyboardLayoutModule {
            id: ModuleId::new("keyboard-layout"),
            config: Default::default(),
        };
        let outcome = |names: &[&str]| {
            module.map_data_source_state(&ModuleDataSourceState::KeyboardLayout(Layouts::new(
                reported(names, 1),
                RULES,
            )))
        };
        assert_eq!(outcome(&["French"]), ModuleInstanceOutcome::Empty);
        let ModuleInstanceOutcome::Visible(state) = outcome(&["English (US)", "French"]) else {
            panic!("two layouts are shown");
        };
        assert_eq!(module.icon(&state), "FR");
        assert_eq!(module.label(&state), "French");
    }

    #[test]
    fn click_and_scroll_ask_for_the_neighbouring_layout() {
        let module = KeyboardLayoutModule {
            id: ModuleId::new("keyboard-layout"),
            config: Default::default(),
        };
        for (event, next) in [
            (InteractionEvent::Clicked, true),
            (InteractionEvent::ScrollDown, true),
            (InteractionEvent::ScrollUp, false),
        ] {
            let Some(Message::Modules(ModuleRuntimeEvent::SwitchKeyboardLayout(target))) =
                module.on_interaction(event)
            else {
                panic!("the module switches layouts");
            };
            assert_eq!(matches!(target, LayoutSwitchTarget::Next), next);
        }
    }

    #[tokio::test]
    async fn the_source_follows_niri_and_says_when_it_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("niri.sock");
        let listener = tokio::net::UnixListener::bind(&path).unwrap();
        let mut source = Source::new(Some(path));
        let niri = async {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(stream);
            let mut request = String::new();
            stream.read_line(&mut request).await.unwrap();
            assert_eq!(request, "\"EventStream\"\n");
            let events = concat!(
                "{\"Ok\":\"Handled\"}\n",
                "{\"KeyboardLayoutSwitched\":{\"idx\":7}}\n",
                "{\"KeyboardLayoutsChanged\":{\"keyboard_layouts\":",
                "{\"names\":[\"One\",\"Two\"],\"current_idx\":0}}}\n",
                "{\"FutureEvent\":{}}\n",
                "{\"KeyboardLayoutSwitched\":{\"idx\":1}}\n",
            );
            stream.write_all(events.as_bytes()).await.unwrap();
        };
        let (seen, ()) = tokio::join!(
            async {
                let mut seen = Vec::new();
                for _ in 0..3 {
                    let layouts = source.next().await;
                    seen.push(layouts.map(|layouts| layouts.current().unwrap().name.clone()));
                }
                seen
            },
            niri
        );
        assert_eq!(seen, [Some("One".into()), Some("Two".into()), None]);

        assert_eq!(Source::new(None).next().await, None, "another compositor");
    }
}
