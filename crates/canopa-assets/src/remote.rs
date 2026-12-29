//! Bounded image downloads: one size limit, no compression, few redirects.
//! The caller decodes the bytes with its own raster policy, off the executor.
use std::{io, sync::Arc, time::Duration};
use tokio::sync::Semaphore;
pub use url::Url;

/// Why a download gave nothing. The detail is English, for logs.
#[derive(Debug)]
pub struct DownloadError(&'static str);

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for DownloadError {}

/// Whether `url` is a plain web address this client fetches: a host, no
/// credentials, at most 16 KiB.
pub fn is_web(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.as_str().len() <= 16 * 1024
}

/// Fetches images without cookies, referrers, retries or pooled connections.
/// A whole download takes at most 20 seconds.
pub struct Client(reqwest::Client);

impl Client {
    /// Follows the environment's proxy settings. `None` without TLS roots.
    pub fn new() -> Option<Self> {
        builder().build().ok().map(Self)
    }

    /// Ignores proxies, for a server on this machine.
    pub fn without_proxy() -> Option<Self> {
        builder().no_proxy().build().ok().map(Self)
    }

    /// The body of `url`, refused as soon as it exceeds `max_bytes`. Dropping
    /// the future closes the connection.
    pub async fn get(&self, url: Url, max_bytes: usize) -> Result<Vec<u8>, DownloadError> {
        if !is_web(&url) {
            return Err(DownloadError("unsupported address"));
        }
        let failed = |_| DownloadError("download failed");
        let mut response = self.0.get(url).send().await.map_err(failed)?;
        if !response.status().is_success() {
            return Err(DownloadError("download rejected"));
        }
        if response
            .content_length()
            .is_some_and(|bytes| bytes > max_bytes as u64)
        {
            return Err(DownloadError("download too large"));
        }
        if response
            .headers()
            .get(reqwest::header::CONTENT_ENCODING)
            .is_some_and(|value| {
                !value
                    .to_str()
                    .is_ok_and(|value| value.eq_ignore_ascii_case("identity"))
            })
        {
            return Err(DownloadError("unsupported content encoding"));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(failed)? {
            if bytes.len().saturating_add(chunk.len()) > max_bytes {
                return Err(DownloadError("download too large"));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }
}

fn builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .dns_resolver(Arc::new(BoundedDns {
            slots: Arc::new(Semaphore::new(2)),
        }))
        .timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(5))
        .read_timeout(Duration::from_secs(10))
        .pool_max_idle_per_host(0)
        .referer(false)
        .retry(reqwest::retry::never())
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 5 || !is_web(attempt.url()) {
                attempt.error("unsupported redirect")
            } else {
                attempt.follow()
            }
        }))
}

// System DNS can outlive a cancelled HTTP future. Retain a separate permit in
// the actual blocking lookup, so cancellation cannot accumulate resolver jobs.
struct BoundedDns {
    slots: Arc<Semaphore>,
}

impl reqwest::dns::Resolve for BoundedDns {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        use std::net::ToSocketAddrs;
        let permit = self.slots.clone().try_acquire_owned();
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let permit = permit.map_err(|_| io::Error::other("resolver busy"))?;
            if host.len() > 255 {
                return Err(io::Error::other("invalid host").into());
            }
            let addresses = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let addresses: Vec<_> = (host.as_str(), 0).to_socket_addrs()?.take(32).collect();
                Ok::<reqwest::dns::Addrs, io::Error>(Box::new(addresses.into_iter()))
            })
            .await??;
            Ok(addresses)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn resolver_admission_is_independent_of_cancelled_request_admission() {
        use reqwest::dns::Resolve;
        let resolver = BoundedDns {
            slots: Arc::new(Semaphore::new(2)),
        };
        let first = resolver.slots.clone().try_acquire_owned().unwrap();
        let second = resolver.slots.clone().try_acquire_owned().unwrap();
        assert!(
            resolver
                .resolve("localhost".parse().unwrap())
                .await
                .is_err()
        );
        drop(first);
        let addresses: Vec<_> = resolver
            .resolve("127.0.0.1".parse().unwrap())
            .await
            .unwrap()
            .collect();
        assert_eq!(
            addresses,
            ["127.0.0.1:0".parse::<std::net::SocketAddr>().unwrap()]
        );
        drop(second);
        assert_eq!(resolver.slots.available_permits(), 2);
    }
}
