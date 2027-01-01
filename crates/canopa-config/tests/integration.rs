//! Integration cases share one executable to avoid linking each source file.
//! Filter by module with `cargo test --test integration MODULE::`.

mod idle;
mod intake;
mod night_light;
mod themes;
