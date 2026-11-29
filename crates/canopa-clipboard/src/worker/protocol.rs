//! The two data-control protocols. `ext-data-control-v1` is the standard and is
//! preferred; `zwlr-data-control-unstable-v1` is its wlroots predecessor with the
//! same objects, used on compositors that offer only it. A worker binds one of
//! them, so its objects never mix families.
use super::{SourceData, Types, Worker};
use crate::Error;
use std::{
    os::fd::BorrowedFd,
    sync::{Arc, Mutex},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    protocol::{wl_registry, wl_seat},
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1 as ext_device, ext_data_control_manager_v1 as ext_manager,
    ext_data_control_offer_v1 as ext_offer, ext_data_control_source_v1 as ext_source,
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1 as wlr_device, zwlr_data_control_manager_v1 as wlr_manager,
    zwlr_data_control_offer_v1 as wlr_offer, zwlr_data_control_source_v1 as wlr_source,
};

const EXT: &str = "ext_data_control_manager_v1";
const WLR: &str = "zwlr_data_control_manager_v1";

/// Data-control globals the registry announced, before one is bound.
#[derive(Default)]
pub(super) struct Globals {
    ext: Option<u32>,
    /// Name and version; version 1 lacks only the primary selection.
    wlr: Option<(u32, u32)>,
    /// `CANOPA_CLIPBOARD_PROTOCOL=ext|wlr` limits the choice, to diagnose one
    /// protocol on a compositor that offers both.
    only: Option<&'static str>,
}
impl Globals {
    pub fn from_environment() -> Self {
        let only = match std::env::var("CANOPA_CLIPBOARD_PROTOCOL").as_deref() {
            Ok("ext") => Some(EXT),
            Ok("wlr") => Some(WLR),
            _ => None,
        };
        Self {
            only,
            ..Self::default()
        }
    }
    pub fn announce(&mut self, name: u32, interface: &str, version: u32) {
        if self.only.is_some_and(|only| only != interface) {
            return;
        }
        match interface {
            EXT => self.ext = self.ext.or(Some(name)),
            WLR => self.wlr = self.wlr.or(Some((name, version))),
            _ => {}
        }
    }
    pub fn remove(&mut self, name: u32) {
        if self.ext == Some(name) {
            self.ext = None;
        }
        if self.wlr.is_some_and(|(wlr, _)| wlr == name) {
            self.wlr = None;
        }
    }
    /// Binds the standard protocol when present, otherwise the wlroots one.
    pub fn bind(
        &self,
        registry: &wl_registry::WlRegistry,
        qh: &QueueHandle<Worker>,
    ) -> Option<(Manager, u32)> {
        if let Some(name) = self.ext {
            return Some((Manager::Ext(registry.bind(name, 1, qh, ())), name));
        }
        let (name, version) = self.wlr?;
        Some((
            Manager::Wlr(registry.bind(name, version.min(2), qh, ())),
            name,
        ))
    }
}

pub(super) enum Manager {
    Ext(ext_manager::ExtDataControlManagerV1),
    Wlr(wlr_manager::ZwlrDataControlManagerV1),
}
impl Manager {
    pub fn create_data_source(
        &self,
        qh: &QueueHandle<Worker>,
        data: Arc<SourceData>,
    ) -> SourceProxy {
        match self {
            Self::Ext(manager) => SourceProxy::Ext(manager.create_data_source(qh, data)),
            Self::Wlr(manager) => SourceProxy::Wlr(manager.create_data_source(qh, data)),
        }
    }
    pub fn get_data_device(&self, seat: &wl_seat::WlSeat, qh: &QueueHandle<Worker>) -> Device {
        match self {
            Self::Ext(manager) => Device::Ext(manager.get_data_device(seat, qh, ())),
            Self::Wlr(manager) => Device::Wlr(manager.get_data_device(seat, qh, ())),
        }
    }
}

pub(super) enum Device {
    Ext(ext_device::ExtDataControlDeviceV1),
    Wlr(wlr_device::ZwlrDataControlDeviceV1),
}
impl Device {
    pub fn set_selection(&self, source: Option<&SourceProxy>) {
        match (self, source) {
            (Self::Ext(device), None) => device.set_selection(None),
            (Self::Ext(device), Some(SourceProxy::Ext(source))) => {
                device.set_selection(Some(source))
            }
            (Self::Wlr(device), None) => device.set_selection(None),
            (Self::Wlr(device), Some(SourceProxy::Wlr(source))) => {
                device.set_selection(Some(source))
            }
            _ => unreachable!("a worker binds a single data-control protocol"),
        }
    }
}

pub(super) enum Offer {
    Ext(ext_offer::ExtDataControlOfferV1),
    Wlr(wlr_offer::ZwlrDataControlOfferV1),
}
impl Offer {
    pub fn types(&self) -> Option<&Mutex<Types>> {
        match self {
            Self::Ext(offer) => offer.data(),
            Self::Wlr(offer) => offer.data(),
        }
    }
    pub fn receive(&self, mime: String, fd: BorrowedFd<'_>) {
        match self {
            Self::Ext(offer) => offer.receive(mime, fd),
            Self::Wlr(offer) => offer.receive(mime, fd),
        }
    }
    pub fn destroy(&self) {
        match self {
            Self::Ext(offer) => offer.destroy(),
            Self::Wlr(offer) => offer.destroy(),
        }
    }
}

pub(super) enum SourceProxy {
    Ext(ext_source::ExtDataControlSourceV1),
    Wlr(wlr_source::ZwlrDataControlSourceV1),
}
impl SourceProxy {
    pub fn offer(&self, mime: String) {
        match self {
            Self::Ext(source) => source.offer(mime),
            Self::Wlr(source) => source.offer(mime),
        }
    }
    pub fn is_alive(&self) -> bool {
        match self {
            Self::Ext(source) => source.is_alive(),
            Self::Wlr(source) => source.is_alive(),
        }
    }
    pub fn destroy(&self) {
        match self {
            Self::Ext(source) => source.destroy(),
            Self::Wlr(source) => source.destroy(),
        }
    }
}

wayland_client::delegate_noop!(Worker: ignore ext_manager::ExtDataControlManagerV1);
wayland_client::delegate_noop!(Worker: ignore wlr_manager::ZwlrDataControlManagerV1);

impl Dispatch<ext_device::ExtDataControlDeviceV1, ()> for Worker {
    fn event(
        state: &mut Self,
        _: &ext_device::ExtDataControlDeviceV1,
        event: ext_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_device::Event::Selection { id } => state.selection(id.map(Offer::Ext)),
            ext_device::Event::PrimarySelection { id: Some(offer) } => offer.destroy(),
            ext_device::Event::Finished => state.failure = Some(Error::Disconnected),
            _ => {}
        }
    }
    wayland_client::event_created_child!(Worker, ext_device::ExtDataControlDeviceV1, [0 => (ext_offer::ExtDataControlOfferV1, Mutex::new(Types::default()))]);
}
impl Dispatch<wlr_device::ZwlrDataControlDeviceV1, ()> for Worker {
    fn event(
        state: &mut Self,
        _: &wlr_device::ZwlrDataControlDeviceV1,
        event: wlr_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wlr_device::Event::Selection { id } => state.selection(id.map(Offer::Wlr)),
            wlr_device::Event::PrimarySelection { id: Some(offer) } => offer.destroy(),
            wlr_device::Event::Finished => state.failure = Some(Error::Disconnected),
            _ => {}
        }
    }
    wayland_client::event_created_child!(Worker, wlr_device::ZwlrDataControlDeviceV1, [0 => (wlr_offer::ZwlrDataControlOfferV1, Mutex::new(Types::default()))]);
}

impl Dispatch<ext_offer::ExtDataControlOfferV1, Mutex<Types>> for Worker {
    fn event(
        state: &mut Self,
        _: &ext_offer::ExtDataControlOfferV1,
        event: ext_offer::Event,
        types: &Mutex<Types>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_offer::Event::Offer { mime_type } = event {
            state.offered_type(types, mime_type);
        }
    }
}
impl Dispatch<wlr_offer::ZwlrDataControlOfferV1, Mutex<Types>> for Worker {
    fn event(
        state: &mut Self,
        _: &wlr_offer::ZwlrDataControlOfferV1,
        event: wlr_offer::Event,
        types: &Mutex<Types>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wlr_offer::Event::Offer { mime_type } = event {
            state.offered_type(types, mime_type);
        }
    }
}

impl Dispatch<ext_source::ExtDataControlSourceV1, Arc<SourceData>> for Worker {
    fn event(
        state: &mut Self,
        proxy: &ext_source::ExtDataControlSourceV1,
        event: ext_source::Event,
        data: &Arc<SourceData>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_source::Event::Send { mime_type, fd } => state.send(data, mime_type, fd),
            ext_source::Event::Cancelled => {
                if proxy.is_alive() {
                    proxy.destroy();
                }
                state.cancelled(data);
            }
            _ => {}
        }
    }
}
impl Dispatch<wlr_source::ZwlrDataControlSourceV1, Arc<SourceData>> for Worker {
    fn event(
        state: &mut Self,
        proxy: &wlr_source::ZwlrDataControlSourceV1,
        event: wlr_source::Event,
        data: &Arc<SourceData>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wlr_source::Event::Send { mime_type, fd } => state.send(data, mime_type, fd),
            wlr_source::Event::Cancelled => {
                if proxy.is_alive() {
                    proxy.destroy();
                }
                state.cancelled(data);
            }
            _ => {}
        }
    }
}
