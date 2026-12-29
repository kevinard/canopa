# Authentication review

No one outside the project has reviewed Canopa's authentication code. This page says
what such a review should cover. No review has taken place yet; findings will be
listed here.

## What to review

| Part | Code | Question |
| --- | --- | --- |
| Lock screen | `crates/canopa-session/src/wayland.rs`, `logind.rs` | Can the session be shown without a successful PAM result: crash, output hotplug, suspend, logind signal? |
| PAM worker | `crates/canopa-session/src/auth.rs`, `packaging/pam/` | Can another process join, replay or outlive a conversation? Is every PAM result handled, including expired passwords? |
| Polkit agent | `crates/canopa-polkit/native/agent.c`, `src/controller.rs` | Memory safety of the C bridge. Can a request be answered for another account or after it was cancelled? |
| Requester display | `crates/canopa-session-ui/src/process.rs` | Can a program appear as another installed program, through PID reuse, namespaces or a replaced file? |
| Login screen | `crates/canopa-greeter/src/protocol.rs`, `controller.rs`, `sessions.rs` | The greetd state machine, and which session command can be started. |
| Greeter helper | `/usr/lib/canopa/greeter-displays`, `packaging/polkit/` | What the root helper accepts and writes. |
| Pinentry | `crates/canopa-pinentry/src/protocol.rs`, `keyring.rs` | Assuan parsing, and which passphrases reach the keyring. |
| Secrets in memory | `crates/canopa-session-ui/src/secret.rs`, `input.rs` | Copies left behind by editing, rendering, accessibility or D-Bus. |
| Compositor | `ext-session-lock` and virtual input in the [Niri fork](fork-inventory.md) | Can a client draw over, capture or type into the locked screen? |

## Known limits

- Programs of the same user are not isolated from each other. They can draw a fake
  prompt, and read the user's files. See
  [ADR 0178](adr/0178-show-who-asks-instead-of-covering-the-screen.md).
- Copies of a password made by PAM, D-Bus, GnuPG or the compositor are outside
  Canopa's control.
- Memory locking is best effort: a system limit can refuse it.

## Not part of Canopa

Secure Boot, disk encryption, encrypted home directories, PAM policy beyond
`packaging/pam/`, and the login service belong to the distribution. A review of the
Canopa distribution has to cover them separately.
