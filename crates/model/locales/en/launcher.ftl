# The Bugfield launcher, English.

# "OverField" is the game; "Bugfield" names the launcher and the servers. Neither is translated.

# Text shown as it is: a name.
plain = { $text }

## Settings file and server list

settings-no-place = No place to keep settings was found, so they will not be saved.
settings-moved-aside = Your settings did not read; they were moved to { $path } and defaults are in use.
settings-not-loaded = Settings did not load: { $detail }
settings-not-saved = Settings were not saved: { $detail }
server-list-unreadable = The server list did not read: { $detail }

## Title bar and server list

no-server = No server
no-server-hint = Add one
custom-region = Custom
custom-region-offline = Custom · Offline
# A server's region, then that it does not answer.
region-offline = { $region } · Offline
# A server where the game logs in with its own login window, not the launcher's.
custom-region-game-login = Custom · Game login
region-game-login = { $region } · Game login
add-server-title = Add a server by address
add-server = Add
# Ticked: the server is added with the Bugfield login once it shows it supports it; unticked,
# with the game's own login.
add-server-use-bugfield-login = Use Bugfield Login System
add-server-checking = Checking the server…
add-server-no-bugfield-login = This server does not support the Bugfield login. Untick “Use Bugfield Login System” to add it with the game's own login.
# A server the player added, before it goes (with the logins kept for it).
remove-server-question = Remove { $server }?
remove-server = Remove
address-empty = Enter a server address.
address-bad-host = "{ $host }" is not a host name or IPv4 address.
address-bad-port = "{ $port }" is not a port (1 to 65535).
address-too-long = The game takes addresses of up to { $longest } characters, port included.

## Home: notices

notices = Notices
notices-no-server = Add a server to see its notices.
notices-loading = Loading notices…
notices-failed = The server's notices could not be loaded.
notices-none = No notices.
close = Close

## Home: the start button and the line above it

start-game = Start game
start-set-folder = Set game folder
start-choose-server = Choose a server
start-server-offline = Server offline
start-log-in = Log in
start-preparing = Setting up…
start-starting = Starting…
start-install = Install
start-resume = Resume
start-patch = Patch
start-update = Update
start-pause = Pause
# Ends a repair under way.
start-stop = Stop
status-preparing = Setting up OverField for { $server }
status-starting = Opening OverField on { $server }

patch-done = The game is set up for { $server }.

## Home: updating the game's content

status-update-planning = Checking what to download…
# Sizes come written out, e.g. "340.2 MB" of "3.0 GB"; the percent is a whole number.
status-downloading = Downloading { $done } of { $total } ({ $percent }%)
# The speed comes written out too, e.g. "3.4 MB".
status-downloading-at = Downloading { $done } of { $total } ({ $percent }%) · { $speed }/s
# The connection is lost or silent; the launcher goes on by itself once it is back.
status-no-data = Connection lost, trying again… { $done } of { $total } ({ $percent }%)
update-done = The game is up to date.
update-paused = Update paused: what came is kept for next time.
update-unreachable = The update files did not come: { $detail }
# Sizes come written out, e.g. "2.1 GB" and "0.4 GB".
update-no-room = The update needs { $need } and the disk has { $free } free.
update-bad-reply = The server's update files are not as it names them. Try again later.
update-bad-list = The update list came damaged. Try again.
update-bad-file = { $name } came damaged twice. Try again later.
update-busy = The download server is busy. Try again in a few minutes: what came is kept.
update-close-game-first = Close the game first: it reads these files while it runs.

## Home: installing the game

install-folder-prompt = Choose where to install the game
install-done = The game is installed.
install-paused = Install paused: what came is kept for next time.
# Another game is in use meanwhile, so the start button starts that one.
install-paused-apart = Install paused: what came is kept. Resume it in Settings.
install-not-offered = This server does not offer the game. Set the folder of a game you have.
# Sizes come written out, e.g. "28.7 GB" and "12.0 GB".
install-no-room = The game needs { $need } and the disk has { $free } free. Choose another folder.
install-folder-in-use = { $folder } holds other files. Choose an empty folder.
install-unreachable = The game's files did not come: { $detail }

## Home: repairing the game

# Sizes come written out, e.g. "7.0 GB" of "28.8 GB"; the percent is a whole number.
status-checking = Checking { $done } of { $total } ({ $percent }%)
repair-done = { $files ->
    [one] One damaged file was replaced.
   *[other] { $files } damaged files were replaced.
}
repair-nothing = Every game file is as it should be.
repair-stopped = Repair stopped: what came is kept for next time.
repair-not-offered = This server does not offer the game's files, so it cannot repair them.
repair-no-room = The repair needs { $need } and the disk has { $free } free.

## Home: game options

options-open-folder = Open game folder
options-check-files = Check game files
options-repair = Repair game
options-restore = Restore original files
no-game-folder = No game folder chosen
check-ok = Game files are original. Start sets them up for the server you choose.
check-ok-ours = Game files are set up for { $server }.
restore-done = The original game files are back.
restore-nothing = Nothing to restore: the launcher has not changed these game files.
checking-files = Checking the game files…
restoring = Putting the original game files back…

## Settings

settings-title = Settings
settings-subtitle = LAUNCHER
game-folder = Game folder
game-folder-none = Not chosen yet
choose = Choose
change = Change
choose-folder-prompt = Choose the OverField folder
folder-picker-failed = The folder picker did not open: { $detail }
checking-game = Checking the game…
# The game build found in the chosen folder, e.g. 2026-10-24-12-00-58.
game-found = OverField found: game version { $version }
# The folder was not chosen: the launcher found the game Steam installed and uses it.
game-found-in-steam = OverField found in Steam: game version { $version }
# The player chose an empty folder; an Install button stands beside this.
game-folder-free = The game can be installed in { $folder }.
# A Resume button stands beside this.
install-paused-in = Install paused in { $folder }.
after-start = When the game starts
after-start-close = Close the launcher
after-start-minimise = Minimise the launcher
after-start-keep-open = Keep it open
theme = Theme
theme-system = Use system setting
theme-light = Light
theme-dark = Dark
run-with = Run the game with
# The Proton (or Wine) that "Automatic" picked, by its name.
runner-automatic = Automatic ({ $runner })
runner-wine = Wine
runner-command = Custom command
# A Proton the player chose that is no longer installed, by its name.
runner-missing = { $runner } (not found)
command = Command
command-hint = The program that runs the game, with its options. The game's path is added at the end.
command-placeholder = Program and options
launch-options = Launch options
launch-options-hint = As in Steam: %command% stands for the game. Without it, the words are passed to the game.
# An example; keep "%command%" as it is.
launch-options-placeholder = gamemoderun %command%
download-speed = Download speed
download-speed-no-limit = No limit
download-speed-custom = Custom
# The field for the number, under "Download speed" when it is "Custom".
download-limit = Limit
download-limit-hint = In MB per second, for installing, updating and repairing the game.
# Numbers as typed in the field, e.g. "0.5" and "1000".
download-limit-wrong = Enter a number from { $least } to { $most }.
restore-files = Restore original files
restore-files-hint = Takes the server address back out of the game, for the official client.
restore = Restore
game-settings = Game settings
game-settings-hint = Copies the Steam game's window, graphics and camera settings.
import = Import
importing = Copying the Steam game's settings…
import-done = Imported from the Steam game: { $files ->
    [one] one settings file
   *[other] { $files } settings files
} and { $values ->
    [one] one setting
   *[other] { $values } settings
}.
import-no-steam-game = The Steam game's settings were not found.
import-start-first = Start the game once from the launcher, close it, then import.
import-close-game-first = Close the game first: it writes its settings back when it ends.
version = Version { $version }
# A newer launcher is out. In the title bar; a click downloads it, and the launcher closes and
# opens again as the new one.
new-launcher = Update launcher to { $version }
# On the About card, under this launcher's version, with the button that does the same.
new-launcher-about = Launcher { $version } is out.
new-launcher-update = Update
# In both places while it downloads.
new-launcher-coming = Updating launcher: { $percent }%
# The game runs, or its files are being worked on.
new-launcher-wait = Close the game and let downloads finish, then update the launcher.
new-launcher-failed = The launcher was not updated. { $reason }
# On the About card: the button, then what it found.
check-updates = Check for updates
updates-none = Everything is up to date.
# There is no game to ask about, or the server says nothing of its files.
updates-none-launcher = The launcher is up to date.
updates-game = New game files are out. Get them on the Home page.
updates-unreachable = The server did not answer. Try again later.

## Why the game did not start

error-no-game-folder = Choose the OverField folder in Settings first.
error-not-a-game = { $folder } is not an OverField folder: { $file } is missing.
error-version-differs = This server runs game version { $server }, but the game folder has version { $game }.
error-no-runner = No program to run the game with: set one in Settings.
error-runner-missing = { $runner } is not installed any more: choose another in Settings.
error-no-data-folder = No place to keep the game's Windows files was found.
error-spawn = Could not start { $program }: { $detail }
error-file = { $path }: { $detail }
# A folder of the system's, such as C:\Program Files, or a file in one.
error-protected = { $path } is protected: the launcher may not write there. Choose another folder.
error-game-files = The game's files did not read: { $detail }
error-address-too-long = The server address is too long for the game's settings.
error-written-wrong = A game file did not read back as written: { $detail }
error-launch-options = The launch options do not read: { $detail }
error-no-sdk-login = The launcher's login program is missing: reinstall the launcher.
error-no-update-address = The server does not say where its update files are.

## Logging in

login-title = Log in to { $server }
register-title = Create an account on { $server }
account-name = Account name
account-name-hint = 3 to 24 letters, digits, _, - or .
password = Password
password-hint = 8 to 128 characters
repeat-password = Repeat password
log-in = Log in
create-account = Create account
to-register = New here? Create an account
to-login = Have an account? Log in
# Players of the old official servers can ask for their player number back.
old-uid = Want your old UID? Ask the owner on the Bugfield Discord.
login-fill-in = Enter your account name and password.
register-fill-in = Enter an account name, and the password twice.
passwords-differ = The two passwords are not the same.
logging-in = Logging in…
add-account = Add account
log-out-of = Log out of { $name }
status-logging-in = Logging in to { $server }

## Changing the password

change-password = Change password
# Under the page's title: whose password, on which server.
change-password-for = { $name } on { $server }
current-password = Current password
new-password = New password
repeat-new-password = Repeat new password
password-fill-in = Enter your current password, and the new one twice.
changing-password = Changing the password…
change-password-note = Every other device logged in to this account will be logged out.
password-changed = Password changed. Every other device was logged out.
cancel = Cancel

## What the account service answered

account-wrong-login = The account name or password is wrong.
account-wrong-password = The current password is wrong.
account-no-password = This account has no password yet: ask the server's owner to set one.
account-name-taken = That account name is taken.
account-bad-name = Use 3 to 24 letters, digits, _, - or ., starting with a letter or digit.
account-bad-password = Use 8 to 128 characters, other than your account name.
account-too-many = Too many tries. Wait a few minutes, then try again.
account-busy = The server is busy. Try again in a moment.
account-server-error = The server could not do that. Try again later.
account-logged-out = You were logged out. Log in again.
account-unreachable = The server could not be reached: { $detail }
account-no-service = This server does not take launcher logins.
account-bad-reply = The server's answer did not read.
account-certificate = The local certificate does not read: { $detail }
account-not-saved = Your login was not saved, so you will log in again next time: { $detail }

## Dev Mode: testing with a server on this PC or a private network

# Short: it also shows as a tag in the title bar.
dev-mode = Dev Mode
dev-mode-hint = For testing with a server on this PC or a private network.
off = Off
on = On
local-ca = Local certificate
local-ca-hint = Trusted only for servers on this PC or a private network, and forgotten when Dev Mode is turned off.
local-ca-none = None
choose-ca-prompt = Choose the local certificate (PEM)
clear = Clear
