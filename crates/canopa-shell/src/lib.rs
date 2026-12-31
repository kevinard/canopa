#[macro_use]
pub mod i18n;
#[cfg(test)]
#[allow(dead_code)]
mod i18n_testing;
#[cfg(test)]
mod test_bus;
pub mod external_panel {
    pub mod canopa;
    pub mod canopa_images;
}

pub mod app_launch;
pub mod device_keys;
pub mod file_events;
pub mod media;
pub mod niri_events;
pub mod osd;
pub mod panels;
pub mod privacy;
