//! Readers found in PipeWire's graph, on a thread that owns the connection.
use super::{Kind, Reader, Recording};
use pipewire as pw;
use pw::{
    client::{Client, ClientChangeMask, ClientListener},
    node::{Node, NodeChangeMask, NodeListener, NodeState},
    spa::utils::dict::DictRef,
    types::ObjectType,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Duration,
};
use tokio::sync::watch;

const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(60);

/// The recordings in progress; dropping it ends the observer.
pub struct Watch {
    recordings: watch::Receiver<Vec<Recording>>,
    stop: pw::channel::Sender<()>,
}

impl std::ops::Deref for Watch {
    type Target = watch::Receiver<Vec<Recording>>;
    fn deref(&self) -> &Self::Target {
        &self.recordings
    }
}
impl std::ops::DerefMut for Watch {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.recordings
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

/// Follow PipeWire, waiting for it when it is not running.
pub fn watch() -> Watch {
    let (sender, recordings) = watch::channel(Vec::new());
    let (stop, stopped) = pw::channel::channel();
    let thread = std::thread::Builder::new().name("recording-watch".into());
    // Without a thread the sender is dropped, which ends the watch.
    let _ = thread.spawn(move || {
        if let Err(error) = run(&sender, stopped) {
            eprintln!("level=warn component=recording event=unavailable error={error}");
        }
    });
    Watch { recordings, stop }
}

fn run(
    sender: &watch::Sender<Vec<Recording>>,
    stop: pw::channel::Receiver<()>,
) -> Result<(), pw::Error> {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(pw::init);
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let stopped = Rc::new(Cell::new(false));
    let _stop = stop.attach(mainloop.loop_(), {
        let (mainloop, stopped) = (mainloop.clone(), stopped.clone());
        move |()| {
            stopped.set(true);
            mainloop.quit();
        }
    });
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let timer = mainloop.loop_().add_timer({
        let mainloop = mainloop.clone();
        move |_| mainloop.quit()
    });
    let mut retry = FIRST_RETRY;
    while !stopped.get() {
        if let Ok(core) = context.connect_rc(None) {
            retry = FIRST_RETRY;
            follow(&mainloop, &core, sender)?;
            sender.send_replace(Vec::new());
        }
        if !stopped.get() {
            timer.update_timer(Some(retry), None).into_result().ok();
            mainloop.run();
            retry = (retry * 2).min(LAST_RETRY);
        }
    }
    Ok(())
}

/// Report changes until the connection or the main loop ends.
fn follow(
    mainloop: &pw::main_loop::MainLoopRc,
    core: &pw::core::CoreRc,
    sender: &watch::Sender<Vec<Recording>>,
) -> Result<(), pw::Error> {
    let registry = core.get_registry_rc()?;
    let graph = Rc::new(RefCell::new(Graph::default()));
    // Bound objects report their properties and state while they are held.
    let bound: Rc<RefCell<HashMap<u32, Bound>>> = Rc::default();
    let changed = {
        let sender = sender.clone();
        Rc::new(move |graph: &Graph| {
            let found = graph.recordings();
            sender.send_if_modified(|current| {
                let changed = *current != found;
                *current = found;
                changed
            });
        })
    };
    let _core = core
        .add_listener_local()
        .error({
            let mainloop = mainloop.clone();
            move |id, _, _, _| {
                // Errors of other objects concern one node that just went away.
                if id == pw::core::PW_ID_CORE {
                    mainloop.quit();
                }
            }
        })
        .register();
    let _registry = registry
        .add_listener_local()
        .global({
            let (registry, graph, bound, changed) = (
                registry.clone(),
                graph.clone(),
                bound.clone(),
                changed.clone(),
            );
            move |global| {
                let Some(props) = global.props else { return };
                let id = global.id;
                match global.type_ {
                    ObjectType::Node => {
                        let node = GraphNode::new(props);
                        let reads = node.reads;
                        graph.borrow_mut().nodes.insert(id, node);
                        if !reads {
                            return;
                        }
                        let Ok(proxy) = registry.bind::<Node, _>(global) else {
                            return;
                        };
                        let (graph, changed) = (graph.clone(), changed.clone());
                        let listener = proxy
                            .add_listener_local()
                            .info(move |info| {
                                let mut graph = graph.borrow_mut();
                                if let Some(node) = graph.nodes.get_mut(&id) {
                                    node.running = matches!(info.state(), NodeState::Running);
                                    // Unchanged properties arrive empty.
                                    if info.change_mask().contains(NodeChangeMask::PROPS)
                                        && let Some(props) = info.props()
                                    {
                                        node.update(props);
                                    }
                                }
                                changed(&graph);
                            })
                            .register();
                        bound.borrow_mut().insert(id, Bound::Node(proxy, listener));
                    }
                    ObjectType::Client => {
                        graph.borrow_mut().clients.insert(id, Names::new(props));
                        let Ok(proxy) = registry.bind::<Client, _>(global) else {
                            return;
                        };
                        let (graph, changed) = (graph.clone(), changed.clone());
                        let listener = proxy
                            .add_listener_local()
                            .info(move |info| {
                                let mut graph = graph.borrow_mut();
                                if info.change_mask().contains(ClientChangeMask::PROPS)
                                    && let Some(props) = info.props()
                                {
                                    graph.clients.insert(id, Names::new(props));
                                }
                                changed(&graph);
                            })
                            .register();
                        bound
                            .borrow_mut()
                            .insert(id, Bound::Client(proxy, listener));
                    }
                    ObjectType::Link => {
                        if let (Some(source), Some(reader)) = (
                            number(props, "link.output.node"),
                            number(props, "link.input.node"),
                        ) {
                            graph.borrow_mut().links.insert(id, (source, reader));
                            changed(&graph.borrow());
                        }
                    }
                    _ => {}
                }
            }
        })
        .global_remove(move |id| {
            bound.borrow_mut().remove(&id);
            let mut graph = graph.borrow_mut();
            graph.nodes.remove(&id);
            graph.clients.remove(&id);
            graph.links.remove(&id);
            changed(&graph);
        })
        .register();
    mainloop.run();
    Ok(())
}

/// A proxy and its listener, dropped together.
#[allow(dead_code, reason = "held for their callbacks")]
enum Bound {
    Node(Node, NodeListener),
    Client(Client, ClientListener),
}

fn text(props: &DictRef, key: &str) -> Option<String> {
    props
        .get(key)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn number(props: &DictRef, key: &str) -> Option<u32> {
    props.get(key)?.parse().ok()
}

/// How a node or its client names the application.
#[derive(Clone, Debug, Default)]
struct Names {
    name: Option<String>,
    /// The ID a sandbox proves, then those the application states.
    ids: Vec<String>,
}

impl Names {
    fn new(props: &DictRef) -> Self {
        Self {
            name: text(props, "application.name"),
            ids: [
                "pipewire.access.portal.app_id",
                "application.id",
                "application.process.binary",
                "application.icon-name",
            ]
            .into_iter()
            .filter_map(|key| text(props, key))
            .collect(),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct GraphNode {
    class: String,
    camera: bool,
    /// A stream that takes sound or pictures.
    reads: bool,
    /// A level meter, or a filter whose own readers count instead.
    passes: bool,
    running: bool,
    client: Option<u32>,
    names: Names,
    node_name: Option<String>,
}

impl GraphNode {
    fn new(props: &DictRef) -> Self {
        let mut node = Self::default();
        node.update(props);
        node
    }
    fn update(&mut self, props: &DictRef) {
        self.class = text(props, "media.class").unwrap_or_default();
        self.camera = props.get("media.role") == Some("Camera");
        self.reads = self.class.starts_with("Stream/Input/");
        self.passes =
            props.get("stream.monitor") == Some("true") || props.get("node.link-group").is_some();
        self.client = number(props, "client.id");
        self.names = Names::new(props);
        self.node_name = text(props, "node.name");
    }
    /// What reading this node records.
    fn records(&self) -> Option<Kind> {
        if self.class.starts_with("Audio/Source") || self.class.starts_with("Audio/Duplex") {
            Some(Kind::Microphone)
        } else if self.class.starts_with("Audio/") || self.class.starts_with("Stream/Output/Audio")
        {
            None
        } else if self.camera {
            Some(Kind::Camera)
        } else if self.class.ends_with("/Video") || self.class.starts_with("Video/Source") {
            Some(Kind::Screen)
        } else {
            None
        }
    }
}

#[derive(Default)]
struct Graph {
    nodes: HashMap<u32, GraphNode>,
    clients: HashMap<u32, Names>,
    /// From the source node to the reading node.
    links: HashMap<u32, (u32, u32)>,
}

impl Graph {
    fn recordings(&self) -> Vec<Recording> {
        let mut found: Vec<_> = self
            .links
            .values()
            .filter_map(|&(source, reader)| {
                let node = self.nodes.get(&reader)?;
                let kind = self.nodes.get(&source)?.records()?;
                (node.reads && node.running && !node.passes).then(|| Recording {
                    kind,
                    reader: self.reader(node),
                    source: Some(source),
                })
            })
            .collect();
        found.sort();
        found.dedup();
        found
    }

    fn reader(&self, node: &GraphNode) -> Reader {
        let client = node.client.and_then(|id| self.clients.get(&id));
        // The client's ID may come from its sandbox, so it goes first.
        let mut ids: Vec<String> = Vec::new();
        for id in client
            .iter()
            .flat_map(|names| &names.ids)
            .chain(&node.names.ids)
        {
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        }
        let application = node
            .names
            .name
            .clone()
            .or_else(|| client?.name.clone())
            .or_else(|| ids.first().cloned())
            .or_else(|| node.node_name.clone())
            .unwrap_or_default();
        Reader { application, ids }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pw::properties::properties;

    fn graph() -> Graph {
        let mut graph = Graph::default();
        for (id, props) in [
            (
                1,
                properties! {"media.class" => "Audio/Source", "node.name" => "mic"},
            ),
            (
                2,
                properties! {"media.class" => "Audio/Sink", "node.name" => "speakers"},
            ),
            (
                3,
                properties! {"media.class" => "Video/Source", "media.role" => "Camera"},
            ),
            (
                4,
                properties! {"media.class" => "Stream/Output/Video", "node.name" => "niri"},
            ),
            (
                10,
                properties! {"media.class" => "Stream/Input/Audio", "client.id" => "50",
                "application.name" => "Firefox", "application.process.binary" => "firefox"},
            ),
            (
                11,
                properties! {"media.class" => "Stream/Input/Audio",
                "application.name" => "Mixer", "stream.monitor" => "true"},
            ),
            (
                12,
                properties! {"media.class" => "Stream/Input/Video", "client.id" => "51"},
            ),
        ] {
            let mut node = GraphNode::new(props.dict());
            node.running = true;
            graph.nodes.insert(id, node);
        }
        graph.clients.insert(
            50,
            Names::new(
                properties! {"pipewire.access.portal.app_id" => "org.mozilla.firefox",
                "application.name" => "pulse client"}
                .dict(),
            ),
        );
        graph.clients.insert(
            51,
            Names::new(properties! {"application.name" => "OBS Studio", "application.process.binary" => "obs"}.dict()),
        );
        graph
    }

    fn found(graph: &Graph) -> Vec<(Kind, String)> {
        graph
            .recordings()
            .into_iter()
            .map(|found| (found.kind, found.application.clone()))
            .collect()
    }

    #[test]
    fn readers_of_microphones_cameras_and_screens_count_while_they_run() {
        let mut graph = graph();
        graph.links.extend([
            (20, (1, 10)),
            // Both channels of one stream.
            (21, (1, 10)),
            (22, (4, 12)),
            (23, (3, 12)),
        ]);
        assert_eq!(
            found(&graph),
            [
                (Kind::Screen, "OBS Studio".into()),
                (Kind::Camera, "OBS Studio".into()),
                (Kind::Microphone, "Firefox".into()),
            ]
        );
        let microphone = graph.recordings().pop().unwrap();
        assert_eq!(microphone.ids, ["org.mozilla.firefox", "firefox"]);
        assert_eq!(microphone.source, Some(1));
        graph.nodes.get_mut(&10).unwrap().running = false;
        assert!(
            !found(&graph)
                .iter()
                .any(|(kind, _)| *kind == Kind::Microphone)
        );
    }

    #[test]
    fn meters_and_recordings_of_the_speakers_do_not_count() {
        let mut graph = graph();
        graph.links.extend([(20, (1, 11)), (21, (2, 10))]);
        assert_eq!(found(&graph), []);
    }
}
