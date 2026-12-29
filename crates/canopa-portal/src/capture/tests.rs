use super::*;
use tokio::{io::AsyncReadExt, net::UnixListener};

#[test]
fn display_resolution_does_not_guess_or_reuse_an_inherited_connection() {
    let absolute = || Some(PathBuf::from("/private/wayland-1"));
    let relative = || Some(PathBuf::from("wayland-1"));
    let runtime = || Some(PathBuf::from("/private"));
    assert_eq!(display_socket(absolute(), None, false), absolute());
    assert_eq!(display_socket(relative(), runtime(), false), absolute());
    assert_eq!(display_socket(None, runtime(), false), None);
    assert_eq!(display_socket(relative(), None, false), None);
    assert_eq!(
        display_socket(relative(), Some("relative".into()), false),
        None
    );
    assert_eq!(display_socket(Some("".into()), runtime(), false), None);
    assert_eq!(display_socket(absolute(), runtime(), true), None);
}

async fn wait_slots(captures: &Captures) {
    tokio::time::timeout(Duration::from_secs(2), async {
        while captures.slots.available_permits() != 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("cancelled worker must retire");
}

#[tokio::test]
async fn stalled_wayland_handshake_is_cancellable_and_admission_survives_future_drop() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("display");
    let listener = UnixListener::bind(&path).unwrap();
    let captures = Captures::new(Some(path));
    let (sender, cancelled) = watch::channel(false);
    let first = tokio::spawn({
        let captures = captures.clone();
        let cancelled = cancelled.clone();
        async move { captures.capture(cancelled).await }
    });
    let second = tokio::spawn({
        let captures = captures.clone();
        let cancelled = cancelled.clone();
        async move { captures.capture(cancelled).await }
    });
    let mut streams = Vec::new();
    for _ in 0..2 {
        let (mut stream, _) = tokio::time::timeout(Duration::from_secs(2), listener.accept())
            .await
            .unwrap()
            .unwrap();
        let mut request = [0; 8];
        tokio::time::timeout(Duration::from_secs(2), stream.read_exact(&mut request))
            .await
            .unwrap()
            .unwrap();
        streams.push(stream);
    }
    tokio::time::timeout(Duration::from_secs(1), async {
        while captures.slots.available_permits() > 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        captures.capture(cancelled).await.err().unwrap().to_string(),
        "Screenshot busy"
    );
    first.abort();
    sender.send(true).unwrap();
    assert!(second.await.unwrap().is_err());
    wait_slots(&captures).await;
    drop((listener, streams));
}

#[tokio::test]
async fn stalled_handshake_deadline_and_disconnected_compositor_release_admission() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("display");
    let listener = UnixListener::bind(&path).unwrap();
    let mut captures = Captures::new(Some(path));
    captures.deadline = Duration::from_millis(500);
    let (_sender, cancelled) = watch::channel(false);
    let task = tokio::spawn({
        let captures = captures.clone();
        let cancelled = cancelled.clone();
        async move { captures.capture(cancelled).await }
    });
    let (stream, _) = tokio::time::timeout(Duration::from_secs(2), listener.accept())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        task.await.unwrap().err().unwrap().to_string(),
        "Screenshot timed out"
    );
    wait_slots(&captures).await;
    drop(stream);
    let listener = UnixListener::bind(directory.path().join("closed")).unwrap();
    let captures = Captures::new(Some(directory.path().join("closed")));
    let close = tokio::spawn(async move {
        drop(
            tokio::time::timeout(Duration::from_secs(2), listener.accept())
                .await
                .unwrap()
                .unwrap(),
        );
    });
    assert!(captures.capture(cancelled).await.is_err());
    close.await.unwrap();
    wait_slots(&captures).await;
}
