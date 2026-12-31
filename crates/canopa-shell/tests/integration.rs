//! Integration cases share one executable to avoid linking each source file.
//! Filter by module with `cargo test --test integration MODULE::`.

mod app_scope;

mod configuration;

mod diagnostics;

mod menu_cli;
mod panel_content;

mod wallpaper;
