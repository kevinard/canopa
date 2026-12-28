use iced::Task;
use iced_exwlshell::actions::IcedNewPopupSettings;
use iced_exwlshell::reexport::{KeyboardInteractivity, PixelSize, Position};

use super::app_effects::AppEffect;
use super::{App, Message};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MenuActivation {
    pub(super) service: String,
    pub(super) menu_path: zbus::zvariant::OwnedObjectPath,
    pub(super) item_id: i32,
}

#[derive(Debug, Clone)]
pub(super) struct MenuModel {
    pub(super) service: String,
    pub(super) menu_path: zbus::zvariant::OwnedObjectPath,
}

impl MenuModel {
    pub(super) fn activation_for(&self, item_id: i32) -> MenuActivation {
        MenuActivation {
            service: self.service.clone(),
            menu_path: self.menu_path.clone(),
            item_id,
        }
    }
}

fn menu_popup_window_settings(
    edge: &crate::config::Edge,
    bar_size: u32,
    tree: &crate::surface::menu_popup::MenuTree,
) -> IcedNewPopupSettings {
    let size = crate::surface::menu_popup::popup_size(tree);
    let placement = crate::surface::placement::edge_adjacent_position(
        edge,
        crate::surface::placement::Point {
            x: tree.anchor.0,
            y: tree.anchor.1,
        },
        crate::surface::placement::Size {
            width: size.0,
            height: size.1,
        },
        crate::surface::placement::Size {
            width: tree.screen_size.0,
            height: tree.screen_size.1,
        },
        crate::surface::placement::Point::default(),
        bar_size,
        0,
    );

    IcedNewPopupSettings::at_position_on_current_surface(
        PixelSize::px(size.0.max(1), size.1.max(1)),
        Position::new(placement.position.x, placement.position.y),
    )
    .anchor(iced_exwlshell::reexport::PopupAnchor::TopLeft)
    .gravity(iced_exwlshell::reexport::PopupGravity::BottomRight)
}

impl App {
    pub(super) fn sni_menu_search_enabled(&self) -> bool {
        self.config.modules.iter().any(|module| {
            matches!(
                &module.params,
                crate::config::ModuleParams::Tray(tray) if tray.menu_search
            )
        })
    }

    pub(super) fn menu_model(&self, window: iced::window::Id) -> Option<MenuModel> {
        let popup = self.foreground.active_menu_meta_for_window(window)?;
        Some(MenuModel {
            service: popup.service.clone(),
            menu_path: popup.menu_path.clone(),
        })
    }

    pub(super) fn close_active_menu(&mut self) -> Vec<Task<Message>> {
        let effects = self
            .foreground
            .handle(super::foreground::ForegroundIntent::CloseMenu);
        if effects.is_empty() {
            Vec::new()
        } else {
            self.apply_foreground_effects(effects)
        }
    }

    pub(super) fn restore_bar_keyboard_interactivity(&mut self) -> Vec<Task<Message>> {
        let ids: Vec<iced::window::Id> = self.surfaces.keys().copied().collect();
        for surface in self.surfaces.values_mut() {
            surface.focused_module = None;
            surface.module_activated = false;
        }
        ids.into_iter()
            .map(|id| {
                Task::done(Message::KeyboardInteractivityChange {
                    id,
                    keyboard_interactivity: KeyboardInteractivity::OnDemand,
                })
            })
            .collect()
    }

    pub(super) fn handle_menu_event(&mut self, event: super::messages::MenuEvent) -> Task<Message> {
        use super::messages::MenuEvent;

        match event {
            MenuEvent::ItemSelected {
                service,
                menu_item_id,
                menu_path,
            } => self.handle_menu_item_selected(service, menu_item_id, menu_path),
            MenuEvent::Closed => self.handle_menu_closed(),
            MenuEvent::ItemHoverEnter { window, item_id } => {
                self.foreground
                    .handle(super::foreground::ForegroundIntent::MenuHoverEnter {
                        window,
                        item_id,
                    });
                Task::none()
            }
            MenuEvent::ItemHoverExit(window) => {
                self.foreground
                    .handle(super::foreground::ForegroundIntent::MenuHoverExit { window });
                Task::none()
            }
            MenuEvent::SearchChanged { window, query } => {
                self.foreground
                    .handle(super::foreground::ForegroundIntent::MenuSearchChanged {
                        window,
                        query,
                    });
                Task::none()
            }
            MenuEvent::LayoutChanged { service, menu_path } => {
                self.handle_menu_layout_changed(service, menu_path)
            }
            MenuEvent::Open {
                service,
                menu_path,
                tree,
                origin_window,
            } => self.open_menu_popup(service, menu_path, tree, origin_window),
            MenuEvent::Updated {
                service,
                menu_path,
                tree,
            } => self.update_menu_popup(service, menu_path, tree),
        }
    }

    pub(super) fn handle_menu_item_selected(
        &mut self,
        service: String,
        menu_item_id: i32,
        menu_path: zbus::zvariant::OwnedObjectPath,
    ) -> Task<Message> {
        let mut tasks = Vec::new();
        if service == crate::modules::taskbar::MENU_SERVICE {
            tasks.push(self.handle_taskbar_menu_item(menu_item_id));
        } else if service == crate::modules::workspaces::MENU_SERVICE {
            tasks.push(self.handle_workspace_menu_item(menu_item_id));
        } else {
            tasks.extend(
                self.apply_app_effects(vec![AppEffect::SendSniMenuItemClicked {
                    activation: MenuActivation {
                        service,
                        menu_path,
                        item_id: menu_item_id,
                    },
                }]),
            );
        }
        tasks.extend(self.close_active_menu());
        tasks.extend(self.restore_bar_keyboard_interactivity());
        Task::batch(tasks)
    }

    pub(super) fn open_menu_popup(
        &mut self,
        service: String,
        menu_path: zbus::zvariant::OwnedObjectPath,
        tree: crate::surface::menu_popup::MenuTree,
        origin_window: iced::window::Id,
    ) -> Task<Message> {
        self.close_external_panel_session_for_replacement();
        let meta = super::foreground::MenuPopupMeta {
            service,
            menu_path,
            tree,
            origin: self
                .surfaces
                .bar_surface_identity_for_window(origin_window)
                .unwrap_or_else(super::surfaces::BarSurfaceIdentity::all_screens),
        };
        // Tray menu search applies to DBusMenus; taskbar menus are short.
        let search_enabled = self.sni_menu_search_enabled()
            && !crate::surface::menu_popup::is_shell_menu(&meta.service);
        let request = super::foreground::MenuForegroundRequest {
            meta,
            search_enabled,
        };
        let effects = self
            .foreground
            .handle(super::foreground::ForegroundIntent::OpenMenu { request });
        Task::batch(self.apply_foreground_effects(effects))
    }

    pub(super) fn open_menu_window(
        &mut self,
        request: super::foreground::MenuForegroundRequest,
    ) -> Task<Message> {
        let meta = request.meta.clone();
        let bar = Self::bar_for_surface_identity(&self.config.bars, &meta.origin);
        // Clear of the rail's visible edge: past its outer margin, with the
        // same 8 px gap as panels and hover cards.
        let (near, _, _, _) = bar.outer_margins();
        let settings =
            menu_popup_window_settings(&bar.edge, bar.collapsed_width + near + 8, &meta.tree);
        let (popup_id, open_task) = Message::popup_open(settings);
        self.foreground
            .handle(super::foreground::ForegroundIntent::MenuWindowOpened {
                window: popup_id,
                request,
            });
        // The menu replaces any card or tooltip of the item it opened from.
        let mut tasks = vec![self.close_hover_cards()];
        let tooltip_owners: Vec<_> = self
            .surfaces
            .tooltip_popups
            .values()
            .map(|popup| popup.target_window)
            .collect();
        for window in tooltip_owners {
            tasks.extend(self.close_tooltip_popup_if_open(window));
        }
        tasks.push(open_task);
        Task::batch(tasks)
    }

    pub(super) fn update_menu_popup(
        &mut self,
        service: String,
        menu_path: zbus::zvariant::OwnedObjectPath,
        tree: crate::surface::menu_popup::MenuTree,
    ) -> Task<Message> {
        let search_enabled = self.sni_menu_search_enabled();
        let Some(window) = self
            .foreground
            .active_menu_for(&service, &menu_path)
            .map(|(window, _)| window)
        else {
            return Task::none();
        };

        self.foreground
            .handle(super::foreground::ForegroundIntent::MenuTreeUpdated {
                window,
                tree,
                search_enabled,
            });
        Task::none()
    }

    pub(super) fn handle_menu_layout_changed(
        &mut self,
        service: String,
        menu_path: zbus::zvariant::OwnedObjectPath,
    ) -> Task<Message> {
        let existing = self
            .foreground
            .active_menu_for(&service, &menu_path)
            .map(|(_, meta)| meta);
        let (anchor, screen_size) = match existing {
            Some(popup) => (popup.tree.anchor, popup.tree.screen_size),
            None => return Task::none(),
        };
        Task::batch(self.apply_app_effects(vec![AppEffect::FetchSniMenuUpdate {
            service,
            menu_path,
            anchor,
            screen_size,
        }]))
    }

    pub(super) fn handle_menu_closed(&mut self) -> Task<Message> {
        let mut tasks = self.close_active_menu();
        tasks.extend(self.restore_bar_keyboard_interactivity());
        Task::batch(tasks)
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{App, Message, messages, surfaces};
    use crate::config::Config;
    use iced_exwlshell::reexport::{PixelSize, Position};

    fn make_config() -> Config {
        Config::default()
    }

    fn make_searchable_tray_config() -> Config {
        use crate::config::{ModuleConfig, ModuleParams, TrayConfig};
        let mut config = Config {
            modules: vec![ModuleConfig {
                name: "tray".into(),
                module_type: "tray".into(),
                params: ModuleParams::Tray(TrayConfig {
                    menu_search: true,
                    ..TrayConfig::default()
                }),
                actions: crate::config::ModuleActionsConfig::default(),
            }],
            ..Config::default()
        };
        config.bars[0].modules.end = vec!["tray".into()];
        config
    }

    fn test_wid() -> iced::window::Id {
        iced::window::Id::unique()
    }

    fn make_interact_app() -> (App, iced::window::Id) {
        use crate::config::{ButtonConfig, ClockConfig, ModuleConfig, ModuleParams, VolumeConfig};
        let mut config = Config {
            modules: vec![
                ModuleConfig {
                    name: "clock".into(),
                    module_type: "clock".into(),
                    params: ModuleParams::Clock(ClockConfig::default()),
                    actions: crate::config::ModuleActionsConfig::default(),
                },
                ModuleConfig {
                    name: "volume".into(),
                    module_type: "volume".into(),
                    params: ModuleParams::Volume(VolumeConfig::default()),
                    actions: crate::config::ModuleActionsConfig::default(),
                },
                ModuleConfig {
                    name: "button".into(),
                    module_type: "button".into(),
                    params: ModuleParams::Button(ButtonConfig {
                        label: "test".into(),
                        icon: ">".into(),
                        format: crate::config::FormatConfig::default(),
                        content_rotation: crate::config::ContentRotation::None,
                        tooltip: crate::config::TooltipSetting::Default,
                    }),
                    actions: crate::config::ModuleActionsConfig::default(),
                },
            ],
            ..Default::default()
        };
        config.bars[0].modules.start = vec!["clock".into(), "volume".into()];
        config.bars[0].modules.center = vec!["button".into()];
        let (mut app, _) = App::boot(config, vec![]);
        crate::app::tests::ready_clock(&mut app);
        let wid = test_wid();
        app.surface_mut(wid);
        (app, wid)
    }

    fn make_popup_wid(app: &mut App) -> iced::window::Id {
        use crate::surface::menu_popup::{MenuItem, MenuTree};
        let wid = test_wid();
        let tree = MenuTree {
            items: vec![
                MenuItem {
                    id: "1".into(),
                    label: "Open".into(),
                    enabled: true,
                    visible: true,
                    icon_name: None,
                    children: vec![],
                    is_separator: false,
                    emphasis: Default::default(),
                    toggle: None,
                },
                MenuItem {
                    id: "2".into(),
                    label: "Close".into(),
                    enabled: true,
                    visible: true,
                    icon_name: None,
                    children: vec![],
                    is_separator: false,
                    emphasis: Default::default(),
                    toggle: None,
                },
            ],
            anchor: (0, 0),
            screen_size: (0, 0),
        };
        let path = zbus::zvariant::OwnedObjectPath::try_from("/menu").unwrap();
        app.register_menu_popup(
            wid,
            super::super::foreground::MenuPopupMeta {
                service: "org.test".into(),
                menu_path: path,
                tree,
                origin: surfaces::BarSurfaceIdentity::all_screens(),
            },
        );
        wid
    }

    fn menu_tree(anchor: (i32, i32)) -> crate::surface::menu_popup::MenuTree {
        crate::surface::menu_popup::MenuTree {
            items: vec![crate::surface::menu_popup::MenuItem {
                id: "1".into(),
                label: "Open".into(),
                enabled: true,
                visible: true,
                icon_name: None,
                children: vec![],
                is_separator: false,
                emphasis: Default::default(),
                toggle: None,
            }],
            anchor,
            screen_size: (500, 48),
        }
    }

    #[test]
    fn tray_menu_search_config_controls_sni_session_search() {
        let (mut app, _) = App::boot(make_searchable_tray_config(), vec![]);
        let wid = make_popup_wid(&mut app);

        assert!(
            app.foreground
                .menu_session(wid)
                .is_some_and(|session| session.search_enabled())
        );

        let (mut app, _) = App::boot(make_config(), vec![]);
        let wid = make_popup_wid(&mut app);

        assert!(
            app.foreground
                .menu_session(wid)
                .is_some_and(|session| !session.search_enabled())
        );
    }

    #[test]
    fn sni_menu_update_resets_search_and_focus() {
        let (mut app, _) = App::boot(make_searchable_tray_config(), vec![]);
        let wid = test_wid();
        let menu_path = zbus::zvariant::OwnedObjectPath::try_from("/menu").unwrap();
        app.register_menu_popup(
            wid,
            super::super::foreground::MenuPopupMeta {
                service: "org.test".into(),
                menu_path: menu_path.clone(),
                tree: menu_tree((0, 0)),
                origin: surfaces::BarSurfaceIdentity::all_screens(),
            },
        );
        let _ = app.handle_menu_event(messages::MenuEvent::SearchChanged {
            window: wid,
            query: "open".into(),
        });
        let _ = app.update(Message::Surface(messages::SurfaceEvent::FocusMoveNext(wid)));

        let _ = app.handle_menu_event(messages::MenuEvent::Updated {
            service: "org.test".into(),
            menu_path,
            tree: menu_tree((12, 34)),
        });

        let snapshot = app.foreground.menu_snapshot(wid).expect("sni session");
        assert!(snapshot.search_enabled);
        assert_eq!(snapshot.search_query, "");
        assert_eq!(snapshot.focused_index, None);
        assert_eq!(
            app.foreground
                .active_menu_meta_for_window(wid)
                .expect("popup")
                .tree
                .anchor,
            (12, 34)
        );
    }

    #[test]
    fn menu_item_hover_enter_sets_hovered_item() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let wid = make_popup_wid(&mut app);
        let _ = app.update(Message::Menu(messages::MenuEvent::ItemHoverEnter {
            window: wid,
            item_id: "1".into(),
        }));
        assert_eq!(app.foreground.hovered_menu_item(wid).as_deref(), Some("1"));
    }

    #[test]
    fn menu_item_hover_exit_clears_hovered_item() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let wid = make_popup_wid(&mut app);
        let _ = app.update(Message::Menu(messages::MenuEvent::ItemHoverEnter {
            window: wid,
            item_id: "1".into(),
        }));
        let _ = app.update(Message::Menu(messages::MenuEvent::ItemHoverExit(wid)));
        assert_eq!(app.foreground.hovered_menu_item(wid), None);
    }

    #[test]
    fn menu_item_hover_enter_different_popups_are_independent() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let wid_a = make_popup_wid(&mut app);
        let wid_b = make_popup_wid(&mut app);
        let _ = app.update(Message::Menu(messages::MenuEvent::ItemHoverEnter {
            window: wid_a,
            item_id: "1".into(),
        }));
        assert_eq!(app.foreground.hovered_menu_item(wid_b), None);
    }

    #[test]
    fn menu_item_hover_enter_on_second_item_replaces_first_without_exit() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let wid = make_popup_wid(&mut app);
        let _ = app.update(Message::Menu(messages::MenuEvent::ItemHoverEnter {
            window: wid,
            item_id: "1".into(),
        }));
        let _ = app.update(Message::Menu(messages::MenuEvent::ItemHoverEnter {
            window: wid,
            item_id: "2".into(),
        }));
        assert_eq!(app.foreground.hovered_menu_item(wid).as_deref(), Some("2"));
    }

    #[test]
    fn escape_in_popup_fires_menu_closed() {
        let (mut app, _wid) = make_interact_app();
        let menu_path =
            zbus::zvariant::OwnedObjectPath::try_from("/com/canonical/dbusmenu").unwrap();
        let tree = crate::surface::menu_popup::MenuTree {
            items: vec![crate::surface::menu_popup::MenuItem {
                id: "1".into(),
                label: "Open".into(),
                enabled: true,
                visible: true,
                icon_name: None,
                children: vec![],
                is_separator: false,
                emphasis: Default::default(),
                toggle: None,
            }],
            anchor: (0, 0),
            screen_size: (0, 0),
        };
        let popup_wid = iced::window::Id::unique();
        app.register_menu_popup(
            popup_wid,
            super::super::foreground::MenuPopupMeta {
                service: "svc".into(),
                menu_path,
                tree,
                origin: surfaces::BarSurfaceIdentity::all_screens(),
            },
        );
        let _ = app.update(Message::Surface(messages::SurfaceEvent::EscapePressed(
            popup_wid,
        )));
        let _ = app.update(Message::Menu(messages::MenuEvent::Closed));
        assert_eq!(app.foreground.active_menu_window(), None);
    }

    #[test]
    fn popup_focus_loss_fires_menu_closed() {
        let (mut app, _wid) = make_interact_app();
        let popup_wid = make_popup_wid(&mut app);

        let _ = app.update(Message::Surface(messages::SurfaceEvent::BarFocusLost(
            popup_wid,
        )));
        let _ = app.update(Message::Menu(messages::MenuEvent::Closed));

        assert_eq!(app.foreground.active_menu_window(), None);
    }

    #[test]
    fn arrow_down_in_popup_focuses_first_item() {
        let (mut app, _wid) = make_interact_app();
        let menu_path =
            zbus::zvariant::OwnedObjectPath::try_from("/com/canonical/dbusmenu").unwrap();
        let tree = crate::surface::menu_popup::MenuTree {
            items: vec![
                crate::surface::menu_popup::MenuItem {
                    id: "1".into(),
                    label: "Open".into(),
                    enabled: true,
                    visible: true,
                    icon_name: None,
                    children: vec![],
                    is_separator: false,
                    emphasis: Default::default(),
                    toggle: None,
                },
                crate::surface::menu_popup::MenuItem {
                    id: "2".into(),
                    label: "Close".into(),
                    enabled: true,
                    visible: true,
                    icon_name: None,
                    children: vec![],
                    is_separator: false,
                    emphasis: Default::default(),
                    toggle: None,
                },
            ],
            anchor: (0, 0),
            screen_size: (0, 0),
        };
        let popup_wid = iced::window::Id::unique();
        app.register_menu_popup(
            popup_wid,
            super::super::foreground::MenuPopupMeta {
                service: "svc".into(),
                menu_path,
                tree,
                origin: surfaces::BarSurfaceIdentity::all_screens(),
            },
        );
        let _ = app.update(Message::Surface(messages::SurfaceEvent::FocusMoveNext(
            popup_wid,
        )));
        assert_eq!(
            app.foreground.focused_menu_item(popup_wid).as_deref(),
            Some("1")
        );
        let _ = app.update(Message::Surface(messages::SurfaceEvent::FocusMoveNext(
            popup_wid,
        )));
        assert_eq!(
            app.foreground.focused_menu_item(popup_wid).as_deref(),
            Some("2")
        );
        let _ = app.update(Message::Surface(messages::SurfaceEvent::FocusMoveNext(
            popup_wid,
        )));
        assert_eq!(
            app.foreground.focused_menu_item(popup_wid).as_deref(),
            Some("1")
        );
    }

    #[test]
    fn arrow_up_in_popup_wraps_to_last() {
        let (mut app, _wid) = make_interact_app();
        let menu_path =
            zbus::zvariant::OwnedObjectPath::try_from("/com/canonical/dbusmenu").unwrap();
        let tree = crate::surface::menu_popup::MenuTree {
            items: vec![
                crate::surface::menu_popup::MenuItem {
                    id: "1".into(),
                    label: "Open".into(),
                    enabled: true,
                    visible: true,
                    icon_name: None,
                    children: vec![],
                    is_separator: false,
                    emphasis: Default::default(),
                    toggle: None,
                },
                crate::surface::menu_popup::MenuItem {
                    id: "2".into(),
                    label: "Close".into(),
                    enabled: true,
                    visible: true,
                    icon_name: None,
                    children: vec![],
                    is_separator: false,
                    emphasis: Default::default(),
                    toggle: None,
                },
            ],
            anchor: (0, 0),
            screen_size: (0, 0),
        };
        let popup_wid = iced::window::Id::unique();
        app.register_menu_popup(
            popup_wid,
            super::super::foreground::MenuPopupMeta {
                service: "svc".into(),
                menu_path,
                tree,
                origin: surfaces::BarSurfaceIdentity::all_screens(),
            },
        );
        let _ = app.update(Message::Surface(messages::SurfaceEvent::FocusMovePrev(
            popup_wid,
        )));
        assert_eq!(
            app.foreground.focused_menu_item(popup_wid).as_deref(),
            Some("2")
        );
    }

    #[test]
    fn popup_skips_separators_and_disabled_items() {
        let (mut app, _wid) = make_interact_app();
        let menu_path =
            zbus::zvariant::OwnedObjectPath::try_from("/com/canonical/dbusmenu").unwrap();
        let tree = crate::surface::menu_popup::MenuTree {
            items: vec![
                crate::surface::menu_popup::MenuItem {
                    id: "1".into(),
                    label: "Open".into(),
                    enabled: true,
                    visible: true,
                    icon_name: None,
                    children: vec![],
                    is_separator: false,
                    emphasis: Default::default(),
                    toggle: None,
                },
                crate::surface::menu_popup::MenuItem {
                    id: "0".into(),
                    label: String::new(),
                    enabled: false,
                    visible: true,
                    icon_name: None,
                    children: vec![],
                    is_separator: true,
                    emphasis: Default::default(),
                    toggle: None,
                },
                crate::surface::menu_popup::MenuItem {
                    id: "3".into(),
                    label: "Disabled".into(),
                    enabled: false,
                    visible: true,
                    icon_name: None,
                    children: vec![],
                    is_separator: false,
                    emphasis: Default::default(),
                    toggle: None,
                },
                crate::surface::menu_popup::MenuItem {
                    id: "4".into(),
                    label: "Close".into(),
                    enabled: true,
                    visible: true,
                    icon_name: None,
                    children: vec![],
                    is_separator: false,
                    emphasis: Default::default(),
                    toggle: None,
                },
            ],
            anchor: (0, 0),
            screen_size: (0, 0),
        };
        let popup_wid = iced::window::Id::unique();
        app.register_menu_popup(
            popup_wid,
            super::super::foreground::MenuPopupMeta {
                service: "svc".into(),
                menu_path,
                tree,
                origin: surfaces::BarSurfaceIdentity::all_screens(),
            },
        );
        let _ = app.update(Message::Surface(messages::SurfaceEvent::FocusMoveNext(
            popup_wid,
        )));
        assert_eq!(
            app.foreground.focused_menu_item(popup_wid).as_deref(),
            Some("1")
        );
        let _ = app.update(Message::Surface(messages::SurfaceEvent::FocusMoveNext(
            popup_wid,
        )));
        assert_eq!(
            app.foreground.focused_menu_item(popup_wid).as_deref(),
            Some("4")
        );
    }

    #[test]
    fn menu_closed_clears_bar_focus_on_all_surfaces() {
        let (mut app, wid) = make_interact_app();
        let _ = app.update(Message::Surface(messages::SurfaceEvent::BarFocusGained(
            wid,
        )));
        assert!(app.surfaces[&wid].focused_module.is_some());
        let menu_path =
            zbus::zvariant::OwnedObjectPath::try_from("/com/canonical/dbusmenu").unwrap();
        let tree = crate::surface::menu_popup::MenuTree {
            items: vec![],
            anchor: (0, 0),
            screen_size: (0, 0),
        };
        let popup_wid = iced::window::Id::unique();
        app.register_menu_popup(
            popup_wid,
            super::super::foreground::MenuPopupMeta {
                service: "svc".into(),
                menu_path,
                tree,
                origin: surfaces::BarSurfaceIdentity::all_screens(),
            },
        );
        let _ = app.update(Message::Menu(messages::MenuEvent::Closed));
        assert!(app.surfaces[&wid].focused_module.is_none());
        assert!(!app.surfaces[&wid].module_activated);
        assert_eq!(app.foreground.active_menu_window(), None);
        assert!(app.foreground.menu_session(popup_wid).is_none());
    }

    #[test]
    fn close_active_menu_removes_popup_and_focus_maps() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let wid = make_popup_wid(&mut app);
        let _ = app.update(Message::Menu(messages::MenuEvent::ItemHoverEnter {
            window: wid,
            item_id: "1".into(),
        }));
        let _ = app.update(Message::Surface(messages::SurfaceEvent::FocusMoveNext(wid)));

        let tasks = app.close_active_menu();

        assert_eq!(app.foreground.active_menu_window(), None);
        assert!(app.foreground.menu_session(wid).is_none());
        assert_eq!(tasks.len(), 1);
    }

    #[test]
    fn opening_menu_while_menu_is_open_waits_for_old_window_closed() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let old_wid = make_popup_wid(&mut app);
        let new_path = zbus::zvariant::OwnedObjectPath::try_from("/new_menu").unwrap();

        let _ = app.open_menu_popup("org.next".into(), new_path, menu_tree((24, 12)), test_wid());

        assert!(app.foreground.is_menu_window(old_wid));
        assert_eq!(app.foreground.active_menu_window(), None);
    }

    #[test]
    fn pending_menu_opens_after_old_menu_window_closed() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let old_wid = make_popup_wid(&mut app);
        let new_path = zbus::zvariant::OwnedObjectPath::try_from("/new_menu").unwrap();

        let _ = app.open_menu_popup(
            "org.next".into(),
            new_path.clone(),
            menu_tree((24, 12)),
            test_wid(),
        );
        let _ = app.update(Message::Surface(messages::SurfaceEvent::WindowClosed(
            old_wid,
        )));

        let popup = app
            .foreground
            .active_menu_meta()
            .expect("pending popup should open");
        assert_eq!(popup.service, "org.next");
        assert_eq!(popup.menu_path, new_path);
    }

    #[test]
    fn menu_tree_update_replaces_existing_popup_without_reopening() {
        let (mut app, _) = App::boot(make_config(), vec![]);
        let wid = make_popup_wid(&mut app);
        let menu_path = zbus::zvariant::OwnedObjectPath::try_from("/menu").unwrap();
        let tree = crate::surface::menu_popup::MenuTree {
            items: vec![crate::surface::menu_popup::MenuItem {
                id: "2".into(),
                label: "Updated".into(),
                enabled: true,
                visible: true,
                icon_name: None,
                children: vec![],
                is_separator: false,
                emphasis: Default::default(),
                toggle: None,
            }],
            anchor: (12, 34),
            screen_size: (500, 48),
        };

        let task = app.handle_menu_event(messages::MenuEvent::Updated {
            service: "org.test".into(),
            menu_path,
            tree,
        });

        let popup = app
            .foreground
            .active_menu_meta_for_window(wid)
            .expect("popup should stay open");
        assert_eq!(popup.tree.items[0].label, "Updated");
        assert_eq!(popup.tree.anchor, (12, 34));
        let _ = task;
    }

    #[test]
    fn bottom_edge_menu_popup_opens_above_parent_bar() {
        let tree = crate::surface::menu_popup::MenuTree {
            items: vec![crate::surface::menu_popup::MenuItem {
                id: "1".into(),
                label: "Open".into(),
                enabled: true,
                visible: true,
                icon_name: None,
                children: vec![],
                is_separator: false,
                emphasis: Default::default(),
                toggle: None,
            }],
            anchor: (490, 30),
            screen_size: (500, 48),
        };
        let settings = super::menu_popup_window_settings(&crate::config::Edge::Bottom, 48, &tree);

        let (width, height) = crate::surface::menu_popup::popup_size(&tree);
        assert_eq!(settings.size, PixelSize::px(width, height));
        assert_eq!(
            settings.placement,
            iced_exwlshell::reexport::PopupPlacement::Position(Position::new(
                350,
                -(height as i32)
            )),
        );
    }

    #[test]
    fn top_edge_menu_popup_uses_shared_placement_clamping() {
        let tree = crate::surface::menu_popup::MenuTree {
            items: vec![crate::surface::menu_popup::MenuItem {
                id: "1".into(),
                label: "Open".into(),
                enabled: true,
                visible: true,
                icon_name: None,
                children: vec![],
                is_separator: false,
                emphasis: Default::default(),
                toggle: None,
            }],
            anchor: (490, 30),
            screen_size: (500, 48),
        };
        let settings = super::menu_popup_window_settings(&crate::config::Edge::Top, 48, &tree);

        let (width, height) = crate::surface::menu_popup::popup_size(&tree);
        assert_eq!(settings.size, PixelSize::px(width, height));
        assert_eq!(
            settings.placement,
            iced_exwlshell::reexport::PopupPlacement::Position(Position::new(350, 48)),
        );
    }
}
