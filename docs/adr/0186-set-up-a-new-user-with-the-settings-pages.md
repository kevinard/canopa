# 0186. Set up a new user with the Settings pages

Status: accepted

## Context

A new user reached a working desktop without being asked for a language, a keyboard,
a network or a time zone. The keyboard started as `us` whatever the computer used.
Settings already has a page for each of these. A separate setup program would have to
write, translate and test them again, and the two would drift apart.

## Decision

`canopa-settings setup` shows the Settings pages Region & language, Keyboard &
pointer, Network, Date & time, Privacy and Personalization as steps over the whole
screen. A step is the page itself: only the surroundings differ (the list of steps
instead of the sidebar, Back, Skip and Next instead of the page's footer). Next saves
the edits of a page that has a Save button. The few controls that need the running
desktop or lead to another page are left out.

It runs once, before the desktop. `init-session` treats a missing `niri.kdl` as a
user's first login: it leaves `$XDG_STATE_HOME/canopa/setup-pending` and starts
`niri-input.kdl` with the keyboard localed reports. `canopa-setup.service` runs while
that file exists, and the Shell, Notify, the locker and `graphical-session.target`
wait for it. Finishing or closing the setup removes the file and passes the chosen
`LANG` and formats to the user manager and D-Bus activation.

Creating the account stays with the installer.

## Consequences

- A change to one of these pages changes the setup too. A page that links to another
  page or needs the Shell has to say what the setup does with it.
- A setup that fails does not hold up the login: the desktop starts, and the next
  login shows the setup again.
- Portals, autostart entries and notifications are not available during the setup.
- The wallpaper and the authorization prompt start before the setup, so the prompt
  uses the system's language until the next login.
- Existing users have a `niri.kdl` and never see the setup. Deleting it counts as a
  first login.
