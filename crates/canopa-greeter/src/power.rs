//! Unprivileged logind power requests. Policy is queried again after confirmation.
use std::time::Duration;
use zbus::{Connection, Proxy};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Suspend,
    Shutdown,
    Restart,
}
impl Action {
    /// In the order the power options show them.
    pub const ALL: [Self; 3] = [Self::Suspend, Self::Shutdown, Self::Restart];

    pub fn label(self) -> String {
        match self {
            Self::Suspend => fl!("greeter-suspend"),
            Self::Shutdown => fl!("greeter-shut-down"),
            Self::Restart => fl!("greeter-restart"),
        }
    }
    /// The confirmation button.
    pub fn confirm_label(self) -> String {
        self.label()
    }
    /// Whether it ends the sessions of people who are logged in.
    pub fn ends_sessions(self) -> bool {
        self != Self::Suspend
    }
    /// The confirmation's heading: the question itself.
    pub fn question(self) -> String {
        match self {
            Self::Suspend => self.label(),
            Self::Shutdown => fl!("greeter-shut-down-question"),
            Self::Restart => fl!("greeter-restart-question"),
        }
    }
    /// The question asked before the action.
    pub fn warning(self) -> String {
        match self {
            Self::Suspend => String::new(),
            Self::Shutdown => fl!("greeter-shut-down-warning"),
            Self::Restart => fl!("greeter-restart-warning"),
        }
    }
    /// While the system carries it out.
    pub fn pending(self) -> String {
        match self {
            Self::Suspend => fl!("greeter-suspending"),
            Self::Shutdown => fl!("greeter-shutting-down"),
            Self::Restart => fl!("greeter-restarting"),
        }
    }
    /// When the system did not.
    pub fn failed(self) -> String {
        match self {
            Self::Suspend => fl!("greeter-suspend-failed"),
            Self::Shutdown => fl!("greeter-shut-down-failed"),
            Self::Restart => fl!("greeter-restart-failed"),
        }
    }
    fn can(self) -> &'static str {
        match self {
            Self::Suspend => "CanSuspend",
            Self::Shutdown => "CanPowerOff",
            Self::Restart => "CanReboot",
        }
    }
    fn method(self) -> &'static str {
        match self {
            Self::Suspend => "Suspend",
            Self::Shutdown => "PowerOff",
            Self::Restart => "Reboot",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub suspend: bool,
    pub shutdown: bool,
    pub restart: bool,
    /// Someone is logged in and could lose work, so stopping asks first.
    pub sessions: bool,
}
impl Capabilities {
    pub fn allows(self, action: Action) -> bool {
        match action {
            Action::Suspend => self.suspend,
            Action::Shutdown => self.shutdown,
            Action::Restart => self.restart,
        }
    }
    pub fn any(self) -> bool {
        Action::ALL.into_iter().any(|action| self.allows(action))
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Menu {
    #[default]
    Closed,
    Choose(Action),
    Confirm(Action),
    Pending(Action),
}
pub enum Update {
    Capabilities(Capabilities),
    Finished(bool),
}
pub struct Worker {
    commands: tokio::sync::mpsc::Sender<Action>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}
async fn manager(connection: &Connection) -> zbus::Result<Proxy<'_>> {
    Proxy::new(
        connection,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await
}
async fn allowed(manager: &Proxy<'_>, action: Action) -> bool {
    // A login screen has no authenticated administrator identity. A "challenge"
    // result is unavailable here; logind still checks policy on the actual call.
    tokio::time::timeout(
        Duration::from_secs(2),
        manager.call::<_, _, String>(action.can(), &()),
    )
    .await
    .is_ok_and(|r| r.is_ok_and(|s| s == "yes"))
}
/// Whether a person, not a system account such as the greeter's, is logged in.
/// Without an answer, assume so.
async fn sessions(manager: &Proxy<'_>) -> bool {
    type Users = Vec<(u32, String, zbus::zvariant::OwnedObjectPath)>;
    let users = tokio::time::timeout(
        Duration::from_secs(2),
        manager.call::<_, _, Users>("ListUsers", &()),
    )
    .await;
    match users {
        Ok(Ok(users)) => users.iter().any(|(uid, ..)| (1000..65534).contains(uid)),
        _ => true,
    }
}
impl Worker {
    pub fn start(mut notify: impl FnMut(Update) + Send + 'static) -> Self {
        let (commands, mut requests) = tokio::sync::mpsc::channel::<Action>(1);
        let (stop, mut stopped) = tokio::sync::oneshot::channel();
        let thread = std::thread::spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            runtime.block_on(async {
                use futures_util::StreamExt;
                loop {
                    let connected=tokio::select! {_=&mut stopped=>return,result=Connection::system()=>result};
                    let Ok(connection)=connected else {
                        notify(Update::Capabilities(Default::default()));
                        tokio::select! {_=&mut stopped=>return,_=tokio::time::sleep(Duration::from_secs(5))=>continue}
                    };
                    let rule=zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).sender("org.freedesktop.login1").unwrap().path_namespace("/org/freedesktop/login1").unwrap().build();
                    let Ok(mut changes)=zbus::MessageStream::for_match_rule(rule,&connection,Some(64)).await else{return;};
                    let Ok(manager)=manager(&connection).await else{return;};
                    let mut last=None;
                    loop {
                        let capabilities=tokio::select! {_=&mut stopped=>return,result=async {
                            Capabilities{suspend:allowed(&manager,Action::Suspend).await,shutdown:allowed(&manager,Action::Shutdown).await,restart:allowed(&manager,Action::Restart).await,sessions:sessions(&manager).await}
                        }=>result};
                        if last!=Some(capabilities) {notify(Update::Capabilities(capabilities));last=Some(capabilities);}
                        tokio::select! {biased;
                            _=&mut stopped=>return,
                            action=requests.recv()=>{
                                let Some(action)=action else{return;};
                                let permitted=allowed(&manager,action).await;
                                let success=if permitted {
                                    tokio::select! {_=&mut stopped=>return,result=tokio::time::timeout(Duration::from_secs(5),manager.call::<_,_,()>(action.method(),&(false,)))=>result.is_ok_and(|r|r.is_ok())}
                                }else{false};
                                notify(Update::Finished(success));
                            },
                            changed=changes.next()=>if changed.is_none() {break;},
                        }
                    }
                }
            });
        });
        Self {
            commands,
            stop: Some(stop),
            thread: Some(thread),
        }
    }
    pub fn request(&self, action: Action) -> bool {
        self.commands.try_send(action).is_ok()
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
