#!/bin/bash
# Tries the downloads tools/package.sh made: the installer in Wine, from the first install to the
# uninstall, and what the AppImage holds. Everything happens in a folder of its own under target/.
#
#   tools/test_packages.sh <kit folder> <folder with the downloads>
set -euo pipefail
root=$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)
usage="usage: test_packages.sh <kit folder> <folder with the downloads>"
kit=$(cd "${1:?$usage}" && pwd)
downloads=$(cd "${2:?$usage}" && pwd)
installer=$(echo "$downloads"/Bugfield-Launcher-*-windows.exe)
image=$(echo "$downloads"/Bugfield-Launcher-*-linux.AppImage)
version=$(basename "$installer" -windows.exe)
version=${version#Bugfield-Launcher-}
cd "$root"
try=$(mktemp -d "$root/target/try.XXXXXX")

# Wine with a home of its own, and nothing of it in this computer's menus.
export HOME="$try/home" WINEPREFIX="$try/wine" WINEDEBUG=-all DISPLAY=
export WINEDLLOVERRIDES="winemenubuilder.exe=d;mscoree,mshtml="
mkdir -p "$HOME"
trap 'wineserver -k 2>/dev/null || true; wineserver -w 2>/dev/null || true; rm -rf "${try:?}"' EXIT

passed=0
check() {
    local what="$1"
    shift
    if ! "$@"; then
        echo "FAILED: $what" >&2
        exit 1
    fi
    passed=$((passed + 1))
}
run() { timeout 120 wine "$@" > /dev/null 2>&1; }
gone() { [ ! -e "$1" ]; }
value() { timeout 60 wine reg query "$entry" /v "$1" 2>/dev/null | tr -d '\r' | sed -nE "s/^ +$1 +REG_[A-Z]+ +//p"; }
# The launcher, its login program and the kit's files are in `folder` as they were packed.
whole() {
    local folder="$1" launcher="$2" file
    cmp "$launcher" "$folder/$(basename "$launcher")" || return 1
    cmp target/x86_64-pc-windows-gnu/release/PCSDKUI.exe "$folder/login/PCSDKUI.exe" || return 1
    for file in servers.toml art/home.jpg art/banner.jpg art/logo.png $(cd "$kit" && echo fonts/*); do
        [ ! -f "$kit/$file" ] || cmp "$kit/$file" "$folder/$file" || return 1
    done
}

program=target/x86_64-pc-windows-gnu/release/bugfield-launcher.exe
entry='HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Bugfield Launcher'
run wineboot -i
wineserver -w
local_data=$(echo "$WINEPREFIX"/drive_c/users/*/AppData/Local)
roaming=$(dirname "$local_data")/Roaming
folder="$local_data/Programs/Bugfield Launcher"
shortcut="$roaming/Microsoft/Windows/Start Menu/Programs/Bugfield Launcher.lnk"

# No way to remove more than was installed: no folder with what is in it, no pattern.
check "the installer's script removes files by name only" bash -c \
    '! grep -vE "^ *;" "$1" | grep -iE "RMDir +/|(Delete|RMDir).*[*?]|rd +/s|ExecShell|nsExec"' _ tools/package/windows.nsi

# A disk with things of the player's, also where the launcher will be.
games="$WINEPREFIX/drive_c/Games"
mkdir -p "$games/Launcher/art" "$games/Launcher/fonts/mine" "$games/Other game/saves" "$local_data/Programs/Other"
for file in "$games/photo.jpg" "$games/Launcher/diary.txt" "$games/Launcher/art/mine.png" \
    "$games/Launcher/fonts/mine/a.ttf" "$games/Other game/saves/1.sav" "$local_data/Programs/Other/o.exe"; do
    echo "$file" > "$file"
done
# Every file and folder of the disk but Windows' own.
disk() {
    (cd "$WINEPREFIX/drive_c" && find . -path ./windows -prune -o -path '*/Temp/*' -prune -o -type d -print -o -type f -exec sha256sum {} +) | LC_ALL=C sort
}
mkdir "$WINEPREFIX/drive_c/Protected"
chmod 555 "$WINEPREFIX/drive_c/Protected"
disk > "$try/before"

for place in 'C:\Protected' 'C:\Protected\Launcher'; do
    code=0
    run "$installer" /S "/D=$place" || code=$?
    check "a protected folder is refused with exit code 3, not $code" test "$code" = 3
done
check "nothing was installed or changed" diff "$try/before" <(disk)
check "nor listed by Windows" test -z "$(value DisplayName)"

check "installs" run "$installer" /S
check "every file is there" whole "$folder" "$program"
check "nothing else is there" test "$(find "$folder" -type f | wc -l)" = \
    "$((4 + $(find "$kit/art" "$kit/fonts" "$kit/servers.toml" -type f 2>/dev/null | wc -l)))"
check "the Start menu has it" test -f "$shortcut"
check "Windows lists its version" test "$(value DisplayVersion)" = "$version"
check "Windows knows its folder" test "$(value InstallLocation)" = \
    "$(wine winepath -w "$folder" 2>/dev/null | tr -d '\r')"

# A newer version over it: changed files are put right, the player's own stay.
echo old > "$folder/bugfield-launcher.exe"
rm "$folder/login/PCSDKUI.exe"
echo mine > "$folder/notes.txt"
check "installs over an older one" run "$installer" /S
check "every file is there again" whole "$folder" "$program"
check "the player's file stays" grep -q mine "$folder/notes.txt"

# While the launcher runs, nothing of it is touched. Here a window nobody answers stands in for it.
cp "$installer" "$folder/bugfield-launcher.exe"
rm "$folder/icon.ico"
wine "$folder/bugfield-launcher.exe" > /dev/null 2>&1 &
check "it runs" timeout 60 bash -c 'until wine tasklist 2>/dev/null | grep -qi bugfield-launcher; do sleep 0.2; done'
code=0
run "$installer" /S || code=$?
check "an update refuses with exit code 2, not $code" test "$code" = 2
check "the update changed nothing" gone "$folder/icon.ico"
# The uninstaller goes on as a copy of itself, Un.exe or Au_.exe.
check "an uninstall begins" run "$folder/uninstall.exe" /S
check "and ends" timeout 60 bash -c 'while wine tasklist 2>/dev/null | grep -qiE "^(un|au_)[a-z_]*\.exe"; do sleep 0.2; done'
check "the uninstall removed nothing" test -f "$folder/login/PCSDKUI.exe"
run taskkill /f /im bugfield-launcher.exe
check "it has closed" timeout 60 bash -c 'while wine tasklist 2>/dev/null | grep -qi bugfield-launcher; do sleep 0.2; done'
check "then the update goes on" run "$installer" /S
check "every file is there again" whole "$folder" "$program"

# The same for a launcher that only says that it runs, as crates/launcher/src/main.rs does: Wine
# cannot open the real one, whose fonts need Windows itself.
name=$(sed -nE 's/.*CreateMutexW\(None, false, w!\("(.*)"\)\).*/\1/p' crates/launcher/src/main.rs)
check "the launcher's signal has a name" test -n "$name"
cat > "$try/running.nsi" << END
Unicode true
RequestExecutionLevel user
SilentInstall silent
OutFile "running.exe"
Section
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "$name")'
  Sleep 100000
SectionEnd
END
check "its stand-in is made" "${MAKENSIS:-makensis}" -V1 "$try/running.nsi"
rm "$folder/icon.ico"
wine "$try/running.exe" > /dev/null 2>&1 &
check "it runs" timeout 60 bash -c 'until wine tasklist 2>/dev/null | grep -qi "^running.exe"; do sleep 0.2; done'
code=0
run "$installer" /S || code=$?
check "an update sees it and refuses with exit code 2, not $code" test "$code" = 2
check "the update changed nothing" gone "$folder/icon.ico"
run taskkill /f /im running.exe
check "it has closed" timeout 60 bash -c 'while wine tasklist 2>/dev/null | grep -qi "^running.exe"; do sleep 0.2; done'
check "then the update goes on" run "$installer" /S
check "every file is there again" whole "$folder" "$program"

# The launcher updates itself (crates/model/src/self_update.rs): the installer waits until it has
# closed, goes over its folder, wherever that is, and opens it again. Things of the player's are in
# that folder too; nothing on the disk changes but the launcher's own files, its Start menu entry
# (written anew, with its date) and the log of the launcher opened again.
log="$local_data/Bugfield/launcher.log"
but_its_own() { disk | grep -vF -e "/Programs/Bugfield Launcher.lnk" -e "/Local/Bugfield/launcher.log" -e "/Local/Bugfield/launcher-prev.log"; }
check "an update over an installed launcher" run "$installer" /S /UPDATE "/D=$(value InstallLocation)"
opened() { timeout 60 bash -c 'until [ -f "$0" ]; do sleep 0.2; done' "$log"; }
closed() { timeout 60 bash -c 'while wine tasklist 2>/dev/null | grep -qi bugfield-launcher; do sleep 0.2; done'; }
check "the launcher opens" opened
run taskkill /f /im bugfield-launcher.exe || true
check "it is closed" closed
check "every file is there" whole "$folder" "$program"
but_its_own > "$try/updated"
rm -f "$log"
echo old > "$folder/icon.ico"
wine "$try/running.exe" > /dev/null 2>&1 &
check "it runs" timeout 60 bash -c 'until wine tasklist 2>/dev/null | grep -qi "^running.exe"; do sleep 0.2; done'
wine "$installer" /S /UPDATE "/D=$(value InstallLocation)" > /dev/null 2>&1 &
update=$!
sleep 3
check "an update waits while the launcher runs" grep -q old "$folder/icon.ico"
run taskkill /f /im running.exe
code=0
wait "$update" || code=$?
check "then it goes on and ends well, not with $code" test "$code" = 0
check "the launcher opens again" opened
run taskkill /f /im bugfield-launcher.exe || true
check "it is closed" closed
check "every file is there again" whole "$folder" "$program"
check "nothing else on the disk changed" diff "$try/updated" <(but_its_own)
check "the player's file stays" grep -q mine "$folder/notes.txt"

# The game, the settings and the logins are elsewhere, and the uninstaller leaves them.
mkdir -p "$local_data/Bugfield" "$roaming/Bugfield" "$folder/game"
for file in "$local_data/Bugfield/logins.toml" "$roaming/Bugfield/launcher.toml" "$folder/game/launcher.exe"; do
    echo kept > "$file"
done
check "uninstalls" run "$folder/uninstall.exe" /S
wineserver -w
for file in bugfield-launcher.exe uninstall.exe icon.ico login art fonts; do
    check "$file is gone" gone "$folder/$file"
done
check "the Start menu entry is gone" gone "$shortcut"
check "Windows no longer lists it" test -z "$(value DisplayName)"
for file in "$local_data/Bugfield/logins.toml" "$roaming/Bugfield/launcher.toml" \
    "$folder/game/launcher.exe" "$folder/notes.txt"; do
    check "$(basename "$file") stays" test -f "$file"
done

# With the player's things beside and among its files, only its own go: the disk is as before.
rm -r "$folder" "$local_data/Bugfield" "$roaming/Bugfield"
check "the disk is as before" diff "$try/before" <(disk)
check "installs in a folder in use" run "$installer" /S '/D=C:\Games\Launcher'
check "every file is there" whole "$games/Launcher" "$program"
cp "$games/Launcher/uninstall.exe" "$games/uninstall.exe"
disk > "$try/installed"
check "an uninstaller moved elsewhere begins" run "$games/uninstall.exe" /S
wineserver -w
check "and removes nothing" diff "$try/installed" <(disk)
rm "$games/uninstall.exe"
check "uninstalls" run "$games/Launcher/uninstall.exe" /S
wineserver -w
check "the whole disk is as before" diff "$try/before" <(disk)

# The AppImage.
cp "$image" "$try/launcher.AppImage"
(cd "$try" && ./launcher.AppImage --appimage-extract > /dev/null)
inside="$try/squashfs-root"
check "the AppImage can be run" test -x "$image"
check "every file is in it" whole "$inside" target/x86_64-unknown-linux-gnu/release/bugfield-launcher
check "it starts the launcher" test "$(readlink "$inside/AppRun")" = bugfield-launcher
check "its icon is there" test -f "$inside/.DirIcon"
check "its menu entry reads" desktop-file-validate "$inside/bugfield-launcher.desktop"
check "its files belong to no one here" test -z "$(unsquashfs -o "$("$image" --appimage-offset)" -lls "$image" | awk '$2 ~ "/" && $2 != "root/root"')"
check "it holds none of this computer's folders" bash -c '! grep -rlaF "$0/" "$1"' "$root" "$inside"
echo "$passed checks passed"
