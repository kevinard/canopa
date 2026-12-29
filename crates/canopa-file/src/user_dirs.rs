//! The person's folders as `user-dirs.dirs` defines them.
use std::{
    collections::HashMap,
    ffi::OsString,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

const MAX_BYTES: usize = 64 * 1024;

/// The defined folders by name, such as `PICTURES` for `XDG_PICTURES_DIR`. A
/// missing file and invalid definitions leave their folders out.
pub fn load(home: &Path, config_home: &Path) -> HashMap<String, PathBuf> {
    let Ok(bytes) = crate::read_bounded(&config_home.join("user-dirs.dirs"), MAX_BYTES) else {
        return HashMap::new();
    };
    bytes
        .split(|byte| *byte == b'\n')
        .filter_map(|line| {
            let equals = line.iter().position(|byte| *byte == b'=')?;
            let name = line[..equals]
                .trim_ascii()
                .strip_prefix(b"XDG_")?
                .strip_suffix(b"_DIR")?;
            let path = definition_path(&line[equals + 1..], home)?;
            Some((String::from_utf8(name.to_vec()).ok()?, path))
        })
        .collect()
}

fn definition_path(value: &[u8], home: &Path) -> Option<PathBuf> {
    let quoted = value.trim_ascii_start().strip_prefix(b"\"")?;
    // Recognize the sole supported expansion before unescaping, so an escaped
    // dollar cannot accidentally become an environment reference.
    let (relative, contents) = if let Some(rest) = quoted.strip_prefix(b"$HOME/") {
        (true, rest)
    } else if quoted.starts_with(b"$HOME\"") {
        (true, &quoted[5..])
    } else if quoted.starts_with(b"/") {
        (false, quoted)
    } else {
        return None;
    };
    let mut decoded = Vec::new();
    let mut index = 0;
    loop {
        match *contents.get(index)? {
            b'"' => {
                let tail = contents[index + 1..].trim_ascii();
                if !tail.is_empty() && !tail.starts_with(b"#") {
                    return None;
                }
                break;
            }
            b'\\' => {
                index += 1;
                decoded.push(*contents.get(index)?);
            }
            byte => decoded.push(byte),
        }
        index += 1;
    }
    if decoded.contains(&0) {
        return None;
    }
    if relative {
        let mut absolute = home.as_os_str().as_bytes().to_vec();
        if quoted.starts_with(b"$HOME/") {
            absolute.push(b'/');
        }
        absolute.extend(decoded);
        Some(PathBuf::from(OsString::from_vec(absolute)))
    } else {
        Some(PathBuf::from(OsString::from_vec(decoded)))
    }
}
