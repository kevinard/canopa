# Canopa Settings. English is the source language.

## Window and sidebar

settings-window-title = Canopa Settings
# The small line above the sidebar heading.
settings-sidebar-navigation = Settings pages
settings-sidebar-pages = Pages
settings-search-placeholder = Search settings
settings-search-none = No matching settings
# Read by screen readers while searching. $count is the number of pages found.
settings-search-found = { $count ->
    [one] { $count } matching page
   *[other] { $count } matching pages
}

## Sidebar groups

settings-group-devices = Devices
settings-group-input = Input
settings-group-appearance = Appearance
settings-group-system = System
settings-group-desktop = Desktop
# Debug builds only.
settings-group-developer = Developer

## Pages: the title in the sidebar and page header, the description under it,
## and search keywords. Keywords are a comma-separated lowercase list of words
## people may type in your language; the English keywords and titles always
## match too, so translate the meaning rather than every English word.

settings-page-displays-title = Displays
settings-page-displays-description = Manage connected monitors and save display layouts.
settings-page-displays-keywords = monitor, screen, resolution, refresh rate, scale, rotation, position, arrangement, profile, dock, night light, blue light, color temperature, warm

settings-page-input-title = Keyboard & pointer
settings-page-input-description = Adjust keyboard, mouse, and touchpad behavior.
settings-page-input-keywords = keyboard, layout, xkb, repeat, mouse, touchpad, trackpad, pointer, tap to click, natural scrolling, left-handed, compose, caps lock, language

settings-page-network-title = Network
settings-page-network-description = Connect to Wi-Fi, wired networks and VPNs, and share a hotspot.
settings-page-network-keywords = wifi, wi-fi, wireless, internet, ethernet, wired, cable, ip address, dns, dhcp, vpn, wireguard, openvpn, ipsec, hotspot, tethering, eduroam, enterprise, 802.1x, certificate, metered, proxy, airplane

settings-page-bluetooth-title = Bluetooth
settings-page-bluetooth-description = Pair and connect headphones, keyboards, mice and other wireless devices.
settings-page-bluetooth-keywords = wireless, pair, pairing, headphones, headset, earbuds, speaker, keyboard, mouse, controller, gamepad, phone, battery, discoverable, visible, trust, forget, pin

settings-page-printers-title = Printers
settings-page-printers-description = Add printers, choose your default and manage print jobs.
settings-page-printers-keywords = print, printing, cups, queue, jobs, test page, ipp, airprint, driverless, scanner

settings-page-sound-title = Sound
settings-page-sound-description = Choose speakers and microphones, and set application volumes.
settings-page-sound-keywords = audio, volume, speakers, headphones, headset, microphone, input level, output, mute, balance, hdmi, bluetooth, a2dp, hfp, profile, applications, alert sound, notification sound

settings-page-personal-title = Personalization
settings-page-personal-description = Choose how your desktop and lock screen look and feel.
settings-page-personal-keywords = appearance, theme, dark, light, accent, color, wallpaper, background, lock screen, clock, text size, font, icons, cursor, motion, animation

settings-page-accessibility-title = Accessibility
settings-page-accessibility-description = High contrast, zoom, larger text and cursor, reduced motion, typing help and the screen reader.
settings-page-accessibility-keywords = a11y, contrast, high contrast, text size, larger text, cursor, pointer size, motion, animation, screen reader, orca, vision, zoom, magnifier, sticky keys, slow keys, bounce keys, on-screen keyboard

settings-page-power-title = Power
settings-page-power-description = Battery, power mode, brightness, the lid and idle timeouts.
settings-page-power-keywords = battery, health, charge, power mode, power profile, power saver, performance, brightness, backlight, lid, power button, idle, sleep, suspend, hibernate, lock, screen off, timeout, stasis

settings-page-date-time-title = Date & time
settings-page-date-time-description = Set the time zone, network time and the 12- or 24-hour clock.
settings-page-date-time-keywords = date, time, clock, time zone, timezone, ntp, network time, automatic, location, 12-hour, 24-hour, am, pm

settings-page-region-title = Region & language
settings-page-region-description = Choose your language and formats, and the system's language and keyboard.
settings-page-region-keywords = language, locale, formats, date format, number format, currency, measurement, metric, country, keyboard layout, login screen, translation

settings-page-users-title = Users
settings-page-users-description = Change your name, picture and password, and manage other accounts.
settings-page-users-keywords = accounts, user, password, picture, avatar, full name, administrator, admin, wheel, add user, remove user, family

settings-page-privacy-title = Privacy
settings-page-privacy-description = Review what applications may use, and what starts when you log in.
settings-page-privacy-keywords = permissions, location, camera, microphone, screenshot, screen sharing, screencast, remote desktop, background, autostart, startup, login items, portal, flatpak, revoke, printing, lockdown, disable

settings-page-notifications-title = Notifications
settings-page-notifications-description = Do not disturb, its schedule, and each application's notifications.
settings-page-notifications-keywords = do not disturb, dnd, quiet, focus, schedule, banners, alerts, alarms, calls, fullscreen, screen sharing, lock screen, mute, sound, applications

settings-page-default-apps-title = Default applications
settings-page-default-apps-description = Choose which applications open web links, mail, music, files and more.
settings-page-default-apps-keywords = browser, web, mail, email, calendar, music, video, photos, images, text editor, file manager, terminal, file types, mime, open with, mimeapps
settings-page-windows-title = Windows
settings-page-windows-description = Choose how windows are laid out and how applications open.
settings-page-windows-keywords = window layout, gaps, columns, window width, maximized, floating, window rules, window bar

settings-page-launcher-title = Launcher
settings-page-launcher-description = Choose search providers and manage clipboard history.
settings-page-launcher-keywords = search, extensions, web search, clipboard, history, applications

settings-page-shortcuts-title = Shortcuts
settings-page-shortcuts-description = Find and edit keyboard shortcuts for your desktop.
settings-page-shortcuts-keywords = keyboard shortcuts, keybindings, hotkeys, bindings, keys, add shortcut, custom

settings-page-widgets-title = Widgets
settings-page-widgets-description = Arrange widgets on your desktop and lock screen.
settings-page-widgets-keywords = bar, panel, modules, layout, lock screen, shell

settings-page-about-title = About
settings-page-about-description = This computer's name, hardware and software.
settings-page-about-keywords = system, information, device name, hostname, computer name, version, operating system, kernel, hardware, model, processor, cpu, memory, ram, graphics, gpu, disk, storage, firmware, firmware update, fwupd, bios, format, encrypt, usb, disks

# Debug builds only.
settings-page-live-example-title = Live page example
settings-page-live-example-description = The live service page pattern on a simulated service.


## Shared controls and the page footer

# Read by screen readers for a drop-down list: "3 of 8".
settings-choice-position = { $position } of { $count }
settings-choice-placeholder = Default
settings-applying = Applying…
settings-footer-label = Page actions
# Reloads only the page shown; other pages keep their edits.
settings-footer-reload = Discard changes
settings-footer-unsaved = You have unsaved changes
settings-footer-save = Save changes
settings-footer-test-displays = Test display changes
settings-read-only = These settings are read-only
settings-close-title = Close without saving?
settings-close-pages = Unsaved changes will be lost on: { $pages }
settings-close-cancel = Keep editing
settings-close-discard = Discard and close
settings-saved = Settings saved.
settings-saved-reload-failed = Saved, but { $programs } did not reload; some applications keep the previous appearance until it restarts
# $page is a page title.
settings-activate-busy = Finish the current change, then open { $page }.
settings-session-required-title = Changes require a Canopa session
settings-session-required = Sign in to the Canopa desktop to save display and input settings.

## Setup, shown once before a new user's first desktop

# Also the window's title.
settings-setup-title = Set up Canopa
settings-setup-language = Language
settings-setup-keyboard = Keyboard
settings-setup-network = Network
settings-setup-time-zone = Time zone
settings-setup-privacy = Privacy
settings-setup-appearance = Appearance
settings-setup-back = Back
# Goes on without changing anything in this step.
settings-setup-skip = Skip
settings-setup-next = Next
settings-setup-finish = Start using Canopa

## Displays

settings-displays-arrangement = Arrangement
settings-displays-arrangement-hint = Drag displays to arrange them. Changes are tested before they are kept.
settings-displays-arrangement-single = Plug in another to arrange them side by side, then reload.
settings-night-light = Night light
settings-night-light-description = Make the displays warmer in the evening.
settings-night-light-connecting = Connecting to Night light…
settings-night-light-missing = Night light is not running. It needs the program canopa-night-light.
settings-night-light-unsupported = No display here lets Canopa change its colors. The compositor or the display may not support it, or another program may control the colors.
settings-night-light-unreadable = The settings file cannot be read, so Night light cannot be changed here.
settings-night-light-schedule = Turn on
settings-night-light-by-hand = By hand
settings-night-light-sunset = Sunset to sunrise
settings-night-light-times = At set times
settings-night-light-tonight = Tonight
settings-night-light-period = { $start } to { $end }
settings-night-light-no-sunset = No sunset known here
settings-night-light-from = From
settings-night-light-to = to
settings-night-light-temperature = Color temperature
settings-night-light-kelvin = { $value } K
settings-displays-login-title = Login screen
settings-displays-login-label = Use this layout when nobody is logged in
settings-displays-login-hint = Save your changes first. Applying it asks for an administrator’s permission.
settings-displays-login-button = Use on login screen
settings-displays-reload-short = Reload
settings-displays-refreshing = Refreshing…
settings-displays-none = No connected displays are available.
settings-displays-changed-while-editing = Displays changed while you were editing. Reload connected displays to update the draft.
settings-displays-positions-hint = Positions use logical pixels.
settings-display-enabled = Enabled
settings-display-numbered = { $number } · { $name }
settings-display-built-in = Built-in display
settings-display-virtual = Virtual display
settings-display-hdmi = HDMI display
settings-display-displayport = DisplayPort display
settings-display-mode = Resolution & refresh rate
# A display mode. $width and $height are pixels, $refresh the refresh rate in hertz.
settings-display-mode-option = { $width } × { $height } · { $refresh } Hz
settings-display-rotation = Rotation
# $scale is a formatted percentage, such as 125%.
settings-display-scale-label = Scale
settings-display-scale-automatic = Automatic ({ $scale })
settings-display-vrr = Variable refresh rate
settings-display-main = Main display
settings-display-main-hint = The first workspace opens here at login
settings-display-x = Horizontal position
settings-display-y = Vertical position
settings-display-exact-position = Exact position
settings-rotation-normal = Normal
settings-rotation-90 = 90°
settings-rotation-180 = 180°
settings-rotation-270 = 270°
settings-rotation-flipped = Flipped
settings-rotation-flipped-90 = Flipped, 90°
settings-rotation-flipped-180 = Flipped, 180°
settings-rotation-flipped-270 = Flipped, 270°
# The 20-second test of new display settings.
settings-trial-title = Keep these display settings?
settings-trial-countdown = { $seconds ->
    [one] Keep these display settings? Reverting in { $seconds } second.
   *[other] Keep these display settings? Reverting in { $seconds } seconds.
}
settings-trial-keys = Ctrl+Enter keeps changes. Escape reverts.
settings-trial-revert = Revert
settings-trial-keep = Keep changes

## Keyboard & pointer

settings-input-keyboard = Keyboard
settings-input-mouse = Mouse
settings-input-touchpad = Touchpad
settings-input-variants = Variants (optional, in the same order)
settings-input-options = XKB options (for example grp:alt_shift_toggle)
# $delay is in milliseconds.
# $speed is a number from -1 to 1.
settings-input-repeat-delay-label = Repeat delay
settings-input-repeat-delay-value = { $delay } ms
settings-input-repeat-rate-label = Repeat rate
settings-input-repeat-rate-value = { $rate } keys/s
settings-input-pointer-speed-label = Pointer speed
settings-input-touchpad-speed-label = Touchpad speed
settings-input-speed-default = Default
settings-input-layouts-search = Search layouts…
settings-input-layouts-none = No layout matches your search.
settings-input-layout-add = Add
settings-input-layouts-add-label = Add a layout
settings-input-layout-remove = Remove
settings-input-layout-first = Default
settings-input-layout-only = Add another layout to switch between them.
settings-input-layouts-codes = Layout codes
settings-input-layout-make-default = Make default
settings-input-switch = Switch layouts with
settings-input-compose = Compose key
settings-input-compose-hint = Press it, then two characters, to type one such as é or œ.
settings-input-caps = Caps Lock key
settings-input-key-none = Not set
settings-input-keys-alt-shift = Alt + Shift
settings-input-keys-ctrl-shift = Ctrl + Shift
settings-input-keys-shifts = Both Shift keys
settings-input-key-right-alt = Right Alt
settings-input-key-right-ctrl = Right Ctrl
settings-input-key-right-super = Right Super
settings-input-key-menu = Menu
settings-input-caps-unchanged = Caps Lock
settings-input-caps-also-escape = Escape (Shift for Caps Lock)
settings-input-caps-swap-escape = Swap with Escape
settings-input-caps-nothing = Nothing
settings-a11y-text-size-label = Text size
settings-a11y-text-size-default = Default ({ $size })
settings-a11y-cursor-size-label = Cursor size
settings-input-left-handed = Left-handed buttons
settings-input-mouse-natural-scroll = Natural scrolling for mouse
settings-input-tap = Tap to click
settings-input-touchpad-natural-scroll = Natural scrolling for touchpad
settings-input-disable-while-typing = Disable touchpad while typing
settings-power-key-unsaved-input = Save or reload your Keyboard & pointer edits before changing the power button.
settings-power-key-applied = Power button setting applied.

## Accessibility

settings-a11y-seeing = Seeing
settings-a11y-motion = Motion
settings-a11y-screen-reader = Screen reader
settings-a11y-high-contrast = High contrast
settings-a11y-high-contrast-hint = Black and white surfaces with full-strength text and borders.
# $scale is a formatted percentage.
settings-a11y-reduced-motion = Reduce motion in Canopa and in applications
settings-a11y-orca-label = Orca screen reader
settings-a11y-orca-hint = Reads Settings, the launcher, Files, the bar and notifications aloud. Starts at every login.
# $package is a package name.
settings-a11y-assistant-missing = Not installed. Install the { $package } package with your software manager, then reopen this page.
settings-a11y-assistant-no-service = Canopa’s user service for it isn’t installed.
settings-a11y-unsaved-input = Save or reload your Keyboard & pointer edits first.
settings-a11y-zoom = Zoom
settings-a11y-zoom-hint = Magnifies the screen around the pointer. Super, Alt and the mouse wheel change it at any time.
settings-a11y-zoom-off = Off
settings-a11y-zoom-needs-session = Zoom is available in a Canopa session.
settings-a11y-typing = Typing
settings-a11y-typing-needs-session = Sticky, slow and bounce keys are available in a Canopa session.
settings-a11y-sticky-keys = Sticky keys
settings-a11y-sticky-keys-hint = Press Shift, Ctrl, Alt or Super before the key, not with it. Press it twice to keep it on.
settings-a11y-slow-keys = Slow keys
settings-a11y-slow-keys-hint = A key counts only when held.
settings-a11y-slow-keys-delay = Hold for
settings-a11y-bounce-keys = Bounce keys
settings-a11y-bounce-keys-hint = Ignore quick repeats of the same key.
settings-a11y-screen-keyboard = On-screen keyboard
settings-a11y-screen-keyboard-hint = Appears when a text field has the focus.
# $size is in pixels.
settings-cursor-size-default = Default ({ $size } px)
settings-cursor-size-pixels = { $size } px
settings-cursor-needs-session = The cursor can be changed in a Canopa session.
settings-cursor-unsaved-input = Save or reload your Keyboard & pointer edits before changing the cursor.
settings-cursor-applied = Cursor applied. Applications already open may keep the old one.
settings-motion-windows-label = Reduce window and workspace animations
settings-motion-windows-hint = Opening, closing and moving windows, and switching workspaces.
settings-a11y-reduced-motion-hint = Panels, menus and transitions here and in applications that follow the setting.
settings-motion-needs-session = Compositor motion is editable in a Canopa session with a managed Niri configuration.
settings-compositor-motion-unsaved-shortcuts = Save or discard your shortcut edits before changing compositor motion.
settings-compositor-motion-saved = Compositor motion settings saved.

## Personalization

settings-personal-appearance = Appearance
settings-personal-lock-screen = Lock screen
settings-window-layout = Layout
settings-window-layout-saved = Window layout applied.
settings-window-layout-reset = Use the Canopa layout
settings-window-gaps = Space around windows
settings-window-gaps-none = None
settings-window-gaps-small = Small
settings-window-gaps-medium = Medium
settings-window-gaps-comfortable = Comfortable
settings-window-gaps-large = Large
settings-window-center = Center the focused column
settings-window-center-never = Never
settings-window-center-on-overflow = When it does not fit
settings-window-center-always = Always
settings-window-width = New windows open at
settings-window-width-third = One third
settings-window-width-half = Half
settings-window-width-two-thirds = Two thirds
settings-window-width-full = Full width
settings-window-bar = Window bar
settings-window-bar-detail = The names of the workspace's windows above them. Shown on demand, it slides in when the pointer touches the top edge, while you move between windows with the keyboard, or with Super+Shift+B.
settings-window-bar-always = Always shown
settings-window-bar-on-demand = Shown on demand
settings-window-bar-off = Off
settings-window-applications = Applications
settings-window-applications-add = Add an application
settings-window-applications-choose = Choose…
settings-window-applications-note = Windows already open keep their size.
settings-window-opening-maximized = Maximized
settings-window-opening-floating = Floating
settings-personal-light = Light appearance
settings-personal-accent = Accent color (optional, #RRGGBB)
settings-personal-wallpaper = Choose wallpaper…
settings-personal-wallpaper-file = From a file…
settings-personal-wallpaper-file-title = Choose a wallpaper picture
settings-personal-wallpaper-file-filter = Pictures (JPEG, PNG)
# $folder is a path.
settings-personal-wallpaper-hint = Preview and set a picture for each monitor.
settings-personal-fonts = Fonts
settings-personal-font-interface = Interface
settings-personal-font-monospace = Fixed width
# The choice of no fixed-width font of one's own.
settings-personal-font-system = System default
# The choice of no lock screen font of one's own.
settings-personal-font-same = Same as the interface
settings-personal-font-search = Search fonts
settings-personal-font-none = No installed font matches.
settings-personal-font-more = { $count ->
    [one] { $count } more font. Type to find it.
   *[other] { $count } more fonts. Type to find one.
}
settings-personal-icons = Icons
settings-personal-icons-none = No icon theme is installed.
settings-personal-icons-applied = Icon theme applied.
settings-personal-themes-loading = Reading the installed themes…
settings-personal-cursor = Cursor
settings-personal-cursor-system = System default
settings-personal-lock-picture = Picture
settings-personal-lock-picture-account = Same as your account
settings-personal-lock-picture-own = Only for the lock screen
settings-personal-lock-clock = Clock
settings-personal-lock-date = Date
settings-personal-lock-font = Font
settings-personal-format-region = Follows Region & language
settings-personal-format-custom = Custom…
settings-personal-format-pattern = Format
# Under a strftime pattern the person typed; $example is what it gives now.
settings-personal-format-shows = Shows { $example }
settings-personal-format-invalid = Not a valid strftime pattern, such as %H:%M.
settings-personal-edit-lock-widgets = Edit lock screen widgets…
settings-personal-accent-label = Accent color
settings-personal-accent-custom = Custom color
settings-personal-accent-custom-hint = Any #RRGGBB color. Leave empty for the Canopa green.
settings-accent-default = Canopa green
settings-accent-blue = Blue
settings-accent-purple = Purple
settings-accent-pink = Pink
settings-accent-red = Red
settings-accent-orange = Orange
settings-accent-yellow = Yellow
settings-accent-teal = Teal
settings-input-advanced = Layout codes and other options
settings-personal-wallpaper-label = Wallpaper
settings-personal-dimming-label = Background dimming
settings-personal-lock-widgets-label = Lock screen widgets
settings-personal-lock-widgets-hint = Choose what the lock screen shows and where.
settings-wallpaper-stopped = Wallpaper launcher stopped unexpectedly.
settings-alert-sounds-updated = Notification sounds updated.

## Power: idle manager

settings-idle-connecting = Connecting to the idle manager…
# $state and $profile are the idle manager's own names. $paused is yes or no.
settings-idle-status = State: { $state }    Profile: { $profile }    Paused manually: { $paused ->
    [yes] yes
   *[no] no
}
settings-idle-unavailable = Idle manager unavailable: { $error }
settings-idle-policy-updated = Idle policy updated.
settings-idle-profile-selected = Idle profile selected.
settings-saved-idle-not-running = Settings saved. No idle daemon is running; Stasis uses these timeouts when it starts.
settings-lid-saved-idle-failed = The lid choice was saved, but the idle timeouts were not: { $error }

## Launcher and shortcuts notices

settings-launcher-saved = Launcher preferences saved.
settings-clipboard-saved = Clipboard settings saved.
settings-shortcuts-saved = Keyboard shortcuts saved.

## Live pages: pages that follow a system service and apply each change at once.
## $service is a service name, such as NetworkManager or BlueZ.

settings-live-connecting = Connecting to { $service }…
settings-live-stopped = Lost the connection to { $service }.
settings-live-unavailable-title = Not available right now
# $reason is a sentence explaining why, possibly empty.
settings-live-unavailable = This page works once { $service } is running. If it isn’t installed, install it with your software manager, then try again.
settings-live-try-again = Try again
settings-live-retry = Retry
settings-live-dismiss = Dismiss
# Service errors shown on a control.
settings-error-not-authorized = The system did not allow this change.
settings-error-timed-out = The system did not answer in time.
settings-error-bus = The system bus is not reachable.

## Service errors. "Invalid" messages repeat what a system service refused.

settings-error-setting-changed = The setting changed. Try again.
# $what is the English name of a value, used only for values Canopa does not know.
settings-error-invalid-value = That is not a valid { $what }.
settings-invalid-device-name = That is not a valid device name.
settings-invalid-host-name = That is not a valid host name.
settings-invalid-full-name = That is not a valid full name.
settings-invalid-user-name = That is not a valid user name.
settings-invalid-picture = That is not a valid picture.
settings-invalid-language = That is not a valid language.
settings-invalid-formats = Those are not valid formats.
settings-invalid-keyboard-layout = That is not a valid keyboard layout.
settings-invalid-printer-name = That is not a valid printer name.
settings-invalid-printer-address = That is not a valid printer address.
settings-invalid-time-zone = That is not a valid time zone.
settings-invalid-time-before-1970 = The time cannot be before 1970.
settings-invalid-request = The request was not valid.
settings-invalid-dns = A DNS server is not a valid address.
settings-invalid-wifi-password = A Wi-Fi password has 8 to 63 characters.
settings-invalid-hotspot-password = A hotspot password has 8 to 63 characters.
settings-invalid-network-name = A network name has 1 to 32 bytes.
settings-invalid-preshared-key = A preshared key is not a WireGuard key.
settings-invalid-tunnel-peer = A tunnel needs a peer.
settings-invalid-address = An address is not valid.
settings-invalid-brightness = Brightness must be between 1% and 100%.
settings-invalid-certificate-path = Certificate paths must be UTF-8.
settings-invalid-eap-method = Choose an authentication method.
settings-invalid-password-missing = Enter the password.
settings-invalid-identity-missing = Enter your identity (user name).
# ListenPort, MTU and PersistentKeepalive are WireGuard setting names.
settings-invalid-listen-port = ListenPort is not a port.
settings-invalid-mtu = MTU is not a number.
settings-invalid-manual-address = Manual addressing needs an address.
settings-invalid-connection-name = Name the connection.
settings-invalid-keepalive = PersistentKeepalive is not a number.
settings-invalid-peer-setting = The file has an unknown peer setting.
settings-invalid-section = The file has an unknown section.
settings-invalid-wireguard-file = The file is not a WireGuard configuration.
settings-invalid-gateway = The gateway is not a valid address.
settings-invalid-prefix = The prefix must be a number.
settings-invalid-private-key = The private key is not a WireGuard key.
settings-invalid-address-method = Unknown address method.
settings-invalid-proxy = Write the proxy as host:port.
settings-invalid-wayland-login = A Wayland login is required.
settings-invalid-local-login = An active local login is required.
settings-invalid-keyboard-brightness = Keyboard brightness is above the device’s range.
settings-invalid-missing-file = Choose a certificate or key file that exists.
settings-invalid-tls-files = TLS needs your certificate and private key.
settings-invalid-peer-key = A peer’s public key is not a WireGuard key.
settings-invalid-address-prefix = Write addresses with a prefix, as in 192.168.1.10/24.
settings-invalid-proxy-url = The configuration address must start with http://, https:// or file://.

## Region & language

settings-region-yours = Your language and formats
settings-region-system = System
settings-region-language = Language
settings-region-formats = Formats (dates, numbers, money)
# The name of the C locale, which has no language or country.
settings-region-unspecified-locale = Basic English (C)
settings-region-only-c = Only the basic C language is installed on this computer. An administrator can install more languages.
settings-region-only-c-title = Only one language is installed
settings-region-preview-date = Date
settings-region-preview-time = Time
settings-region-preview-number = Number
settings-region-preview-money = Money
settings-region-preview-measurement = Measurement
# $long is a full date, $short the same date in numbers.
settings-region-preview-dates = { $long } · { $short }
settings-region-metric = Metric
settings-region-us-customary = US customary
# $file is a path.
settings-region-applies = Changes apply at once here, and everywhere after you log out and back in.
settings-region-no-localed = systemd-localed is not running, so the system language and keyboard cannot be shown or changed here.
# $layout is an XKB layout name.
settings-region-keyboard-unset = Not set ({ $layout })
settings-region-system-language = Login screen and new users
settings-region-use-my-layouts-short = Use my layouts
settings-region-login-keyboard = Login screen and console keyboard
settings-region-examples = Examples
settings-region-keyboard-detail = Login screen: { $system }. Yours: { $mine }.
settings-region-system-permission = System changes ask for an administrator’s permission.
# The name of a language Canopa is translated into, written in the current language. $code is its code.
settings-language-name = { $code ->
    [ar] Arabic
    [fr] French
   *[en] English
}
# After the person chooses a language. $language is from settings-language-name.
settings-region-language-applied = Settings now uses { $language }. Restart Files, Notify and the Shell, or log out, to see the change everywhere; other applications follow at your next login.
# $locale is a locale name such as "German (Germany)".
settings-region-language-untranslated = Canopa is not translated into this language ({ $locale }) yet, so Settings stays in English. Other applications follow your choice at your next login.
# $formats is a locale name such as "French (France)".
settings-region-formats-applied = Settings now shows dates and numbers in the { $formats } formats. Restart Files, Notify and the Shell, or log out, to see the change everywhere; other applications follow at your next login.
settings-region-error-no-localed = systemd-localed is not available.
settings-region-error-no-config = There is no configuration folder.
settings-region-error-save = locale.conf could not be saved: { $error }
settings-region-error-not-installed = That language is not installed.

## Date & time

settings-date-time-zone = Time zone
# $zone is a time zone name such as "Europe/Paris".
settings-date-time-zone-unset = Not set (UTC)
# The current date and time. $date is a full date, $time a time with seconds.
settings-date-time-now = { $date } · { $time }
settings-date-time-locate = Use my location
settings-date-time-locate-hint = Looks up this computer’s location once to set its time zone.
settings-date-time-locate-label = Set from my location
settings-date-time-zone-search = Find a time zone (city or region)
settings-date-time-zone-none = No time zone matches.
settings-date-time-zone-in-use = In use
settings-date-time-zone-use = Use
settings-date-time-clock = Network time
settings-date-time-ntp = Set the time automatically from the network
settings-date-time-ntp-off = Off: the clock keeps the time set below.
settings-date-time-ntp-synchronized = The clock is synchronized.
settings-date-time-ntp-waiting = Waiting for a time server…
settings-date-time-ntp-missing = No network time service (systemd-timesyncd, chrony or ntpd) is installed.
# The fields take these exact forms whatever the language.
settings-date-time-date-field = Date (YYYY-MM-DD)
settings-date-time-time-field = Time (HH:MM)
settings-date-time-set = Set date and time
settings-date-time-bad-entry = Enter the date as YYYY-MM-DD and the time as HH:MM.
settings-date-time-local-rtc = The hardware clock keeps local time, as Windows does; this can confuse daylight saving changes.
settings-date-time-not-running = systemd-timedated did not answer.
settings-date-time-location-denied = Location access is not allowed for Canopa Settings.
settings-date-time-location-timeout = The location could not be found in time.
settings-date-time-location-unavailable = The location is not available.
settings-date-time-no-tzdata = The time zone table (tzdata) is not installed.
settings-date-time-no-zone-here = No time zone matches this location.

## Clock format (Date & time page)

settings-clock-format = Clock format
settings-clock-format-label = Time format
settings-clock-reading = Reading config.kdl…
settings-clock-unreadable = The clock formats are set in config.kdl, which could not be read: { $error }
# Clocks follow the language's formats chosen on Region & language.
settings-clock-automatic = Automatic
# $example is 2:30 PM written as the choice writes it.
settings-clock-24 = 24-hour ({ $example })
settings-clock-12 = 12-hour ({ $example })
settings-clock-automatic-24 = Automatic follows Region & language, which uses a 24-hour clock ({ $example }).
settings-clock-automatic-12 = Automatic follows Region & language, which uses a 12-hour clock ({ $example }).
settings-clock-applies = For the bar clock and the lock screen. Applies at once.
# $place is settings-clock-place-shell or settings-clock-place-lock; $format a pattern such as %H.%M.
settings-clock-custom = { $place } uses its own format, { $format }, which is kept.
# $name is the clock module's name in config.kdl.
settings-clock-place-shell = Shell clock “{ $name }”
settings-clock-place-lock = Lock screen
settings-clock-updated = Clock format updated.

## Network

settings-cancel = Cancel
settings-network-not-running = No network service is running.
# The live page's service name, as in "Connecting to NetworkManager or iwd…".
settings-network-service = NetworkManager or iwd
settings-network-error-changed = The connection changed. Try again.
settings-network-error-timed-out = NetworkManager did not answer in time.
settings-network-needs-password = This network needs a password.
settings-network-question-gone = NetworkManager no longer needs this.
settings-network-import-unknown-kind = Settings could not tell which VPN this file is for.
settings-network-import-timed-out = Importing took too long.
settings-network-import-needs-nmcli = nmcli is needed to import this VPN file.
# $error is nmcli's own message.
settings-network-import-failed = The VPN file could not be imported: { $error }
settings-network-no-agent = Settings could not offer NetworkManager its secret agent; connections that ask for a password each time cannot connect from here.
# Wi-Fi security, as chosen when joining a network.
settings-network-security = Security
settings-network-security-open = Open
settings-network-security-personal = WPA/WPA2 Personal
settings-network-security-sae = WPA3 Personal
settings-network-security-enterprise = WPA-Enterprise
settings-network-eap = Authentication
settings-network-eap-tls = TLS (certificate)
settings-network-phase2 = Inner authentication
settings-network-identity = Username
settings-network-anonymous = Anonymous identity
settings-network-ca = CA certificate
settings-network-domain = Server domain
settings-network-certificate = Your certificate
settings-network-private-key = Your private key
settings-network-key-password = Private key password
settings-network-password = Password
settings-network-wifi-password = Wi-Fi password
settings-network-open-if-empty = Leave empty for an open network
settings-network-remember = Remember password
settings-network-choose = Choose…
# Titles of the file chooser.
settings-network-choose-ca = Choose the CA certificate
settings-network-choose-certificate = Choose your certificate
settings-network-choose-key = Choose your private key
settings-network-choose-vpn = Choose a VPN file
settings-network-name = Network name
# $network is a Wi-Fi network name.
settings-network-join = Join
settings-network-connect = Connect
settings-network-disconnect = Disconnect
settings-network-connecting = Connecting…
settings-network-connecting-to = Connecting to { $network }
settings-network-disconnected = Disconnected
settings-network-question-title = Sign-in needed
# $connection is a connection name.
settings-network-question = NetworkManager needs this to connect { $connection }.
settings-network-question-retry = The previous answer for { $connection } was not accepted. Try again.
settings-network-question-hint = Settings passes this to NetworkManager and does not keep it.
settings-network-no-wifi = No Wi-Fi device.
settings-network-wifi-hardware-off = A hardware switch or airplane-mode key turned Wi-Fi off.
settings-network-none-found = No networks found yet.
settings-network-iwd-not-running = iwd is not running.
settings-network-networkd-not-running = systemd-networkd is not running.
settings-network-needs-manager = VPN and hotspot need NetworkManager.
settings-network-needs-provisioning = { $network } needs a provisioning file in /var/lib/iwd.
settings-network-no-saved = No saved networks.
# A saved network that is not nearby. $security is settings-network-ap-*.
settings-network-forget-network = Forget this network
settings-network-connected = Connected
settings-network-wired-networkd-hint = Addresses and DNS are set in /etc/systemd/network.
settings-network-wired-unplugged = Cable unplugged
settings-network-no-vpn = No VPN connections.
settings-network-wg-name = Name
settings-network-wg-addresses = Addresses (for example 10.0.0.2/24)
settings-network-wg-dns = DNS servers (optional)
settings-network-wg-peer = Peer public key
settings-network-wg-endpoint = Peer endpoint (host:port)
settings-network-wg-allowed = Allowed IPs (for example 0.0.0.0/0)
settings-network-add = Add
settings-network-import-file = Import file…
settings-network-hotspot = Hotspot
settings-network-hotspot-stop = Stop the hotspot
settings-network-hotspot-start = Start the hotspot
settings-network-hotspot-password = Password (8 to 63 characters)
settings-network-hotspot-hint = Wi-Fi disconnects while the hotspot is on.
settings-network-autoconnect = Connect automatically
settings-network-metered = Metered
settings-network-metered-auto = Automatic
settings-network-metered-yes = Yes
settings-network-metered-no = No
settings-network-ip-dhcp = Automatic (DHCP)
settings-network-ip-auto = Automatic
settings-network-ip-manual = Manual
settings-network-ip-disabled = Disabled
settings-network-ip-addresses = Addresses with prefix (for example 192.168.1.10/24)
settings-network-ip-gateway = Gateway
settings-network-ip-dns = DNS servers (empty: from the network)
settings-network-apply = Apply
settings-network-proxy = Proxy
settings-network-proxy-none = No proxy
settings-network-proxy-auto = Automatic (configuration URL)
settings-network-proxy-manual = Manual
settings-network-proxy-server = Proxy server (host:port)
settings-network-proxy-url = Configuration URL (PAC)
settings-network-proxy-hint = Applications that ask the system proxy (PacRunner, libproxy) use this.
settings-network-password-length = A Wi-Fi password has 8 to 63 characters.
settings-network-password-too-short = Use at least 8 characters
settings-network-wrong-password = Wrong password. Check it and try again.
settings-network-connect-failed = Couldn't connect. Check the password and try again.
settings-network-advanced = Advanced
settings-network-system-certificates = System certificates
settings-network-import-needs-plugin = Install NetworkManager’s { $kind } plugin to import this file.
settings-network-not-connected = Not connected
settings-network-reach-internet = Connected to the internet
settings-network-reach-none = No internet
settings-network-sign-in = Sign in required
settings-network-copy = Copy
settings-network-copied = Copied
settings-network-airplane = Airplane mode
settings-network-airplane-on = Airplane mode is on.
settings-network-hardware-blocked = A hardware switch keeps a radio off.
settings-network-wifi-off = Wi-Fi is off.
settings-network-saved-short = Saved
settings-network-a11y-open = open
settings-network-a11y-secured = secured
settings-network-signal-strong = strong signal
settings-network-signal-good = good signal
settings-network-signal-fair = fair signal
settings-network-signal-weak = weak signal
settings-network-in-range = In range
settings-network-out-of-range = Not in range
settings-network-details-of = { $name } details
settings-network-password-for = Password for { $network }
settings-network-show-more = Show { $count } more
settings-network-join-other = Join other network…
settings-network-known = Known networks ({ $count })
settings-network-known-title = Known networks
settings-network-ethernet = Ethernet
settings-network-ethernet-numbered = Ethernet { $number }
settings-network-add-vpn = Add VPN…
settings-network-add-wireguard = WireGuard…
settings-network-hotspot-share = Share this connection
settings-network-hotspot-on = On
settings-network-hotspot-off = Off
settings-network-hotspot-forget = Forget this hotspot
settings-network-forget-vpn = Forget this VPN
settings-network-gone = This network is no longer available.
settings-network-router = Router
settings-network-link-rate = Link rate
settings-network-band = Band
settings-network-band-channel = { $band } · channel { $channel }
settings-network-interface = Interface
settings-network-hardware-address = Hardware address
settings-network-ip-settings = IP settings
settings-network-networkd-file = Addresses come from { $file }.
settings-network-share = Share
settings-network-share-network = Share network
settings-network-show-qr = Show QR code
settings-network-hide-qr = Hide QR code
settings-network-qr-shown = QR code shown
settings-network-qr-label = QR code to join this network
settings-network-qr-hint = Scan to join
settings-network-qr-too-long = This network is too long to share as a QR code.
settings-network-show-password = Show password
settings-network-hide-password = Hide password
settings-network-no-password = No password is saved for this network.

## Service names, in sentences such as "Connecting to the audio server…"

settings-service-power = the power services
settings-service-audio = the audio server
settings-service-permission-store = the portal permission store
settings-service-applications = the application list
settings-error-device-changed = The device changed. Try again.
settings-error-service-timed-out = The service did not answer in time.

## Durations of idle stages

settings-duration-seconds = { $seconds ->
    [one] { $seconds } second
   *[other] { $seconds } seconds
}
settings-duration-minutes = { $minutes ->
    [one] { $minutes } minute
   *[other] { $minutes } minutes
}
settings-duration-hours = { $hours ->
    [one] { $hours } hour
   *[other] { $hours } hours
}
settings-duration-hours-minutes = { $hours ->
    [one] { $hours } hour
   *[other] { $hours } hours
} { $minutes ->
    [one] { $minutes } minute
   *[other] { $minutes } minutes
}
# $duration is one of the durations above.
settings-duration-and-seconds = { $duration } { $seconds ->
    [one] { $seconds } second
   *[other] { $seconds } seconds
}

## Power

settings-battery = Battery
settings-battery-no-upower = Battery information is not available because UPower is not running.
settings-battery-charging = Charging
settings-battery-discharging = On battery
settings-battery-empty = Empty
settings-battery-full = Fully charged
settings-battery-pending-charge = Plugged in, not charging
settings-battery-pending-discharge = Waiting to discharge
settings-battery-unknown = Charge state unknown
# $level is a formatted percentage, $state a charge state above, $time a duration.
settings-battery-status = { $level } · { $state }
settings-battery-status-left = { $level } · { $state } · about { $time } left
settings-battery-status-to-full = { $level } · { $state } · full in about { $time }
# $full and $design are watt-hours.
settings-battery-health-energy = Health: { $capacity } of its original capacity ({ $full } of { $design } Wh)
settings-battery-health = Health: { $capacity } of its original capacity
settings-battery-health-unknown = The battery does not report its health.
settings-battery-cycles = Charge cycles: { $cycles }
settings-power-mode = Power mode
settings-power-status = Battery and power
settings-power-energy = Energy
settings-power-button-title = Power button
settings-power-modes-unavailable = Install and start power-profiles-daemon to choose between power saver, balanced and performance.
settings-power-modes-unavailable-title = Power modes are unavailable
settings-power-mode-current = Current mode: { $mode }
settings-power-mode-saver = Power saver
settings-power-mode-balanced = Balanced
settings-power-mode-performance = Performance
settings-power-error-no-modes = Power modes are not available.
settings-power-error-no-backlight = There is no built-in display backlight.
settings-power-error-brightness = The brightness could not be changed in this session.
settings-power-error-mode = The power mode could not be changed.
settings-brightness = Brightness
settings-power-lid-and-button = Lid and power button
settings-power-lid-closed = When the lid is closed
settings-power-lid-hint = In the Canopa session. While an external display is connected, closing the lid does nothing.
settings-power-button-pressed = When the power button is pressed
settings-power-button-hint = The system setting is usually Power off.
settings-power-button-needs-session = The power button can be changed in a Canopa session.
settings-power-system-setting = Use the system setting
settings-power-suspend = Suspend
settings-power-hibernate = Hibernate
settings-power-lock = Lock the screen
settings-power-nothing = Do nothing
settings-power-off = Power off
settings-idle = Idle
settings-idle-lock-after = Lock the screen after
settings-idle-displays-after = Then turn off the displays after
settings-idle-suspend-after = Then suspend after
settings-idle-displays-after-hint = Counted from when the screen locks.
settings-idle-suspend-after-hint = Counted from when the displays turn off.
settings-idle-total = In all, the computer suspends after { $time } without use.
settings-idle-total-pending = Once idle actions run, the computer will suspend after { $time } without use.
# $status is settings-idle-status.
settings-idle-running = Idle daemon: running. { $status }
settings-idle-not-running = Idle actions aren’t running.
settings-idle-optional = Your delays are saved now and apply when the idle service, Stasis, starts with your session.
settings-idle-pause = Pause idle actions
settings-idle-resume = Resume
settings-idle-profile = Stasis profile
settings-idle-use-profile = Use profile
settings-idle-ac = On AC power
settings-idle-battery = On battery
settings-idle-custom-hint = Idle settings you wrote by hand are kept.

## Users

settings-users-not-running = AccountsService is not running.
settings-users-timed-out = AccountsService did not answer in time.
settings-users-changed = The account changed. Try again.
settings-users-gone = The account no longer exists.
settings-users-last-administrator = Another account must be an administrator first.
settings-users-own-password = Change your own password with your current one.
settings-users-remove-self = You cannot remove the account you are using.
settings-users-yours = Your account
settings-users-role-administrator = Administrator
settings-users-role-standard = Standard account
settings-users-others = Other users
settings-users-unknown-me = AccountsService does not know your account.
settings-users-no-others = No other accounts.
settings-users-others-hint = Changing other accounts asks for an administrator’s password.
# $name is the user name; $administrator is yes or no.
settings-users-me = { $administrator ->
    [yes] { $name } · Administrator
   *[no] { $name } · Standard account
}
settings-users-full-name = Full name
settings-users-user-name = User name
settings-users-save-name = Save name
# $file is a path.
settings-users-choose-picture = Choose a picture
settings-users-choose-picture-button = Choose picture…
settings-users-remove-picture = Remove
settings-users-picture-label = Picture
settings-users-picture-initials = None. Your initials are shown instead.
settings-users-picture-custom = A custom picture is set.
settings-users-password-title = Password
settings-users-picture-hint = A PNG or JPEG picture up to 2 MB and 2048 pixels a side, as the login screen shows.
settings-users-picture-unreadable = The picture cannot be read.
settings-users-picture-not-file = Choose an image file.
# $size is a formatted size.
settings-users-picture-too-large = Choose a picture smaller than { $size }.
settings-users-picture-format = Choose a PNG or JPEG picture.
settings-users-picture-too-big = Choose a picture at most { $pixels } pixels wide and high.
settings-users-administrator = Administrator
settings-users-administrator-toggle = Administrator: can install software and change system settings
settings-users-password-current = Current password
settings-users-password-new = New password
settings-users-password-confirm = New password again
settings-users-password-change = Change password
settings-users-password-changing = Changing…
settings-users-password-changed = Your password was changed.
settings-users-password-hint = Your current password and the system’s password rules are checked before the change.
settings-users-password-mismatch = The new passwords do not match.
# $reason is passwd's English explanation.
settings-users-password-weak = The new password is too weak: { $reason }.
settings-users-password-wrong = The current password is not correct.
settings-users-password-too-soon = The password was changed recently; the system asks to wait before changing it again.
settings-users-password-failed = The password could not be changed.
settings-users-passwd-missing = passwd is not installed.
settings-users-passwd-failed = passwd stopped unexpectedly.
settings-users-passwd-timed-out = Changing the password took too long.
settings-users-remove = Remove…
settings-users-password-at-login = Chooses a new password at the next login
settings-users-password-none = No password
settings-users-locked = Account locked
settings-users-password-set = Has a password
settings-users-ask-new-password = Ask for a new password at next login
# $name is the person's name, $home their home folder.
settings-users-remove-question = Remove { $name }? Their files in { $home } can be kept or deleted.
settings-users-remove-question-no-home = Remove { $name }? Their files in their home folder can be kept or deleted.
settings-users-remove-keep = Remove, keep files
settings-users-remove-delete = Remove and delete files
settings-users-add-open = Add a user…
settings-users-name-rules = Lowercase letters, digits, - and _. The home folder is /home/<user name>.
settings-users-name-invalid = Start with a lowercase letter; use lowercase letters, digits, - and _ (at most 32).
settings-users-add-hint = They choose their password the first time they log in.
settings-users-add = Add

## Notifications

settings-notifications-not-running = Canopa Notify is not running.
settings-notifications-too-old = The running Canopa Notify has no preferences control yet; restart it after updating Canopa.
# $reason is Canopa Notify's explanation.
settings-notifications-refused = Canopa Notify refused the change: { $reason }
settings-notifications-bad-reply = Canopa Notify sent a reply Settings does not understand.
settings-dnd = Do not disturb
settings-dnd-section = Interruptions
# $time is a time of day, possibly with settings-notifications-tomorrow.
settings-dnd-off-until = Off. Turns on at { $time }.
settings-dnd-off = Off. Notifications show banners and play sounds.
settings-dnd-on-manual = On until you turn it off.
settings-dnd-on-schedule = On by the schedule until { $time }.
settings-dnd-on-until = On until { $time }.
settings-dnd-on = On.
settings-notifications-tomorrow = tomorrow { $time }
settings-notifications-later = later
settings-dnd-for-hours = { $hours ->
    [one] For { $hours } hour
   *[other] For { $hours } hours
}
settings-dnd-until-tomorrow = Until tomorrow morning
settings-dnd-quick = Turn on for a while
settings-dnd-schedule = Turn on automatically every day
# "From 22:00 to 07:00", with time choices between.
settings-dnd-from = From
settings-dnd-to = to
settings-dnd-ends-next-morning = The quiet time ends the next morning.
settings-dnd-ends-same-day = The quiet time ends the same day.
settings-dnd-no-days = Choose at least one day for the schedule.
settings-dnd-break-through = While Do not disturb is on, still show
settings-dnd-alarms = Alarms
settings-dnd-calls = Incoming calls
settings-dnd-from-config = These come from config.kdl. Changing them here overrides that file.
settings-dnd-use-config = Use the settings from config.kdl
settings-suppression = Hide banners automatically
settings-suppression-fullscreen = While an application is fullscreen
settings-suppression-sharing = While sharing or recording the screen (content is hidden)
settings-suppression-now-sharing = Banners are hidden now because the screen is being shared.
settings-suppression-now-fullscreen = Banners are hidden now because an application is fullscreen.
settings-suppression-none = Notifications still reach the Notification Center.
settings-notifications-apps = Applications
settings-notifications-apps-hint = Lock-screen visibility applies to urgent notifications, the only ones the lock screen shows.
settings-notifications-no-rules = No application has its own rules yet. Find one below to set them.
settings-notifications-search = Find an application
settings-notifications-reading-apps = Reading installed applications…
settings-notifications-no-match = No other installed application matches.
settings-notifications-reset = Reset
settings-notifications-delivery = Notifications
settings-notifications-delivery-default = Default
settings-notifications-delivery-banners = Show banners
settings-notifications-delivery-center = Notification Center only
settings-notifications-delivery-mute = Mute
settings-notifications-sounds = Play sounds
settings-notifications-lock = On the lock screen
settings-notifications-lock-hide = Hide
settings-notifications-lock-name = Name only
settings-notifications-lock-content = Show content
settings-notifications-configured = config.kdl also sets rules for this application.

## Bluetooth. $name is a device's name.

settings-bluetooth-not-running = BlueZ is not running.
settings-bluetooth-timed-out = The device did not answer in time. Make sure it is on and nearby.
settings-bluetooth-pairing-failed = Pairing did not complete. Check the code on the device and try again.
settings-bluetooth-no-answer = The device did not answer. Make sure it is on and nearby.
settings-bluetooth-already-paired = The device is already paired.
settings-bluetooth-unknown-device = The device is no longer known to BlueZ.
settings-bluetooth-busy = BlueZ is already doing this. Wait a moment and try again.
# $reason is BlueZ's own message.
settings-bluetooth-refused = BlueZ refused: { $reason }
settings-bluetooth-gone = The device is no longer nearby.
settings-bluetooth-other-pairing = Another device is pairing. Finish or cancel it first.
settings-bluetooth-question-gone = The device no longer asks this.
settings-bluetooth-pin-rules = Enter up to 16 letters or digits.
settings-bluetooth-no-answer-needed = This question takes no answer.
settings-bluetooth-kind-headphones = Headphones
settings-bluetooth-kind-headset = Headset
settings-bluetooth-kind-audio = Audio device
settings-bluetooth-kind-keyboard = Keyboard
settings-bluetooth-kind-mouse = Mouse
settings-bluetooth-kind-gamepad = Game controller
settings-bluetooth-kind-tablet = Drawing tablet
settings-bluetooth-kind-phone = Phone
settings-bluetooth-kind-computer = Computer
settings-bluetooth-kind-camera = Camera
settings-bluetooth-kind-printer = Printer
settings-bluetooth-kind-network = Network device
settings-bluetooth-kind-other = Device
settings-bluetooth-pairing = Pairing
settings-bluetooth-pairing-with = Pairing with { $name }…
settings-bluetooth-confirm-code = Does { $name } show this code?
settings-bluetooth-authorize = { $name } wants to pair with this computer.
settings-bluetooth-service = { $name } wants to use a service on this computer.
settings-bluetooth-pair = Pair
settings-bluetooth-unnamed = Unnamed device
settings-bluetooth-unnamed-count = { $count ->
    [one] One unnamed device
   *[other] { $count } unnamed devices
}
settings-bluetooth-power-label = Bluetooth
settings-bluetooth-allow = Allow
settings-bluetooth-pin = PIN
settings-bluetooth-passkey = Passkey
settings-bluetooth-asks-pin = { $name } asks for a PIN.
settings-bluetooth-asks-passkey = { $name } asks for a passkey.
settings-bluetooth-pin-hint = Enter the PIN shown on the device or in its manual. Devices without a screen often use 0000.
settings-bluetooth-passkey-hint = Enter the six digits the device shows.
settings-bluetooth-type-pin = Type this PIN on { $name }, then press Enter on it.
settings-bluetooth-type-code = Type this code on { $name }, then press Enter on it.
settings-bluetooth-digits-typed = { $entered } of { $total } digits typed
settings-bluetooth-connected = Connected
settings-bluetooth-not-connected = Not connected
# $level is a formatted percentage.
settings-bluetooth-battery = Battery { $level }
settings-bluetooth-blocked = Blocked
settings-bluetooth-connect = Connect
settings-bluetooth-disconnect = Disconnect
settings-bluetooth-forget = Forget
settings-bluetooth-trust = Allow it to connect without asking
settings-bluetooth-no-adapter = No Bluetooth adapter found. Check that it is not switched off with a hardware key or blocked by rfkill.
# $name is this computer's Bluetooth name.
settings-bluetooth-visible = Visible to nearby devices as “{ $name }”
settings-bluetooth-searching = Searching for nearby devices…
settings-bluetooth-off-hint = Turn Bluetooth on to connect headphones, keyboards and other devices.
settings-bluetooth-address = Adapter address: { $address }
settings-bluetooth-mine = My devices
settings-bluetooth-none-paired = No paired devices yet.
settings-bluetooth-nearby = Nearby devices
settings-bluetooth-none-nearby = No devices found yet. Put the device in pairing mode and keep it close.
settings-bluetooth-profiles-hint = Audio profiles of headsets are chosen on the Sound page.

## Sound

settings-sound-no-server = No audio server answers (PipeWire or PulseAudio).
settings-sound-output = Output
settings-sound-input = Input
settings-sound-applications = Applications
settings-sound-profiles = Profiles
settings-sound-no-outputs = No output devices.
settings-sound-no-inputs = No input devices.
settings-sound-in-use = In use
settings-sound-use-device = Use this device
# $volume is a formatted percentage.
settings-sound-mute = Mute
settings-sound-volume-label = Volume
settings-sound-balance-label = Balance
settings-sound-balance-centered = Centered
settings-sound-balance-left-value = { $value } left
settings-sound-balance-right-value = { $value } right
settings-sound-input-level = Input level
# $recording is yes or no; $title is what the application plays.
settings-sound-stream = { $recording ->
    [yes] Recording
   *[no] Playing
}
settings-sound-stream-titled = { $recording ->
    [yes] Recording: { $title }
   *[no] Playing: { $title }
}
settings-sound-no-streams = No applications are playing or recording.
settings-sound-no-cards = No sound cards with profiles.
settings-sound-profiles-hint = Choose HDMI or analog output, or for a Bluetooth headset, high-fidelity playback (A2DP) or the headset profile with its microphone (HFP).
settings-sound-alerts = Alert sounds
settings-sound-alerts-toggle = Play notification sounds
settings-sound-alerts-unreadable = Notification sounds are set in config.kdl, which could not be read.
settings-sound-alerts-hint = Applies at once. Canopa Notify plays these sounds.

## Printers

settings-printers = Printers
settings-printers-not-running = The CUPS scheduler is not running.
settings-printers-timed-out = CUPS did not answer in time.
# $program is a command such as lpstat.
settings-printers-tool-missing = { $program } is not installed (the CUPS client tools).
settings-printers-no-helper = cups-pk-helper is not available.
settings-printers-changed = The printer changed. Try again.
# $reason is CUPS's own message.
settings-printers-refused = CUPS refused: { $reason }
settings-printers-needs-ippfind = Searching needs ippfind, from CUPS.
settings-printers-needs-avahi = Searching for printers needs Avahi (avahi-daemon) running.
settings-printers-no-test-page = CUPS’s test page is not installed.
# The title of the test page's print job.
settings-printers-test-job = Test page
# $task is what was tried: add, remove, default, cancel or test.
settings-printers-needs-permission = { $task ->
    [add] Adding the printer
    [remove] Removing the printer
    [default] Choosing the default printer
    [cancel] Cancelling the job
   *[test] Printing the test page
} needs permission. Install cups-pk-helper to ask an administrator, or join CUPS’s system group.
settings-printers-task-failed = { $task ->
    [add] Adding the printer
    [remove] Removing the printer
    [default] Choosing the default printer
    [cancel] Cancelling the job
   *[test] Printing the test page
} failed.
# $error is the CUPS tool's English message.
settings-printers-task-failed-because = { $task ->
    [add] Adding the printer
    [remove] Removing the printer
    [default] Choosing the default printer
    [cancel] Cancelling the job
   *[test] Printing the test page
} failed: { $error }
settings-printers-ready = Ready
# $job is a job name.
settings-printers-printing = Printing { $job }
settings-printers-paused = Paused
settings-printers-paused-because = Paused: { $reason }
# $status is the printer's state above.
settings-printers-default-status = Your default · { $status }
settings-printers-location = Location: { $location }
settings-printers-make-default = Make default
settings-printers-test-page = Print test page
settings-printers-remove = Remove
settings-printers-none = No printers are set up.
settings-printers-jobs = Print jobs
settings-printers-no-jobs = Nothing is waiting to print.
# $number is the job number, $queue the printer.
settings-printers-job = Job { $number } on { $queue }
# $size is a formatted size.
settings-printers-job-mine = Yours · { $size }
settings-printers-job-of = { $user } · { $size }
settings-printers-add-title = Add a printer
settings-printers-search = Search the network
settings-printers-search-label = Printers on this network
settings-printers-searching = Searching…
settings-printers-search-hint = Finds printers that work without a driver (IPP Everywhere, AirPrint).
settings-printers-none-found = No new printers found. Check that the printer is on and on this network.
settings-printers-add = Add
settings-printers-helper-hint = Adding and removing printers asks for an administrator’s permission.
settings-printers-no-helper-hint = Adding and removing printers needs cups-pk-helper, or membership in CUPS’s system group.

## About

settings-about-name = Name
settings-about-hardware = Hardware
settings-about-software = Software
settings-about-device-name = Device name
settings-about-rename = Rename
# $name is the network host name.
settings-about-network-name = Seen as { $name } on the network.
settings-about-no-hostnamed-hint = systemd-hostnamed is not running, so the computer’s name cannot be shown or changed here.
settings-about-no-hostnamed = systemd-hostnamed is not available.
settings-about-name-changed = The name changed. Try again.
settings-about-name-empty = Enter a name for this computer.
settings-about-model = Model
settings-about-processor = Processor
settings-about-memory = Memory
# Installed memory. $value is a number of gibibytes.
settings-about-memory-size = { $value } GiB
settings-about-graphics = Graphics
# A graphics adapter known only by its maker ($vendor), PCI id ($id) or driver.
settings-about-graphics-vendor = { $vendor } graphics
settings-about-graphics-id = Graphics { $id }
settings-about-graphics-driver = Graphics ({ $driver })
settings-about-disk-capacity = Disk capacity
# One disk: its model and formatted size.
settings-about-disk = { $name } ({ $size })
# $total is the capacity of all disks, $disks the list of settings-about-disk.
settings-about-disks = { $total } — { $disks }
settings-about-firmware = Firmware
settings-about-os = Operating system
settings-about-build = Build
settings-about-kernel = Kernel
# The version of an operating system without releases, such as Arch Linux.
settings-about-rolling = Rolling release
settings-about-format-drive = Format or encrypt a drive
settings-about-open-disks = Open Disks
settings-about-not-installed = Not installed

settings-firmware-up-to-date = Up to date
settings-firmware-update = Update…
# $version is the installed version, $update the one that can be installed.
settings-firmware-available = { $version }, { $update } available
# $available is settings-firmware-available.
settings-firmware-restarts = { $available } · restarts the computer
settings-firmware-shuts-down = { $available } · needs a shutdown
settings-firmware-waiting-restart = Restart to finish the update
settings-firmware-waiting-shutdown = Shut down to finish the update
settings-firmware-confirm = Keep the computer plugged in, and don’t turn it off while the update runs.
settings-firmware-confirm-button = Update
settings-firmware-cancel = Cancel
settings-firmware-look = Look for updates
settings-firmware-check = Check now
# $when is relative, such as “2 hours ago”.
settings-firmware-checked = Last checked { $when }
settings-firmware-missing = fwupd is not installed.
settings-firmware-timed-out = fwupd did not answer in time.
settings-firmware-unexpected = fwupd gave an unexpected answer.
settings-firmware-failed = fwupd could not do this.

## Privacy

settings-privacy-store-missing = The portal permission store (xdg-permission-store) is not running.
# $reason is settings-privacy-store-missing.
settings-privacy-store-missing-hint = { $reason } It records what sandboxed applications were allowed through portals.
settings-privacy-not-allowed = The change was not allowed.
settings-privacy-timed-out = The permission store did not answer in time.
settings-privacy-grant-changed = The grant changed. Try again.
settings-privacy-unknown-entry = Unknown autostart entry.
settings-privacy-entry-gone = The entry is gone.
settings-privacy-entry-not-saved = The entry could not be saved.
settings-privacy-entry-not-saved-because = The entry could not be saved: { $error }
settings-error-session-bus = The session bus is not reachable.
settings-privacy-revoke-only = This permission can only be revoked.
settings-privacy-features = Applications may use
settings-privacy-features-hint = Applies to applications that ask through the desktop portal.
settings-privacy-feature-printing = Printing
settings-privacy-feature-saving = Saving files
settings-privacy-feature-opening = Opening other applications
settings-privacy-feature-off = Off for every application
settings-privacy-feature-managed = Your administrator set this policy, so it can’t be changed here.
settings-privacy-portal-missing = Canopa’s portal backend is not running.
settings-privacy-location = Location
settings-privacy-camera = Camera
settings-privacy-microphone = Microphone
settings-privacy-speakers = Speakers
settings-privacy-screenshots = Screenshots
settings-privacy-background = Running in the background
settings-privacy-notifications = Notifications
settings-privacy-screen-sharing = Screen sharing
settings-privacy-remote-desktop = Remote desktop
# $accuracy is the portal's location accuracy.
settings-privacy-location-allowed = { $accuracy ->
    [none] Allowed (no location)
    [country] Allowed (country)
    [city] Allowed (city)
    [neighborhood] Allowed (neighborhood)
    [street] Allowed (street)
   *[exact] Allowed (exact)
}
settings-privacy-restore = Can restore its session without asking
settings-privacy-allowed = Allowed
settings-privacy-denied = Denied
settings-privacy-asks = Asks each time
settings-privacy-allow = Allow
settings-privacy-deny = Deny
settings-privacy-forget = Forget
settings-privacy-permissions = Application permissions
settings-privacy-permissions-hint = Forget an answer to have the application ask again.
settings-privacy-nothing-asked-title = No application has asked for access yet.
settings-privacy-screen-hint = Screen sharing is always asked, never remembered.
settings-privacy-autostart = Start at login
settings-privacy-no-autostart = Nothing starts automatically when you log in.
# $name is an application's name.
settings-privacy-autostart-sandboxed-hint = Added by the application
settings-privacy-autostart-system-hint = Installed for everyone

## Default applications

settings-default-apps-common = Everyday tasks
settings-date-time-zone-placeholder = Paris, Tokyo, New York…
settings-shortcuts-search-placeholder = Lock, terminal, screenshot…
settings-users-full-name-placeholder = Your name as others see it
settings-default-apps-browser = Web browser
settings-default-apps-mail = Mail
settings-default-apps-calendar = Calendar
settings-default-apps-music = Music
settings-default-apps-video = Video
settings-default-apps-photos = Photos
settings-default-apps-text = Text editor
settings-default-apps-files = File manager
settings-default-apps-terminal = Terminal
settings-default-apps-terminal-hint = Programs that run in a terminal open in this one. Without a choice, the first installed terminal is used.
settings-default-apps-none = No installed application opens these.
settings-default-apps-others = Other file types
settings-default-apps-search = File type or extension
settings-default-apps-no-match = No installed application opens a matching type.
settings-default-apps-search-hint = Type a file type such as application/pdf, or an extension such as pdf.
# $file is a path.
settings-default-apps-saved-in = Choices are saved in { $file }, which other desktops and applications read too.
settings-default-apps-no-config = There is no configuration folder ($HOME or $XDG_CONFIG_HOME).
settings-default-apps-not-saved = The choice could not be saved: { $error }
settings-default-apps-unknown-kind = Unknown kind of application.
settings-default-apps-unknown-terminal = Unknown terminal.
settings-default-apps-read-failed = Reading applications failed.

## Display profiles

settings-displays-position-invalid = Display positions must be whole numbers.
settings-profiles = Display profiles
settings-profiles-needs-session = Display profiles are available in the Canopa session.
settings-profiles-reload = Reload display profiles
settings-profiles-intro = Saved layouts for the sets of displays you connect.
settings-profiles-saved-label = Saved profile
settings-profiles-when-changed = When displays change
settings-profiles-manual = Manual only
settings-profiles-suggest = Suggest matching profiles
settings-profiles-automatic = Switch automatically
settings-profiles-save-short = Save
settings-profiles-test-short = Test
settings-profiles-delete-short = Delete
settings-profiles-save-layout-label = Save this layout as
settings-displays-one-connected = One display is connected
settings-displays-apply-note = Changes are tried first. Keep them within 20 seconds, or they go back.
settings-profiles-new-name = New profile name
settings-profiles-saved = Display profiles saved.
settings-profiles-choose = Choose a display profile.
# $error explains why.
settings-profiles-incompatible = This profile cannot be applied here. { $error }
settings-profiles-loading = Loading display profiles…
# A notification when docking. $name is a saved profile.
settings-profiles-offer-title = Display profile available · { $name }
settings-profiles-offer-body = The connected displays match a saved layout.
settings-profiles-offer-review = Review layout

## Errors and results of saving file-backed pages

settings-displays-profile-applied = Display profile applied.
settings-displays-saved = Display settings saved.
settings-displays-reverted = Previous display settings restored.
settings-displays-login-screen-saved = The login screen will use the current display layout.
settings-displays-login-screen-denied = The login screen’s display layout was not changed: authorization was not granted.
settings-displays-login-screen-failed = Could not set the login screen’s display layout: { $error }
settings-error-display-one-enabled = At least one display must remain enabled.
settings-error-display-select = Select at least one connected display.
settings-error-display-select-mode = Select a monitor mode.
settings-error-display-disconnected = A monitor was disconnected; reload displays.
settings-error-display-identity = A monitor’s identity changed; reload displays.
settings-error-display-overlap = Displays { $first } and { $second } overlap. Move one so they only touch.
settings-error-display-session = Display settings are saved only in the Canopa session.
settings-error-display-mode-gone = The selected monitor mode is no longer available.
settings-error-display-profile-mismatch = The connected displays changed; choose a matching profile.
settings-error-display-no-profile = No profile matches the connected displays.
settings-error-display-not-applied = The saved display settings were not applied; the previous file was restored.
settings-error-compositor-reload = Compositor reload failed. Previous settings restored.
settings-error-busy = Another settings operation is active.
settings-error-changed-outside = The settings changed outside this editor; reload before saving.
settings-error-not-owned = The settings file must be a regular file you own; symlinked configuration is read-only.
settings-error-missing = { $path } does not exist. The Canopa session creates it when it starts.
settings-error-symlink = { $path } is a symbolic link, as dotfile managers such as GNU Stow or Home Manager create. Settings does not change linked files, so this page is read-only; edit the file the link points to instead.
settings-error-too-large = The settings exceed the 1 MiB limit.
settings-error-input-layouts = Choose one to eight keyboard layouts.
settings-error-input-speed = Pointer speed must be between -1 and 1.
settings-error-input-repeat = The repeat delay or rate is outside its supported range.
settings-error-input-session = Log into Canopa to save input settings.
settings-error-input-custom = The input include has custom settings; move them to niri-custom.kdl before editing.
settings-error-input-cursor-custom = Custom cursor settings are read-only; keep them in niri-custom.kdl.
settings-error-input-reload = Input reload failed; previous settings restored.
settings-error-shortcuts-session = Log into the Canopa session to edit keyboard shortcuts.
settings-error-shortcuts-no-source = No editable Canopa binding source. Custom Niri configurations are edited in KDL.
settings-error-shortcuts-ambiguous = Ambiguous Canopa binding source. Edit this configuration in Niri’s KDL files.
settings-error-shortcuts-includes-changed = Niri includes changed outside this editor. Reload before saving.
# $key is a key combination such as Mod+T.
settings-error-shortcut-in-include = { $key } is already assigned in a Niri include.
settings-error-shortcut-duplicate = { $key } is assigned to more than one shortcut.
# $action is a shortcut's name.
settings-error-shortcut-invalid = { $action } needs a valid shortcut.
settings-error-launcher-not-loaded = Load launcher preferences before saving.
settings-error-history-limit = Enter a history limit from 1 to { $limit }.
settings-error-history-memory = Enter a memory limit from { $min } to { $max } MiB.
settings-error-bar-exists = A bar with that name already exists.
settings-error-widgets-changed = The shared configuration changed outside the Widgets page. Reload Widgets before saving.
settings-error-bar-name = Enter a bar name of 1 to 80 bytes.
settings-error-bar-limit = This editor can create up to 32 bars.
# $bar is a bar's name.
settings-error-bar-no-monitor = Choose at least one monitor for the bar “{ $bar }”.
settings-error-motion-edited = The compositor motion override was edited outside Settings.
settings-error-window-layout-edited = The window layout lines Settings added to niri.kdl were edited by hand. Remove them or restore them to change the layout here.
settings-error-motion-session = Log into the Canopa session to change compositor motion.
# $reply is the idle manager's answer.
settings-error-idle-no-ack = Stasis did not acknowledge the operation: { $reply }
settings-error-idle-reload = Stasis rejected the reload; the previous file was restored.

## Shortcuts: the names of the shipped keyboard actions

settings-shortcut-open-terminal = Open terminal
settings-shortcut-open-applications = Open Applications
settings-shortcut-quick-settings = Quick settings
settings-shortcut-notification-center = Notification Center
settings-shortcut-toggle-bar = Toggle bar auto-hide
settings-shortcut-open-files = Open Files
settings-shortcut-open-settings = Open Settings
settings-shortcut-lock-screen = Lock screen
settings-shortcut-close-window = Close window
settings-shortcut-maximize-column = Maximize column
settings-shortcut-focus-first-column = Focus first column
settings-shortcut-focus-last-column = Focus last column
settings-shortcut-move-column-to-first = Move column to the start
settings-shortcut-move-column-to-last = Move column to the end
settings-shortcut-stack-window-left = Stack window into the left column or take it out
settings-shortcut-stack-window-right = Stack window into the right column or take it out
settings-shortcut-toggle-tabbed-column = Show column as tabs
settings-shortcut-next-column-width = Next column width
settings-shortcut-previous-column-width = Previous column width
settings-shortcut-fill-available-width = Expand column to the available width
settings-shortcut-center-column = Center column
settings-shortcut-pin-column-left = Pin or unpin the column on the left
settings-shortcut-pin-column-right = Pin or unpin the column on the right
settings-shortcut-fold-pinned-columns = Fold or unfold pinned columns
settings-shortcut-toggle-scratchpad = Show or hide the scratchpad
settings-shortcut-toggle-window-in-scratchpad = Move the window to the scratchpad or back
settings-shortcut-toggle-window-bar = Show or hide the window bar
settings-shortcut-zoom-in = Zoom in
settings-shortcut-zoom-out = Zoom out
settings-shortcut-toggle-zoom = Turn zoom on or off
settings-shortcut-focus-workspace = Go to workspace { $number }
settings-shortcut-move-column-to-workspace = Move column to workspace { $number }
settings-shortcut-toggle-fullscreen = Toggle fullscreen
settings-shortcut-toggle-floating-window = Toggle floating window
settings-shortcut-toggle-overview = Toggle overview
settings-shortcut-log-out = Log out
settings-shortcut-take-screenshot = Take a screenshot
settings-shortcut-capture-screen = Capture screen
settings-shortcut-capture-window = Capture window
settings-shortcut-raise-volume = Raise volume
settings-shortcut-lower-volume = Lower volume
settings-shortcut-mute-speakers = Mute speakers
settings-shortcut-mute-microphone = Mute microphone
settings-shortcut-brightness-up = Brightness up
settings-shortcut-brightness-down = Brightness down
settings-shortcut-keyboard-brightness-up = Keyboard brightness up
settings-shortcut-keyboard-brightness-down = Keyboard brightness down
settings-shortcut-toggle-keyboard-backlight = Toggle keyboard backlight
settings-shortcut-play-or-pause = Play or pause
settings-shortcut-pause-media = Pause media
settings-shortcut-stop-media = Stop media
settings-shortcut-next-track = Next track
settings-shortcut-previous-track = Previous track
settings-shortcuts-loading = Loading keyboard shortcuts…
settings-shortcuts-unavailable = Shortcuts unavailable
settings-shortcuts-intro = Shortcuts you haven’t changed follow Canopa updates.
settings-shortcuts-select-hint = Select a shortcut, then press the keys you want.
settings-shortcuts-search = Search shortcuts
settings-shortcuts-migration = Your shortcuts are stored as a full copy of an older set of defaults. Saving keeps only your changes, so new and updated default shortcuts reach you again. A backup of niri.kdl is kept next to it.
settings-shortcuts-reset = Reset to defaults
settings-shortcuts-reset-hint = Undo every change to the shortcuts above. Your own stay.
settings-shortcuts-reset-short = Reset
settings-shortcuts-list = Desktop shortcuts
settings-shortcuts-group-session = Apps and session
settings-shortcuts-group-windows = Windows and columns
settings-shortcuts-group-workspaces = Workspaces
settings-shortcuts-group-screenshots = Screenshots
settings-shortcuts-group-keys = Media and hardware keys
settings-shortcuts-group-other = Other
settings-shortcut-off-placeholder = Off
settings-shortcut-done = Done
settings-shortcuts-edit-hint = Type keys joined by +, such as Mod+Shift+T. Leave empty to turn it off.
settings-shortcut-change = Change the shortcut for { $action }
settings-shortcut-super = Super
settings-shortcut-clash = Also used by “{ $action }”
settings-shortcut-record-hint = Press the new keys. Esc keeps the current shortcut, Backspace turns it off.
settings-shortcut-unsupported = That key can’t be used here. Try another, or type the shortcut.
settings-shortcut-recording = Press keys…
settings-shortcut-type = Type instead
settings-shortcut-cancel = Cancel
settings-shortcut-add = Add shortcut
settings-shortcuts-group-own = Your shortcuts
settings-shortcut-new = New shortcut
settings-shortcut-new-application = Open an application
settings-shortcut-new-command = Run a command
settings-shortcut-new-app = Choose an application…
settings-shortcut-new-keys = Keys
settings-shortcut-new-add = Add
settings-shortcut-set = Choose keys…
settings-shortcut-remove = Remove
settings-shortcut-command-kind = Command
settings-shortcut-record-own-hint = Press the keys. Esc goes back.
settings-key-ctrl = Ctrl
settings-key-shift = Shift
settings-key-enter = Enter
settings-key-space = Space
settings-key-backspace = Backspace
settings-key-delete = Delete
settings-key-escape = Esc
settings-key-tab = Tab
settings-key-page-up = Page Up
settings-key-page-down = Page Down
settings-key-home = Home
settings-key-end = End
settings-key-print = Print Screen
settings-key-volume-up = Volume Up
settings-key-volume-down = Volume Down
settings-key-mute = Mute
settings-key-mic-mute = Mic Mute
settings-key-play = Play/Pause
settings-key-stop = Stop
settings-key-next = Next Track
settings-key-previous = Previous Track
settings-key-brightness-up = Brightness Up
settings-key-brightness-down = Brightness Down
settings-key-scroll-up = Scroll Up
settings-key-scroll-down = Scroll Down
settings-key-scroll-left = Scroll Left
settings-key-scroll-right = Scroll Right
settings-shortcuts-needs-session = Log into the Canopa session to save keyboard shortcuts.
settings-shortcuts-none-match = No shortcuts match your search.
# $action is a shortcut's name, $key its keys.
settings-error-shortcuts-custom-blocks = Custom top-level binding blocks are read-only. Keep your own bindings in niri-custom.kdl.
settings-error-shortcuts-defaults-include = Canopa defaults that include other files cannot be combined with shortcut changes.
settings-error-shortcuts-not-separable = Your shortcut changes could not be separated from the shipped bindings. Edit niri.kdl in KDL.
settings-error-shortcuts-too-many-includes = Too many Niri includes for the shortcut editor.
settings-error-shortcuts-recursive-includes = Too many or recursive Niri includes.

## Launcher

settings-launcher-intro = Enable extensions and choose their launcher keywords. The launcher picks up saved changes without restarting.
settings-launcher-loading = Loading launcher preferences…
settings-launcher-no-extensions = Start Canopa Shell to discover configured extensions and their latest status.
settings-launcher-keyword = Keyword
# $actions lists an extension's actions.
settings-launcher-actions = Actions: { $actions }
# $status is the extension's own status text.
settings-launcher-status = Last status: { $status }
settings-launcher-web = Web searches
settings-launcher-extensions = Extensions
settings-launcher-web-hint = Nothing is sent to a search engine until you choose a web result.
# $placeholder is the text replaced by the search, {query}.
settings-launcher-default-url = Default search address, with { $placeholder } for the search terms
settings-launcher-search-keyword = Keyword
settings-launcher-search-url = Address, with { $placeholder } for the terms
settings-launcher-add-search = Add keyword
settings-launcher-engine = Search engine
settings-launcher-engine-hint = Used when you search the web from the launcher.
settings-launcher-engine-custom = Custom address
settings-launcher-keywords = Search keywords
settings-launcher-keywords-hint = Type a keyword, then your search: “wiki Paris”.
settings-launcher-no-keywords = No search keywords yet
settings-launcher-remove-named = Remove { $keyword }
settings-launcher-pins = Pins and aliases
# A launcher result with its pin and alias. $pinned is yes or no.
settings-launcher-pin = { $pinned ->
    [yes] { $name } · pinned
   *[no] { $name }
}
settings-launcher-pin-alias = { $pinned ->
    [yes] { $name } · pinned · { $alias }
   *[no] { $name } · { $alias }
}
settings-clipboard = Clipboard history
settings-clipboard-hint = Type clip in the launcher to find recent copies.
settings-clipboard-record = Record clipboard history
settings-clipboard-images = Include images when recording
settings-clipboard-persist = Keep history after the Shell restarts
# $limit is the largest number allowed.
settings-clipboard-limit = Maximum recent entries (1–{ $limit })
settings-clipboard-memory = Maximum memory in MiB ({ $min }–{ $max })
settings-clipboard-loading = Loading clipboard settings…
settings-error-launcher-changed = Launcher preferences changed outside this editor; reload before saving.
settings-error-launcher-keywords = Enabled extension keywords must be unique.
settings-error-launcher-search-keywords = Search keywords must be unique.
settings-error-clipboard-changed = Clipboard preferences changed. Reload saved settings before saving.

## Widgets

settings-widgets-loading = Loading widget layouts…
settings-widgets-saved = Widget layouts saved.
settings-widgets-bar-tab = Bar
settings-widgets-lock-tab = Lock screen
settings-widgets-preview = Preview
settings-widgets-refresh = Detect
settings-widgets-bar = Bar
settings-widgets-edge = Screen edge
settings-widgets-edge-left = Left
settings-widgets-edge-right = Right
settings-widgets-edge-top = Top
settings-widgets-edge-bottom = Bottom
settings-widgets-auto-hide = Hide automatically
settings-widgets-auto-hide-hint = The bar gives its space to windows and slides in when the pointer touches the screen edge.
settings-widgets-preview-monitor = Show for monitor
settings-widgets-preview-scale = Preview scale
settings-widgets-all-monitors = All monitors
settings-widgets-selected-monitors = Selected monitors
settings-widgets-except-monitors = All except selected monitors
settings-widgets-choose-monitor = Choose at least one monitor before saving.
settings-widgets-copy-name = Name for a copy of this bar
settings-widgets-duplicate-bar = Duplicate bar
settings-widgets-remove-bar = Remove bar
settings-widgets-lock-hint = Lock screen changes take effect the next time you lock. Authentication is always available.
settings-widgets-add = Add widget
settings-widgets-zone-heading = { $zone } of the bar
settings-widgets-move-up = Move up
settings-widgets-move-down = Move down
settings-widgets-add-placeholder = Choose a widget to add
# Bar zones.
settings-widgets-zone-start = Start
settings-widgets-zone-center = Center
settings-widgets-zone-end = End
settings-widgets-zone-top = Top
settings-widgets-zone-middle = Middle
settings-widgets-zone-bottom = Bottom
settings-widgets-zone-left = Left
settings-widgets-zone-right = Right
# Lock screen regions.
settings-widgets-region-top-left = Top left
settings-widgets-region-top-center = Top center
settings-widgets-region-top-right = Top right
settings-widgets-region-center-left = Center left
settings-widgets-region-center-right = Center right
settings-widgets-region-bottom-left = Bottom left
settings-widgets-region-bottom-center = Bottom center
settings-widgets-region-bottom-right = Bottom right
settings-widgets-remove-short = Remove
settings-widgets-flow = Arrange this region in a row
settings-widgets-hide = Hide this widget on the preview monitor
settings-widgets-bar-hidden = This bar is hidden on the preview monitor.
settings-widgets-drop-here = Drag widgets here
# Sample content in the lock screen preview; keep it short.
settings-widgets-sample-password = Password · ••••
settings-widgets-sample-user = Sample user
settings-widgets-sample-media = Now playing
settings-widgets-sample-weather = 18 °C · Clear
settings-widgets-sample-keyboard = English (US)
settings-widgets-sample-avatar = Avatar
settings-widgets-unavailable = Widget layouts can’t be read
settings-widgets-arrange = Arrangement
settings-widgets-drag-hint = Drag a widget to move it. Select one to see what else you can do with it.
settings-widgets-shown-on = Show on
settings-widgets-more-bars = More bars
settings-widgets-duplicate-hint = Start a new bar from this one’s widgets.
settings-widgets-duplicate-short = Duplicate
settings-widgets-remove-bar-hint = Removes “{ $bar }” and its widgets.
settings-widgets-last-bar = The only bar can’t be removed.
settings-widgets-any-monitor = Any monitor
settings-widgets-move-left = Move left
settings-widgets-move-right = Move right
settings-widgets-position = Position
settings-widgets-none-selected = Select a widget in the preview to move or remove it.
settings-widgets-all-placed = Every widget is placed
