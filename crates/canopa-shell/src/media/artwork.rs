//! The current track's picture as a local file. Players send a file, a web
//! address (Spotify) or the picture itself (mpv); the Shell, its panel process
//! and other clients of the snapshot all read the file this keeps. Decoding is
//! bounded where the picture is shown.
use base64::Engine;
use canopa_assets::remote::{self, Url};
use futures_util::{FutureExt, future::BoxFuture};
use std::{path::PathBuf, sync::Arc};

/// The largest picture downloaded or decoded from an address.
const MAX_BYTES: usize = 8 * 1024 * 1024;

pub(super) struct Artwork {
    /// Where pictures may be written: the user's runtime directory.
    root: Option<PathBuf>,
    /// The address followed, whether or not it gave a picture.
    address: Option<Arc<str>>,
    path: Option<String>,
    work: Option<BoxFuture<'static, Option<Vec<u8>>>>,
    client: Option<Arc<remote::Client>>,
    /// Private to this user and removed with this value.
    directory: Option<tempfile::TempDir>,
    written: u64,
}

impl Artwork {
    pub(super) fn new(root: Option<PathBuf>) -> Self {
        Self {
            root,
            address: None,
            path: None,
            work: None,
            client: None,
            directory: None,
            written: 0,
        }
    }

    /// Follow the current track's address. Another one drops the picture and
    /// stops a download still running for the last.
    pub(super) fn follow(&mut self, address: Option<&Arc<str>>) {
        if self.address.as_ref() == address {
            return;
        }
        self.address = address.cloned();
        self.path = None;
        self.work = None;
        let Some(address) = address else { return };
        if address.starts_with("data:") {
            let address = address.clone();
            self.work = Some(Box::pin(async move { embedded(&address) }));
            return;
        }
        let Ok(url) = Url::parse(address) else { return };
        if url.scheme() == "file" {
            self.path = url
                .to_file_path()
                .ok()
                .and_then(|path| path.into_os_string().into_string().ok());
        } else if remote::is_web(&url) {
            if self.client.is_none() {
                self.client = remote::Client::new().map(Arc::new);
            }
            self.work = self
                .client
                .clone()
                .map(|client| async move { client.get(url, MAX_BYTES).await.ok() }.boxed());
        }
    }

    /// The picture's file, once there is one.
    pub(super) fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    /// Wait for the picture being fetched; never returns without one. Safe to
    /// cancel: the work continues at the next call.
    pub(super) async fn fetched(&mut self) {
        let Some(work) = &mut self.work else {
            return std::future::pending().await;
        };
        let bytes = work.await;
        self.work = None;
        self.path = bytes.and_then(|bytes| self.store(&bytes).ok());
    }

    /// A new name for each picture, so viewers see that it changed.
    fn store(&mut self, bytes: &[u8]) -> std::io::Result<String> {
        if self.directory.is_none() {
            let root = self
                .root
                .as_ref()
                .ok_or_else(|| std::io::Error::other("no runtime directory"))?;
            self.directory = Some(
                tempfile::Builder::new()
                    .prefix("canopa-media-")
                    .tempdir_in(root)?,
            );
        }
        let directory = self.directory.as_ref().expect("created above").path();
        let _ = std::fs::remove_file(directory.join(self.written.to_string()));
        self.written += 1;
        let path = directory.join(self.written.to_string());
        // A small write to memory-backed storage.
        std::fs::write(&path, bytes)?;
        path.into_os_string()
            .into_string()
            .map_err(|_| std::io::Error::other("runtime directory is not text"))
    }
}

/// The picture inside `data:image/jpeg;base64,…`.
fn embedded(address: &str) -> Option<Vec<u8>> {
    let (kind, data) = address.strip_prefix("data:")?.split_once(',')?;
    if !kind.starts_with("image/") || !kind.ends_with(";base64") {
        return None;
    }
    base64::engine::general_purpose::STANDARD
        .decode(data.trim_end())
        .ok()
        .filter(|bytes| bytes.len() <= MAX_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn local_embedded_and_unusable_addresses() {
        let runtime = tempfile::tempdir().unwrap();
        let mut artwork = Artwork::new(Some(runtime.path().to_owned()));
        artwork.follow(Some(&"file:///music/My%20Album/cover.jpg".into()));
        assert_eq!(artwork.path(), Some("/music/My Album/cover.jpg"));

        artwork.follow(Some(&"data:image/png;base64,cGljdHVyZQ==".into()));
        assert_eq!(artwork.path(), None, "the last track's picture is gone");
        artwork.fetched().await;
        let first = artwork.path().unwrap().to_owned();
        assert_eq!(std::fs::read(&first).unwrap(), b"picture");

        artwork.follow(Some(&"data:image/png;base64,b3RoZXI=".into()));
        artwork.fetched().await;
        assert_eq!(std::fs::read(artwork.path().unwrap()).unwrap(), b"other");
        assert!(!std::path::Path::new(&first).exists(), "one file is kept");

        for unusable in ["spotify:image:abc", "data:text/html;base64,YQ==", "cover"] {
            artwork.follow(Some(&unusable.into()));
            if artwork.work.is_some() {
                artwork.fetched().await;
            }
            assert_eq!(artwork.path(), None, "{unusable}");
        }
        artwork.follow(None);
        assert_eq!(artwork.path(), None);
    }
}
