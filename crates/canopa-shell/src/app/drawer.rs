use iced::Task;
use iced_exwlshell::actions::RegionActionCB;

use super::{App, Message};
use crate::surface::bar_geometry::BarGeometry;

impl App {
    /// Grow the surface around the bar, leaving its exclusive zone unchanged.
    /// Only the visible strip receives input; the drawer has its own surface.
    pub(super) fn set_drawer_bar_width(
        &mut self,
        window: iced::window::Id,
        width: u32,
    ) -> Task<Message> {
        let Some(surface) = self.surface(window) else {
            return Task::none();
        };
        if surface.drawer_width == width {
            return Task::none();
        }
        let bar = self.bar_for_window(window);
        let anchor = bar.edge.anchor();
        let size = super::layer_shell_message::layer_size(BarGeometry::host_size(bar, width));
        self.surface_mut(window).drawer_width = width;
        Task::done(Message::LayoutChange {
            id: window,
            anchor,
            size,
        })
        .chain(self.drawer_bar_input_region(window))
    }

    pub(super) fn drawer_bar_input_region(&self, window: iced::window::Id) -> Task<Message> {
        let Some(surface) = self.surface(window) else {
            return Task::none();
        };
        let bar = self.bar_for_window(window);
        let geometry = BarGeometry::resolve(bar, surface.screen_size, surface.drawer_width);
        let style = self
            .config
            .appearance
            .style(canopa_theme::UiKind::Bar)
            .apply(bar.ui);
        let host = surface.screen_size;
        let auto_hides = bar.visibility == crate::config::BarVisibility::AutoHide;
        let rectangles = if auto_hides && surface.edge_strip_input {
            // Hidden: only a thin strip on the screen edge wakes the bar.
            vec![geometry.edge_strip(&bar.edge, host, crate::surface::auto_hide::EDGE_STRIP)]
        } else {
            let mut rectangles = geometry.input_rectangles(style.radius);
            if auto_hides {
                rectangles.extend(geometry.edge_band(&bar.edge, host));
                rectangles.push(geometry.edge_strip(
                    &bar.edge,
                    host,
                    crate::surface::auto_hide::EDGE_STRIP,
                ));
            }
            rectangles
        };
        Task::done(Message::SetInputRegion {
            id: window,
            // Each request starts from an empty region.
            callback: RegionActionCB::new(move |region| {
                for &(x, y, width, height) in &rectangles {
                    // Fails only once the surface is gone.
                    let _ = region.add(x, y, width, height);
                }
            }),
        })
    }

    /// Derive cleanup from the current foreground, so a stale close event cannot
    /// return a bar to the edge while a newer drawer still belongs to it.
    pub(super) fn restore_inactive_drawer_bars(&mut self) -> Vec<Task<Message>> {
        let origin = self
            .foreground
            .active_panel_tree()
            .map(|tree| tree.origin_window);
        let restore: Vec<_> = self
            .surfaces
            .keys()
            .copied()
            .filter(|window| {
                Some(*window) != origin && self.surface(*window).is_some_and(|s| s.drawer_width > 0)
            })
            .collect();
        restore
            .into_iter()
            .map(|window| self.set_drawer_bar_width(window, 0))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Edge;
    use crate::config::{Config, DrawerMode, PanelPresentation};
    use crate::surface::panel::{PanelContent, PanelOrigin};

    fn open(app: &mut App, origin: iced::window::Id, content: PanelContent) {
        let _ = app.update(Message::Panel(super::super::messages::PanelEvent::Open {
            origin_window: origin,
            origin: PanelOrigin::Bar,
            content,
            anchor: None,
        }));
    }

    #[test]
    fn pushed_bar_tracks_replacement_origin_and_current_window_close() {
        for edge in [Edge::Left, Edge::Right] {
            let mut config = Config::default();
            config.bars[0].edge = edge;
            config.bars[0].panel.presentation = PanelPresentation::Drawer;
            config.bars[0].panel.drawer_mode = DrawerMode::PushBar;
            config.bars[0].panel.width = Some(280);
            let (mut app, _) = App::boot(config, vec![]);
            let first = iced::window::Id::unique();
            let second = iced::window::Id::unique();
            for window in [first, second] {
                app.surface_mut(window).bar_name = "main".into();
                app.surface_mut(window).screen_size = (48, 800);
            }
            open(&mut app, first, PanelContent::BarPanel);
            assert_eq!(app.surface(first).unwrap().drawer_width, 280);
            assert_eq!(app.surface(second).unwrap().drawer_width, 0);
            let stale = app.foreground.active_panel_window().unwrap();

            open(
                &mut app,
                first,
                PanelContent::ModulePanel(crate::modules::ModuleId::new("clock")),
            );
            let _ =
                app.handle_surface_event(super::super::messages::SurfaceEvent::WindowClosed(stale));
            assert_eq!(app.surface(first).unwrap().drawer_width, 280);

            open(&mut app, second, PanelContent::BarPanel);
            assert_eq!(app.surface(first).unwrap().drawer_width, 0);
            assert_eq!(app.surface(second).unwrap().drawer_width, 280);
            let current = app.foreground.active_panel_window().unwrap();
            let _ = app
                .handle_surface_event(super::super::messages::SurfaceEvent::WindowClosed(current));
            assert_eq!(app.surface(second).unwrap().drawer_width, 0);

            open(&mut app, first, PanelContent::BarPanel);
            let _ = app.close_active_panel();
            assert_eq!(app.surface(first).unwrap().drawer_width, 0);
        }
    }
}
