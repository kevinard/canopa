# Canopa Session lock and wallpaper. English is the source language.

## Lock screen

# Window title and screen-reader name of the lock screen.
lock-title = Canopa Lock
lock-heading = Unlock session
# Shown below the person's name.
lock-subtitle = Enter your password to unlock
lock-unlock = Unlock
# Answers a question that is not the last one.
lock-continue = Continue
lock-timed-out = Checking took too long. Try again.
lock-could-not-start = Passwords cannot be checked right now. Try again.
lock-failed = Incorrect password. Try again.
lock-cancelled = Password change cancelled
lock-password-change-required = Password change required
lock-password-expired = Your password has expired. Change it to unlock, or cancel to remain locked.
lock-change-password = Change password
lock-cancel = Cancel

## Wallpaper picker

wallpaper-title = Wallpaper
# Pictures from the person's own folders, and those installed for everyone.
wallpaper-yours = Your pictures
wallpaper-installed = Installed
wallpaper-add = Add pictures…
# Name of the picture filter in the file chooser.
wallpaper-filter = Pictures
# Canopa's own wallpaper, and the color shown instead of a picture.
wallpaper-default-picture = Canopa
wallpaper-solid-color = Solid color
# The displays do not all show the same picture.
wallpaper-mixed = Different on each display
# The displays a choice applies to.
wallpaper-displays = Displays
wallpaper-all-displays = All displays
# How a picture fills a display.
wallpaper-fit = Fit mode
wallpaper-fit-fill = Fill
wallpaper-fit-fit = Fit
wallpaper-fit-stretch = Stretch
wallpaper-fit-center = Center
# Back to the wallpaper in place when the window opened.
wallpaper-revert = Revert
# The same with several displays: it restores each of them.
wallpaper-revert-all = Revert all
# While the folders are read, when that takes long.
wallpaper-looking = Looking for pictures…
# Beside the picture shown now, while a slideshow runs.
wallpaper-slideshow = Slideshow
# The same, when a picture chosen for one display ends it on all of them.
wallpaper-slideshow-ends = Choosing a picture stops the slideshow everywhere
wallpaper-unavailable = The wallpaper service is not running
wallpaper-start = Start
wallpaper-retry = Try again
wallpaper-starting = Starting…
wallpaper-start-failed = The wallpaper service could not start
# $name is a picture's name.
wallpaper-picture-failed = This picture cannot be shown
wallpaper-change-failed = The wallpaper could not be changed
wallpaper-add-failed = These pictures could not be added
wallpaper-add-some-failed = Some pictures could not be added

## canopa-session
session-already-running = A compositor session is already running; log out before starting Canopa
session-not-installed = Install the Canopa desktop and compositor packages first

## canopa-idle
idle-not-installed = { $program } is not installed in PATH
idle-already-running = Canopa idle supervisor is already running for this display
idle-locker-missing = Install canopa-lock beside canopa-idle
idle-coordinator-unavailable = The selected session's Canopa lock and sleep listener is not running; start canopa-lock.service first
idle-suspend-timeout = The suspend request timed out
idle-config-missing = No Stasis configuration; create one with canopa idle init
idle-config-invalid = The Stasis configuration must be a regular file of at most 1 MiB
idle-stasis-exited = Stasis stopped: { $status }
idle-coordinator-stopped = The Canopa lock and sleep listener stopped
