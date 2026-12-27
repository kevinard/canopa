//! Filename/MIME hints from shared-mime-info, without a GLib/GTK dependency.
use canopa_file::picker::Filter;
use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
};

struct MimeGlob {
    mime: String,
    pattern: glob::Pattern,
    case_sensitive: bool,
}
#[derive(Default)]
pub struct MimeGlobs(Vec<MimeGlob>);

impl MimeGlobs {
    pub fn load() -> Self {
        let mut roots = Vec::new();
        if let Some(root) = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .map(|p| p.join(".local/share"))
            })
        {
            roots.push(root);
        }
        roots.extend(
            std::env::split_paths(
                &std::env::var_os("XDG_DATA_DIRS")
                    .unwrap_or_else(|| "/usr/local/share:/usr/share".into()),
            )
            .filter(|p| p.is_absolute()),
        );
        let mut seen = BTreeSet::new();
        let mut globs = Vec::new();
        for root in roots {
            if !seen.insert(root.clone()) {
                continue;
            }
            if let Ok(source) = std::fs::read_to_string(root.join("mime/globs2")) {
                for line in source.lines().filter(|line| !line.starts_with('#')) {
                    let parts: Vec<_> = line.splitn(4, ':').collect();
                    if parts.len() >= 3
                        && let Ok(pattern) = glob::Pattern::new(parts[2])
                    {
                        globs.push(MimeGlob {
                            mime: parts[1].into(),
                            pattern,
                            case_sensitive: parts
                                .get(3)
                                .is_some_and(|flags| flags.split(',').any(|f| f == "cs")),
                        });
                    }
                }
            }
        }
        Self(globs)
    }

    /// Resolve `filter`'s MIME types once, to test many names against it.
    pub fn matcher(&self, filter: &Filter) -> Matcher {
        let mut matcher = Matcher::default();
        for (kind, pattern) in &filter.1 {
            match kind {
                0 => {
                    if let Ok(pattern) = glob::Pattern::new(pattern) {
                        matcher.add(pattern, true);
                    }
                }
                1 => {
                    let family = pattern
                        .strip_suffix('*')
                        .filter(|prefix| prefix.ends_with('/'));
                    for entry in &self.0 {
                        if entry.mime == *pattern
                            || family.is_some_and(|family| entry.mime.starts_with(family))
                        {
                            matcher.add(entry.pattern.clone(), entry.case_sensitive);
                        }
                    }
                }
                _ => {}
            }
        }
        matcher
    }
}

/// One filter's file names. Nearly every pattern is `*.suffix`, looked up
/// directly; `image/*` alone has more than a hundred.
#[derive(Debug, Default)]
pub struct Matcher {
    /// Suffixes with their dot, as written.
    suffixes: HashSet<String>,
    /// Suffixes matched in any case, in lower case.
    folded: HashSet<String>,
    globs: Vec<(glob::Pattern, glob::MatchOptions)>,
}

impl Matcher {
    fn add(&mut self, pattern: glob::Pattern, case_sensitive: bool) {
        let suffix = pattern
            .as_str()
            .strip_prefix('*')
            .filter(|suffix| suffix.starts_with('.') && !suffix.contains(['*', '?', '[']));
        match suffix {
            Some(suffix) if case_sensitive => {
                self.suffixes.insert(suffix.to_owned());
            }
            Some(suffix) => {
                self.folded.insert(suffix.to_ascii_lowercase());
            }
            None => self.globs.push((
                pattern,
                glob::MatchOptions {
                    case_sensitive,
                    ..Default::default()
                },
            )),
        }
    }

    pub fn matches(&self, path: &Path) -> bool {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let folded = name.to_ascii_lowercase();
        name.match_indices('.').any(|(dot, _)| {
            self.suffixes.contains(&name[dot..]) || self.folded.contains(&folded[dot..])
        }) || self
            .globs
            .iter()
            .any(|(pattern, options)| pattern.matches_with(&name, *options))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_matches_its_globs_and_the_globs_of_its_mime_types() {
        let glob = |mime: &str, pattern: &str, case_sensitive| MimeGlob {
            mime: mime.into(),
            pattern: glob::Pattern::new(pattern).unwrap(),
            case_sensitive,
        };
        let globs = MimeGlobs(vec![
            glob("image/png", "*.png", false),
            glob("application/x-compressed-tar", "*.tar.gz", false),
            glob("text/x-c++src", "*.C", true),
            glob("text/x-makefile", "makefile", false),
            glob("imagery/other", "*.other", false),
        ]);
        let matches = |kind: u32, pattern: &str, name: &str| {
            globs
                .matcher(&(String::new(), vec![(kind, pattern.into())]))
                .matches(&Path::new("/folder.png").join(name))
        };
        assert!(matches(1, "image/*", "photo.one.PNG"));
        assert!(!matches(1, "image/*", "photo.other"));
        assert!(!matches(1, "image/png", "png"));
        assert!(matches(1, "application/x-compressed-tar", "a.Tar.gz"));
        assert!(!matches(1, "application/x-compressed-tar", "a.gz"));
        assert!(matches(1, "text/x-c++src", "a.C") && !matches(1, "text/x-c++src", "a.c"));
        assert!(matches(1, "text/x-makefile", "Makefile"));
        // An application's own globs are case sensitive.
        assert!(matches(0, "*.pdf", "a.pdf") && !matches(0, "*.pdf", "a.PDF"));
        assert!(matches(0, "report-?.*", "report-1.txt"));
        assert!(!matches(2, "*.pdf", "a.pdf"));
    }
}
