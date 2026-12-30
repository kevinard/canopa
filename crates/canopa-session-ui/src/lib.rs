//! Iced session presentation, independent of authentication and surface protocols.
#[macro_use]
pub mod i18n;
pub mod accessibility;
pub mod background;
pub mod conversation;
pub mod helper;
pub mod input;
pub mod layout;
pub mod motion;
pub mod presentation;
pub mod process;
pub mod repeat;
pub mod secret;
pub mod settings;
mod text;
pub mod touch;
pub mod view;
pub mod widgets;

/// The question a password prompt asks when the system has not asked yet.
pub fn password_prompt() -> String {
    fl!("session-password-prompt")
}
