//! A dialog's view published on the private accessibility bus of a test.
use canopa_ui::accessibility::testing::{self, Accessible};
use canopa_ui::accessibility::{Bridge, Event, Harness, Message};
use iced::{Element, Size, advanced::renderer::Headless};
use std::time::Duration;

pub(crate) struct Native<M> {
    connection: zbus::Connection,
    bridge: Bridge<M>,
    renderer: iced::Renderer,
    /// The window's current title; a view may change it.
    pub(crate) title: String,
    size: Size,
}

impl<M: Message + Clone + Send + 'static> Native<M> {
    /// Open the window `key` and wait until the bus reader is served.
    pub(crate) async fn open(key: &'static str, title: &str, size: Size) -> Self {
        let connection = testing::connect().await;
        let mut bridge = Bridge::new("portal-test");
        bridge.open(key, title, None);
        bridge.set_window_focused(key, true);
        assert!(matches!(next(&bridge).await, Event::Activated));
        let renderer =
            iced::Renderer::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some("tiny-skia"))
                .await
                .unwrap();
        Self {
            connection,
            bridge,
            renderer,
            title: title.into(),
            size,
        }
    }

    pub(crate) async fn publish(&mut self, view: Element<'_, M>) {
        let snapshot = Harness::new(view, &self.renderer, self.size).collect();
        self.bridge.publish_snapshot(&snapshot);
        let window = testing::named(&self.connection, &self.title).await;
        if std::env::var_os("CANOPA_ACCESSIBILITY_DUMP").is_some() {
            testing::dump(&window).await;
        }
    }

    pub(crate) async fn find(&self, name: &str, role: &str) -> Accessible {
        testing::named_role(&self.connection, name, role).await
    }

    /// Activate a control and return the message it sends.
    pub(crate) async fn click(&self, name: &str, role: &str) -> M {
        assert!(self.find(name, role).await.do_action(0).await);
        loop {
            if let Event::Action(message) = next(&self.bridge).await {
                return *message;
            }
        }
    }

    pub(crate) async fn close(self) {
        drop(self.bridge);
        testing::gone(&self.connection, &self.title).await;
    }
}

async fn next<M: Message>(bridge: &Bridge<M>) -> Event<M> {
    tokio::time::timeout(Duration::from_secs(5), bridge.next_event())
        .await
        .expect("no accessibility event")
        .expect("bridge closed")
}
