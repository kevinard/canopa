# Canopa Polkit authentication agent. English is the source language.

## Authorization dialog. The request's own message comes from polkit, already
## translated.

# Screen-reader name of the dialog.
polkit-title = Canopa Authorization
# Window title.
polkit-window-title = Authentication required
polkit-heading = Authorize system change
# Shown below the heading when it is not the person’s own approval.
polkit-subtitle = This change needs administrator permission
polkit-request-details = Request details
polkit-authenticate = Authorize
polkit-cancel = Cancel
polkit-policy-details = Request details
polkit-back-to-authentication = Back
polkit-waiting-for-authentication = Waiting for authentication…
polkit-failed = Incorrect password. Try again.
polkit-cancelling = Cancelling authentication…
# The authenticating account when it is the person's own.
polkit-your-account = Your account
# An account without metadata. $uid is a numeric user ID.
polkit-user-id = User ID { $uid }
polkit-uid = UID { $uid }
# An account in the request details. $name is a person's name.
polkit-identity = { $username } (UID { $uid })
polkit-identity-named = { $name } · { $username } (UID { $uid })
# The process that asked. $pid is a process ID.
polkit-process = Process { $pid }
# Sample request in rendered previews, standing in for polkit's own text.
polkit-preview-message = Change DNS servers
polkit-preview-prompt = Password:

# Captions in the request details card.
polkit-fact-description = Request
polkit-fact-action = Policy action ID
polkit-fact-account = Account
polkit-fact-requester = Requested by
polkit-fact-publisher = Policy source
polkit-checking = Checking…
# The card about the requesting program.
# $package is the name of a software package.
polkit-program-package = From the package { $package }
polkit-program-installed = Installed on this computer
# For Python, a shell and other programs that run scripts.
polkit-program-scripts = It can run any script, so check what you started
polkit-program-replaced = Updated or removed since it started
polkit-program-other = Not an installed program
polkit-program-unknown = Unknown program
# Under a program that gives no name.
polkit-program-unexplained = Cancel if you did not start this
# $name is what the program calls itself.
polkit-program-claims = It calls itself “{ $name }”
polkit-admin-required = Administrator account
# Label of the password field when PAM asks for a plain password.
polkit-admin-password = Administrator password
# The field's label when the account is the person's own.
polkit-your-password = Your password
# The same label when there is no room to show the account above it.
polkit-password-for = Password for { $name }
