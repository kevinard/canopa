# Canopa Shared lock and login presentation. English is the source language.

## Lock screen, login and authorization dialogs (shared presentation)

# Sample prompt in previews of the lock screen.
session-password-prompt = Password:
# Battery widget while charging. $level is a formatted percentage ("45%").
session-battery-charging = { $level } · Charging
# Button that switches keyboard layout; F6 is the key that does the same.
# $layout is the system's layout name.
session-keyboard-control = Keyboard: { $layout }   · F6
# Accessible name of the keyboard layout switch. $layout is the layout name.
session-keyboard-layout = Keyboard: { $layout }
# Placeholders inside the response field.
session-placeholder-type-response = Type response
session-placeholder-enter-response = Enter response
session-placeholder-authenticate = Enter to authenticate
session-caps-lock-on = Caps Lock is on
# Button in a secret field that shows or masks what was typed.
session-show-response = Show typed text
session-hide-response = Hide typed text
# Hints below the response field.
session-hint-follow-instructions = Follow the authentication instructions
session-hint-press-enter = Press Enter to continue
session-hint-escape-cancels = Escape cancels the current attempt
# Last line of the lock-screen notification list. $count is the number of
# notifications not shown.
session-notifications-more = { $count ->
    [one] +{ $count } more
   *[other] +{ $count } more
}
# Screen-reader description of the response field. $layout is the keyboard layout.
session-input-description = { $layout }. Enter submits. Escape cancels.
session-input-description-caps = { $layout }. Caps Lock is on. Enter submits. Escape cancels.
# Screen-reader status after a failure. $message is the current status message.
session-status-error = { $message }. Authentication error
# Screen-reader names of the submit and cancel actions.
session-action-submit = Submit response
session-action-cancel = Cancel authentication
# Screen-reader description of the current choice in a list. $detail is its subtitle.
session-current-selection = Current selection
session-current-selection-detail = Current selection. { $detail }
# The account that authenticates. $name is a person's name or username.
session-account = Account: { $name }
# Request card in authorization dialogs.
session-requested-by = Requested by
session-authenticating-as = Authenticating as
session-fingerprint = Fingerprint
session-key-identity = Key identity
# A back button. $arrow is ← (→ in right-to-left languages); $label is the action.
session-back-label = { $arrow } { $label }
# Chip on the current choice in a list (short).
session-current = Current
# Keyboard help in choice lists.
session-chooser-shortcuts = ↑ ↓ to move · Enter to select

# Inside the field while the system checks a response.
session-verifying = Checking…
# Title of the account list on the sign-in screen.
session-choose-account = Choose an account
# Inside the submit button while the system checks a response.
session-checking = Checking…
# The instruction above the field while a response is checked.
session-checking-password = Checking your password…
session-wake-hint = Press any key or click to unlock
session-media-paused = Paused
session-notifications-count = { $count ->
    [one] 1 notification
   *[other] { $count } notifications
}
