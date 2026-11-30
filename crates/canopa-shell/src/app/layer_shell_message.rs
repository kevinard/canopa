//! Explicit adapter messages allow shell-owned protocol extensions alongside
//! the upstream layer-shell window operations.
use super::Message;
use iced::{Task, window::Id};
use iced_exwlshell::actions::{ExWlShellCustomAction as Action, ExWlShellCustomActionWithId};
use iced_exwlshell::reexport::{Extent, LayerSize, Margin};

impl TryInto<ExWlShellCustomActionWithId> for Message {
    type Error = Self;

    fn try_into(self) -> Result<ExWlShellCustomActionWithId, Self> {
        let (id, action) = match self {
            Self::LayerShell(action) => return Ok(action),
            Self::NewLayerShell { settings, id } => (None, Action::NewLayerShell { settings, id }),
            Self::SetInputRegion { id, callback } => (Some(id), Action::SetInputRegion(callback)),
            Self::LayoutChange { id, anchor, size } => {
                (Some(id), Action::LayoutChange { anchor, size })
            }
            Self::KeyboardInteractivityChange {
                id,
                keyboard_interactivity,
            } => (
                Some(id),
                Action::KeyboardInteractivityChange(keyboard_interactivity),
            ),
            Self::RemoveWindow(id) => (Some(id), Action::RemoveWindow),
            message => return Err(message),
        };
        Ok(ExWlShellCustomActionWithId(id, action))
    }
}

impl Message {
    pub(super) fn layershell_open(
        settings: iced_exwlshell::reexport::NewLayerShellSettings,
    ) -> (Id, Task<Self>) {
        let id = Id::unique();
        (id, Task::done(Self::NewLayerShell { settings, id }))
    }

    pub(super) fn popup_open(
        settings: iced_exwlshell::actions::IcedNewPopupSettings,
    ) -> (Id, Task<Self>) {
        let id = Id::unique();
        (
            id,
            Task::done(Self::LayerShell(ExWlShellCustomActionWithId(
                None,
                Action::NewPopUp { settings, id },
            ))),
        )
    }
}

/// A layer surface size from logical `(width, height)`, where `0` leaves that
/// axis to the compositor, as `zwlr_layer_surface_v1.set_size` reads it.
pub(super) fn layer_size((width, height): (u32, u32)) -> LayerSize {
    let extent = |value| Extent::try_px(value).unwrap_or(Extent::Fill);
    LayerSize {
        width: extent(width),
        height: extent(height),
    }
}

/// A layer surface margin from a `(top, right, bottom, left)` tuple.
pub(super) fn margin((top, right, bottom, left): (i32, i32, i32, i32)) -> Margin {
    Margin {
        top,
        right,
        bottom,
        left,
    }
}

/// Ask the compositor for an activation token on behalf of `window`, the
/// surface the user just interacted with, so the token carries that input's
/// serial. The receiver gets `None` when the compositor has no
/// xdg-activation or the window is gone. The token is never given an app id:
/// setting one on a committed token is a protocol error.
pub(super) fn request_activation_token(
    window: Id,
) -> (
    Task<Message>,
    tokio::sync::oneshot::Receiver<Option<String>>,
) {
    use iced_exwlshell::reexport::{ActivationTokenSink, XdgActivationTokenV1State};
    let (complete, received) = tokio::sync::oneshot::channel();
    let complete = std::sync::Mutex::new(Some(complete));
    // The sink is `Fn`; the first answer completes the request.
    let sink = ActivationTokenSink::callback(move |state| {
        let token = match state {
            XdgActivationTokenV1State::Ready(token) => Some(token.token().to_owned()),
            XdgActivationTokenV1State::Unsupported | XdgActivationTokenV1State::NoSurface => None,
        };
        if let Some(complete) = complete.lock().ok().and_then(|mut slot| slot.take()) {
            let _ = complete.send(token);
        }
    });
    (
        Task::done(Message::LayerShell(ExWlShellCustomActionWithId(
            Some(window),
            Action::RequestActivationToken(sink),
        ))),
        received,
    )
}
