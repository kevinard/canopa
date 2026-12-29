//! Command lines that open a file at a line and column.
//!
//! Desktop entries have no field code for a position, so this knows the options
//! of common editors. Callers open the file normally when it answers `None`.
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use crate::{
    DesktopApplication, bool_field, exec_arguments, find_program, launchable_fields,
    optional_non_empty_field, read_entry, terminal_launcher, unescape_string,
};

/// A 1-based position in a text file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub line: NonZeroU32,
    pub column: Option<NonZeroU32>,
}

/// The command that opens `path` at `position` in `app`, wrapped in the user's
/// terminal for `Terminal=true`. It keeps the entry's own `Exec` arguments.
/// `None` when the application is not a known editor or cannot be started.
pub fn open_at_command(
    app: &DesktopApplication,
    path: &Path,
    position: Position,
    search_path: &[PathBuf],
) -> Option<Vec<String>> {
    let arguments = position_arguments(app.exec_program.as_deref()?, path.to_str()?, position)?;
    let fields = launchable_fields(&read_entry(app)?, search_path).ok()?;
    let exec = exec_arguments(&unescape_string(&optional_non_empty_field(
        &fields, "Exec",
    )?))?;
    find_program(exec.first()?, search_path)?;

    let mut command = Vec::new();
    if bool_field(&fields, "Terminal") {
        command = terminal_prefix(search_path)?;
    }
    let mut arguments = Some(arguments);
    for argument in exec {
        match argument.as_str() {
            "%f" | "%F" | "%u" | "%U" => command.extend(arguments.take().into_iter().flatten()),
            // The icon, name and entry path, which editors do not need here.
            "%i" | "%c" | "%k" => {}
            other => command.push(literal(other)?),
        }
    }
    command.extend(arguments.into_iter().flatten());
    Some(command)
}

/// An `Exec` argument without field codes; `%%` is a percent sign.
fn literal(argument: &str) -> Option<String> {
    let mut parts = argument.split("%%");
    parts
        .all(|part| !part.contains('%'))
        .then(|| argument.replace("%%", "%"))
}

fn position_arguments(program: &str, path: &str, position: Position) -> Option<Vec<String>> {
    let line = position.line;
    // `separator` and the column, or nothing.
    let column = |separator: &str| {
        position
            .column
            .map(|column| format!("{separator}{column}"))
            .unwrap_or_default()
    };
    let suffixed = || {
        // These editors read trailing `:number` parts as the position, so a file
        // name that has one itself would open another file.
        let ambiguous = path
            .split(':')
            .skip(1)
            .any(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
        (!ambiguous).then(|| format!("{path}:{line}{}", column(":")))
    };
    Some(match program {
        "nvim" | "vim" | "gvim" => vec![
            match position.column {
                Some(column) => format!("+call cursor({line},{column})"),
                None => format!("+{line}"),
            },
            "--".into(),
            path.into(),
        ],
        "hx" | "helix" | "zed" | "zeditor" | "subl" => vec![suffixed()?],
        "code" | "code-insiders" | "codium" | "vscodium" | "cursor" => {
            vec!["--goto".into(), suffixed()?]
        }
        "emacs" | "emacsclient" => vec![format!("+{line}{}", column(":")), path.into()],
        "kate" | "kwrite" => {
            let mut arguments = vec!["-l".into(), line.to_string()];
            if let Some(column) = position.column {
                arguments.extend(["-c".into(), column.to_string()]);
            }
            arguments.push(path.into());
            arguments
        }
        "nano" => vec![format!("+{line}{}", column(",")), path.into()],
        _ => return None,
    })
}

/// The command that runs `argv` in the user's terminal, or `None` when no
/// terminal is installed.
pub fn terminal_command(argv: &[String], search_path: &[PathBuf]) -> Option<Vec<String>> {
    let mut command = terminal_prefix(search_path)?;
    command.extend_from_slice(argv);
    Some(command)
}

fn terminal_prefix(search_path: &[PathBuf]) -> Option<Vec<String>> {
    let terminal = terminal_launcher(search_path)?;
    let mut prefix = vec![terminal.to_str()?.to_owned()];
    prefix.extend(terminal_option(terminal.file_name()?.to_str()?).map(str::to_owned));
    Some(prefix)
}

/// What each of [`crate::TERMINAL_LAUNCHERS`] expects before a command, as in GLib.
fn terminal_option(terminal: &str) -> Option<&'static str> {
    match terminal {
        "xdg-terminal-exec" => None,
        "ptyxis" | "app.devsuite.Ptyxis" | "gnome-terminal" => Some("--"),
        "mate-terminal" | "xfce4-terminal" => Some("-x"),
        _ => Some("-e"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn at(line: u32, column: Option<u32>) -> Position {
        Position {
            line: NonZeroU32::new(line).unwrap(),
            column: column.and_then(NonZeroU32::new),
        }
    }

    #[test]
    fn each_editor_family_gets_its_own_position_syntax() {
        let path = "/work/-a file.rs";
        for (program, with_column, line_only) in [
            (
                "nvim",
                vec!["+call cursor(12,3)", "--", path],
                vec!["+12", "--", path],
            ),
            (
                "hx",
                vec!["/work/-a file.rs:12:3"],
                vec!["/work/-a file.rs:12"],
            ),
            (
                "code",
                vec!["--goto", "/work/-a file.rs:12:3"],
                vec!["--goto", "/work/-a file.rs:12"],
            ),
            ("emacsclient", vec!["+12:3", path], vec!["+12", path]),
            (
                "kate",
                vec!["-l", "12", "-c", "3", path],
                vec!["-l", "12", path],
            ),
            ("nano", vec!["+12,3", path], vec!["+12", path]),
        ] {
            assert_eq!(
                position_arguments(program, path, at(12, Some(3))).unwrap(),
                with_column
            );
            assert_eq!(
                position_arguments(program, path, at(12, None)).unwrap(),
                line_only
            );
        }
        assert_eq!(position_arguments("gedit", path, at(1, None)), None);
        // A name such as `notes:7` reads as a position to `path:line` editors only.
        assert_eq!(
            position_arguments("zed", "/work/notes:7", at(1, None)),
            None
        );
        assert!(position_arguments("zed", "/work/a: b.md", at(1, None)).is_some());
        assert!(position_arguments("vim", "/work/notes:7", at(1, None)).is_some());
    }

    #[test]
    fn the_command_keeps_exec_arguments_and_wraps_terminal_editors() {
        let root = tempfile::tempdir().unwrap();
        let program = |name: &str| {
            let path = root.path().join(name);
            std::fs::write(&path, "").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path.to_str().unwrap().to_owned()
        };
        program("code");
        program("nvim");
        let search_path = [root.path().to_owned()];
        let command = |exec: &str, terminal: bool| {
            let desktop_file = root.path().join("editor.desktop");
            std::fs::write(
                &desktop_file,
                format!(
                    "[Desktop Entry]\nType=Application\nName=Editor\nExec={exec}\nTerminal={terminal}\n"
                ),
            )
            .unwrap();
            let app = DesktopApplication {
                exec_program: exec.split(' ').next().map(str::to_owned),
                desktop_file,
                ..Default::default()
            };
            open_at_command(&app, Path::new("/a b"), at(4, Some(2)), &search_path)
        };
        assert_eq!(
            command(r#"code --new-window "--title=50%% \\$" %F --wait"#, false).unwrap(),
            [
                "code",
                "--new-window",
                "--title=50% $",
                "--goto",
                "/a b:4:2",
                "--wait"
            ]
        );
        // No file field: GIO appends files too.
        assert_eq!(
            command("code", false).unwrap(),
            ["code", "--goto", "/a b:4:2"]
        );
        // An unknown embedded field, a missing terminal and a missing program.
        assert_eq!(command("code --file=%f", false), None);
        assert_eq!(command("nvim %F", true), None);
        assert_eq!(command("emacs %F", false), None);

        let xterm = program("xterm");
        let vim = ["nvim", "+call cursor(4,2)", "--", "/a b"];
        assert_eq!(
            command("nvim %F", true).unwrap(),
            [&[xterm.as_str(), "-e"], &vim[..]].concat()
        );
        let preferred = program("xdg-terminal-exec");
        assert_eq!(
            command("nvim %F", true).unwrap(),
            [&[preferred.as_str()], &vim[..]].concat()
        );
    }
}
