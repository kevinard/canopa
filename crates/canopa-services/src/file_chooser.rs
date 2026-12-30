//! The desktop portal's file chooser.
//!
//! ```no_run
//! # async fn example() -> Result<(), canopa_services::Error> {
//! let pictures = canopa_services::file_chooser::open("Add pictures", Some("Pictures"), true);
//! println!("{:?}", pictures.await?);
//! # Ok(())
//! # }
//! ```
use crate::Error;
use futures_util::StreamExt;
use std::{collections::HashMap, path::PathBuf};
use zbus::zvariant::{OwnedValue, Value};

/// Ask the person for existing files, or one unless `multiple`. `pictures`
/// names a filter that only accepts JPEG and PNG pictures. Empty when they
/// cancel.
pub async fn open(
    title: &str,
    pictures: Option<&str>,
    multiple: bool,
) -> Result<Vec<PathBuf>, Error> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let bus = zbus::Connection::session().await?;
    let token = format!(
        "canopa_{}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let sender = bus
        .unique_name()
        .map(|name| name.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let request = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
    // Subscribe before asking, so the answer cannot arrive first.
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")?
        .member("Response")?
        .path(request.as_str())?
        .build();
    let mut responses = zbus::MessageStream::for_match_rule(rule, &bus, Some(4)).await?;
    let chooser = zbus::Proxy::new(
        &bus,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
    )
    .await?;
    let mut options = HashMap::from([
        ("handle_token", Value::from(token.as_str())),
        ("modal", Value::from(true)),
        ("multiple", Value::from(multiple)),
    ]);
    if let Some(name) = pictures {
        // One filter of MIME types (kind 1), the only ones a wallpaper reads.
        let filter = (
            name.to_owned(),
            vec![
                (1_u32, "image/jpeg".to_owned()),
                (1, "image/png".to_owned()),
            ],
        );
        options.insert("filters", Value::new(vec![filter.clone()]));
        options.insert("current_filter", Value::new(filter));
    }
    let _: zbus::zvariant::OwnedObjectPath =
        chooser.call("OpenFile", &("", title, options)).await?;
    let Some(message) = responses.next().await.transpose()? else {
        return Ok(Vec::new());
    };
    let (code, results): (u32, HashMap<String, OwnedValue>) = message.body().deserialize()?;
    if code != 0 {
        return Ok(Vec::new());
    }
    Ok(results
        .get("uris")
        .and_then(|value| Vec::<String>::try_from(value.try_clone().ok()?).ok())
        .into_iter()
        .flatten()
        .filter_map(|uri| file_path(&uri))
        .collect())
}

/// A local path from a `file://` URI, with percent escapes decoded.
fn file_path(uri: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let encoded = uri.strip_prefix("file://")?;
    let encoded = encoded.strip_prefix("localhost").unwrap_or(encoded);
    let mut bytes = Vec::new();
    let mut input = encoded.bytes();
    while let Some(byte) = input.next() {
        if byte == b'%' {
            let high = (input.next()? as char).to_digit(16)?;
            let low = (input.next()? as char).to_digit(16)?;
            bytes.push((high * 16 + low) as u8);
        } else {
            bytes.push(byte);
        }
    }
    let path = PathBuf::from(std::ffi::OsString::from_vec(bytes));
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chosen_files_are_local_paths_with_decoded_names() {
        assert_eq!(
            file_path("file:///home/me/My%20CA.pem"),
            Some("/home/me/My CA.pem".into())
        );
        assert_eq!(file_path("https://example.com/x"), None);
        assert_eq!(file_path("file://relative"), None);
    }
}
