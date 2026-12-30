# Canopa PIN and passphrase entry. English is the source language.

## Passphrase dialog. GnuPG's own title, description, prompt and button
## labels are shown as sent, except its untranslated stock ones; these are Canopa's defaults and messages.

# Window title and screen-reader name.
pinentry-title = Passphrase
pinentry-keyring-title = Keyring
# Window title with the request's title. $name is pinentry-title or
# pinentry-keyring-title.
pinentry-window-title = { $name } · { $title }
pinentry-passphrase-required = Passphrase required
pinentry-pin-required = PIN required
pinentry-request-details = Request details
pinentry-key-details = Key details
pinentry-confirm-passphrase = Confirm passphrase
pinentry-unlock-openpgp-key = Unlock OpenPGP key
# Caption over the short name of an OpenPGP key.
pinentry-key-id = Key ID
# Instructions below the heading.
pinentry-subtitle-unlock = GnuPG needs this key to continue
pinentry-subtitle-repeat = Enter the same passphrase again
pinentry-subtitle-repeat-empty = Leave it empty again to use no passphrase
pinentry-subtitle-confirm = Review this request before continuing
# Under the heading. $name is the program that asked, such as git.
pinentry-requested-by = Requested by { $name }
pinentry-confirmation-required = Confirmation required
pinentry-message = Message
# Defaults when the agent sends none.
pinentry-default-prompt = Passphrase:
pinentry-default-ok = Continue
pinentry-default-cancel = Cancel
pinentry-default-repeat-error = Passphrases do not match. Try again.
pinentry-repeat-passphrase = Repeat passphrase:
# Leaves the request details.
pinentry-details-back = Back
# Returns to the first passphrase entry.
pinentry-back = Back
# Name of the agent's passphrase quality measure when it gives none.
pinentry-quality-name = Quality
pinentry-quality-unavailable = Could not check the strength of this passphrase.
pinentry-requesting-generated = Generating a passphrase…
pinentry-record-generated-first = Reveal and write down the generated passphrase before continuing.
pinentry-record-generated = Reveal and write down this generated passphrase before continuing
pinentry-record-revealed = Write down this passphrase before continuing
pinentry-generate-failed = A passphrase could not be generated.
# $limit is a number of bytes.
pinentry-constraint-limit = Too long to check. The limit is { $limit } bytes.
pinentry-checking-requirements = Checking the passphrase…
pinentry-check-failed = The passphrase could not be checked. Try again or cancel.
# $limit is a number of characters.
pinentry-length-limit = Too long. The limit is { $limit } characters.

# Headings and lines for new passphrases and destructive confirmations.
pinentry-create-passphrase = Create a passphrase
pinentry-subtitle-new = It protects your key and can’t be recovered if forgotten
pinentry-subtitle-forgotten = A forgotten passphrase can’t be recovered
pinentry-confirm-deletion = Confirm deletion
pinentry-unlock = Unlock
# Captions in the request details card.
pinentry-fact-key = Key
pinentry-fact-request = Request
pinentry-fact-requested-by = Requested by
pinentry-fact-requirements = Requirements
# Passphrase strength reported by the agent.
pinentry-strength-rejected = Too weak to be accepted. Add unrelated words.
pinentry-strength-weak = Weak. Add more unrelated words.
pinentry-strength-fair = Fair. Add another unrelated word.
pinentry-strength-good = Good. Another unrelated word makes it stronger.
pinentry-strength-strong = Strong passphrase
pinentry-strength-hint = Several unrelated words make a strong passphrase
pinentry-incorrect-passphrase = Incorrect passphrase. Try again.
pinentry-subtitle-permanent = This can’t be undone
pinentry-delete-key = Delete secret key?
pinentry-delete = Delete key
pinentry-generate = Generate a passphrase
# $count is the number of attempts left.
pinentry-incorrect-passphrase-left = { $count ->
    [one] Incorrect passphrase. 1 attempt left.
   *[other] Incorrect passphrase. { $count } attempts left.
}
pinentry-incorrect-pin = Incorrect PIN. Try again.
# $count is the number of attempts left.
pinentry-incorrect-pin-left = { $count ->
    [one] Incorrect PIN. 1 attempt left.
   *[other] Incorrect PIN. { $count } attempts left.
}
# Under a revealed generated passphrase longer than its field.
pinentry-generated-long = { $count } characters. Use the arrow keys to see all of it.
