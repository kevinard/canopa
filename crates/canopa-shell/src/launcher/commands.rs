//! The `>` scope: one row for the typed command. Typing only builds the row;
//! the command runs when one of its actions is chosen.
use super::{Action, Batch, NamedAction, ResultItem};
use crate::desktop_apps::DesktopApplication;

/// Runs `$1`, then leaves a shell so its output stays readable.
const HELD: &str = r#"sh -c "$1"; exec "${SHELL:-sh}""#;

/// `terminal` wraps an argv in the user's terminal, if one is installed.
pub(crate) fn run(
    command: &str,
    apps: &[DesktopApplication],
    terminal: impl Fn(&[String]) -> Option<Vec<String>>,
) -> Batch {
    let command = command.trim();
    if command.is_empty() || command.contains('\0') {
        return Batch::default();
    }
    let app = application(command, apps);
    let shell = |script: &str, arguments: &[&str]| -> Vec<String> {
        ["sh", "-c", script]
            .iter()
            .chain(arguments)
            .map(|argument| (*argument).to_owned())
            .collect()
    };
    // A terminal application such as htop closes its window itself when it quits.
    let in_terminal = if app.is_some_and(|app| app.terminal) {
        shell(command, &[])
    } else {
        shell(HELD, &["sh", command])
    };
    let mut actions: Vec<_> = terminal(&in_terminal)
        .map(|argv| NamedAction {
            label: fl!("shell-launcher-run-in-terminal"),
            action: Action::Launch { argv },
        })
        .into_iter()
        .collect();
    let direct = NamedAction {
        label: fl!("shell-launcher-run"),
        action: Action::Launch {
            argv: shell(command, &[]),
        },
    };
    // Only an application with windows of its own does without a terminal.
    if app.is_some_and(|app| !app.terminal) {
        actions.insert(0, direct);
    } else {
        actions.push(direct);
    }
    Batch {
        results: vec![ResultItem {
            id: "command".into(),
            label: command.into(),
            description: fl!("shell-launcher-run-command"),
            icon: app
                .and_then(|app| app.icon.clone())
                .or_else(|| Some("utilities-terminal".into())),
            actions,
        }],
        status: String::new(),
    }
}

/// The installed application the command starts. Its desktop-file id must name
/// the program too: many entries start through `python3`, `sh` or `flatpak`.
fn application<'a>(
    command: &str,
    apps: &'a [DesktopApplication],
) -> Option<&'a DesktopApplication> {
    let program = command.split_whitespace().next()?.rsplit('/').next()?;
    apps.iter().find(|app| {
        let id = app.id.strip_suffix(".desktop").unwrap_or(&app.id);
        let name = id.rsplit('.').next().unwrap_or(id).to_ascii_lowercase();
        app.exec_program.as_deref() == Some(program)
            && !name.is_empty()
            && program.to_ascii_lowercase().starts_with(&name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, program: &str, terminal: bool) -> DesktopApplication {
        DesktopApplication {
            id: id.into(),
            exec_program: Some(program.into()),
            terminal,
            ..Default::default()
        }
    }

    #[test]
    fn a_command_prefers_a_terminal_unless_it_starts_an_application_with_windows() {
        let apps = [
            app("org.gnome.Nautilus.desktop", "nautilus", false),
            app("htop.desktop", "htop", true),
            app("org.example.Tool.desktop", "python3", false),
        ];
        let actions = |command: &str| -> Vec<Vec<String>> {
            run(command, &apps, |argv| {
                Some([&["term".to_owned()], argv].concat())
            })
            .results[0]
                .actions
                .iter()
                .map(|named| match &named.action {
                    Action::Launch { argv } => argv.clone(),
                    other => panic!("{other:?}"),
                })
                .collect()
        };
        assert_eq!(
            actions("nautilus ~/Music | cat")[0],
            ["sh", "-c", "nautilus ~/Music | cat"]
        );
        assert_eq!(
            actions("htop"),
            [vec!["term", "sh", "-c", "htop"], vec!["sh", "-c", "htop"]]
        );
        assert_eq!(
            actions("python3 'a b.py'")[0],
            ["term", "sh", "-c", HELD, "sh", "python3 'a b.py'"]
        );
        // Without a terminal the command can still run by itself.
        let alone = run("ls", &apps, |_| None);
        assert_eq!(alone.results[0].actions.len(), 1);
        assert!(run("  ", &apps, |_| None).results.is_empty());
    }
}
