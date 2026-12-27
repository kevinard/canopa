//! The message language is process-wide and the binary's tests share a process:
//! a test that asserts translated text, English included, holds one of these.
use std::sync::{Mutex, MutexGuard};

static SERIAL: Mutex<()> = Mutex::new(());

/// The selected language until dropped, then English again, even after a failed
/// assertion.
pub(crate) struct Language(#[allow(dead_code)] MutexGuard<'static, ()>);

pub(crate) fn english() -> Language {
    Language(SERIAL.lock().unwrap_or_else(|poison| poison.into_inner()))
}

pub(crate) fn french() -> Language {
    let language = english();
    let fr: canopa_i18n::LanguageIdentifier = "fr".parse().unwrap();
    canopa_i18n::select(canopa_i18n::Selection {
        languages: canopa_i18n::negotiate(std::slice::from_ref(&fr)),
        time: fr.clone(),
        numbers: fr,
        pseudo: false,
    });
    language
}

impl Drop for Language {
    fn drop(&mut self) {
        canopa_i18n::select(canopa_i18n::Selection::default());
    }
}
