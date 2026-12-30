# Polkit authentication agent

`canopa-polkit` shows the password dialog when a system service asks polkit for
authorization, for example when Settings adds a printer or changes the time zone.
Polkit decides which actions need authentication and which accounts may answer; the
native polkit agent library checks the credentials and hands polkit the result.
Canopa only presents the conversation. It does not run the action and installs no PAM
policy.

## Setup

**Arch package.** `canopa-polkit` is in `/usr/bin` and `canopa-polkit.service` starts
with the Canopa session (`canopa-session.target`). Nothing needs enabling. The
`canopa` package depends on `polkit`.

**Local layout.** Install `packaging/systemd/canopa-polkit.service` with the other
user units and enable `canopa-session.target` as described in
[session tools](session-tools.md#starting-the-tools). Building needs the
`polkit-agent-1` development files (Debian/Ubuntu: `libpolkit-agent-1-dev`). In a
session without these units, start `canopa-polkit` once from the session's startup.

Only one authentication agent can register per session; stop any other agent first.
The unit reports ready after registration, restarts on failure (at most three times in
30 seconds) and stops with the graphical session.

```sh
canopa polkit                          # run the agent
canopa polkit --session 3              # choose the logind session
canopa polkit --defaults check-config
canopa polkit --defaults preview /tmp/polkit.png
```

The agent runs as the desktop user and registers for the user's graphical logind
session: `--session ID`, else `XDG_SESSION_ID`, else the only graphical Wayland
session of the user. With several graphical sessions, pass `--session`. Other users'
sessions and greeter sessions are refused.

## The dialog

Nothing is shown while idle. A request opens an `org.canopa.Polkit` window titled
"Authentication required"; the packaged Niri configuration opens it floating. The
dialog's heading is the request's description (a long one follows a general heading). It
shows the account being authenticated and the program that asked: its name, the file it
runs from and the package it comes from. It warns when the program is not an installed
one or cannot be identified, or when the request names none, and says so when the file
was updated or removed since the program started. Python, shells and similar programs
run any script, so for them check what you started. Cancel a request you did not expect.

The dialog is an ordinary window and never covers the screen, so you can look up a
password in another window while it is open. Another program can imitate it, so be wary
of a prompt that appears out of nowhere.

**Request details** lists a long request in full, the requesting program with its
process ID, the account, action ID and policy source; long values scroll. There,
**Back** takes the place of **Request details** and has keyboard focus.

| Key | Action |
| --- | --- |
| Enter | Submit, or go back from details |
| Escape | Go back from details, otherwise cancel the request |
| Tab, Shift+Tab | Move between the field, its eye button and the other buttons |
| Space | Press the highlighted button |
| Page Down | Open request details, after the end of a request too long for the window |
| Up, Down, Page Up, Page Down | Scroll the details, or a request too long for the window |
| F6 | Next keyboard layout (also a button above the field when there are several) |

Only the accounts polkit offers can be chosen; there is no free username field. They are
labeled "Your account", `root`, or by name and picture from AccountsService (NSS as a
fallback). The UID is what polkit authenticates. With several, they appear side by side
above the field with the current one marked; choosing another clears the field and starts
over.

Secret prompts are masked; visible prompts (one-time codes) follow polkit's echo flag.
Messages from PAM modules are shown, and device factors such as fingerprints can
complete without typing. The password can be typed as soon as the dialog opens, before
PAM asks for it. While polkit checks a response the field stays in place with a spinner.
After a failed attempt the field stays open: type again and press Enter. The dialog
restarts authentication by itself two seconds after the failure and sends the new
response when polkit asks. How many attempts are allowed is up to PAM: the dialog stays
until a response is accepted, you cancel or its time is up. Opening request details
clears unsent input, and shown text is hidden again when the window loses the keyboard.

One request is handled at a time; overlapping requests are refused. Cancelling,
timing out or logging out cancels the request. If the native library hangs while
cancelling, a watchdog ends the agent and systemd restarts it.

The dialog uses the shared Iced session controls, with hover feedback,
release-to-activate buttons, icon tooltips and pointer text selection. See
[shared authentication input](session-tools.md#shared-authentication-input).

## Configuration

The agent reads the shared `appearance` and a `polkit` block from
`~/.config/canopa/config.kdl` at startup. Restart the service to apply changes.

```kdl
schema-version 1
polkit {
    auth-timeout 120
    font "Inter"
}
```

| Key | Value | Default |
| --- | --- | --- |
| `auth-timeout` | 5–600 seconds per request, counted from the last key, click or scroll | 120 |
| `font` | family name | the first `appearance` typography family |

No other keys exist; the layout and widgets are fixed. `canopa config check` validates
this block with the other components. See [Configuration](configuration.md).

## Known limitations

- Configuration changes apply only after restarting `canopa-polkit.service`.
