#!/bin/bash
# Makes the launcher's downloads for players: an installer for Windows and an AppImage for Linux,
# each one file with the launcher, its login program and the kit's art and fonts.
#
#   tools/package.sh <kit folder> <out folder>
#
# The kit: art/{home.jpg,banner.jpg,logo.png}, fonts/ with their licenses, servers.toml, each
# optional; nothing else in it is packed. The Linux launcher runs on glibc 2.35 and newer.
#
# Output: <out folder>/Bugfield-Launcher-<version>-{windows.exe,linux.AppImage}.
#
# Besides Rust and uv it needs mksquashfs (squashfs-tools) and makensis (NSIS); MAKENSIS names
# another program to run for makensis.
set -euo pipefail
root=$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)
usage="usage: package.sh <kit folder> <out folder>"
kit=$(cd "${1:?$usage}" && pwd)
mkdir -p "${2:?$usage}"
out=$(cd "$2" && pwd)
name="Bugfield Launcher"
linux=x86_64-unknown-linux-gnu
windows=x86_64-pc-windows-gnu
# What starts an AppImage: mounts the files packed behind it and runs them.
runtime=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
runtime_sha256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
cd "$root"

# This computer's folders stay out of the programs.
export RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo --remap-path-prefix=$root=bugfield"
tools/cross/build-windows.sh bugfield-launcher --locked
tools/cross/build-windows.sh sdk-login --locked
# The system libraries linked here may need a newer glibc; players' own do not.
uvx --from cargo-zigbuild cargo-zigbuild rustc --release --locked -p bugfield-launcher \
    --target "$linux.2.35" -- -C link-arg=-Wl,--allow-shlib-undefined

version=$(cargo metadata --no-deps --format-version 1 |
    uv run --no-project python -I -c "import json,sys; print(next(p['version'] for p in json.load(sys.stdin)['packages'] if p['name'] == 'bugfield-launcher'))")
stage=$(mktemp -d "$root/target/package.XXXXXX")
trap 'rm -rf "${stage:?}"' EXIT

# One player's folder: the launcher given, and everything it looks for beside itself.
folder() {
    local to="$stage/$1/$name"
    mkdir -p "$to/login"
    cp "$2" "$to/"
    cp "target/$windows/release/PCSDKUI.exe" "$to/login/"
    local file
    for file in servers.toml art/home.jpg art/banner.jpg art/logo.png "$kit"/fonts/*; do
        file=${file#"$kit"/}
        if [ -f "$kit/$file" ]; then install -Dm644 "$kit/$file" "$to/$file"; fi
    done
    if grep -rlaF -e "$HOME/" -e "$root/" "$to"; then
        echo "these hold this computer's folders: nothing packed" >&2
        exit 1
    fi
}
folder windows "target/$windows/release/bugfield-launcher.exe"
folder linux "target/$linux/release/bugfield-launcher"

# Windows: the installer is told every file, so that its uninstaller removes those and no others.
cp tools/package/icon.ico "$stage/windows/$name/"
(
    cd "$stage/windows/$name"
    mapfile -t files < <(find . -type f -printf '%P\n' | LC_ALL=C sort)
    mapfile -t folders < <(find . -mindepth 1 -type d -printf '%P\n' | LC_ALL=C sort -r)
    echo '!macro InstallFiles'
    for file in "${files[@]}"; do
        place=$(dirname "$file")
        place="\$INSTDIR\\${place//\//\\}"
        printf '  SetOutPath "%s"\n  File "%s"\n' "${place%\\.}" "$PWD/$file"
    done
    echo '!macroend'
    echo '!macro RemoveFiles'
    for file in "${files[@]}"; do printf '  Delete "$INSTDIR\\%s"\n' "${file//\//\\}"; done
    for folder in "${folders[@]}"; do printf '  RMDir "$INSTDIR\\%s"\n' "${folder//\//\\}"; done
    echo '!macroend'
) > "$stage/files.nsh"
"${MAKENSIS:-makensis}" -V2 -WX "-DVERSION=$version" "-DFILES=$stage/files.nsh" \
    "-DOUT=$stage/windows.exe" "$root/tools/package/windows.nsi"

# Linux: the folder as a compressed disk image behind the runtime.
app="$stage/linux/$name"
cp tools/package/bugfield-launcher.desktop "$app/"
cp tools/package/icon.png "$app/bugfield-launcher.png"
ln -s bugfield-launcher.png "$app/.DirIcon"
ln -s bugfield-launcher "$app/AppRun"
kept="target/cross/appimage-runtime-$runtime_sha256"
if [ ! -f "$kept" ]; then
    mkdir -p target/cross
    curl -fsSL -o "$stage/runtime" "$runtime"
    echo "$runtime_sha256  $stage/runtime" | sha256sum --check --quiet
    mv "$stage/runtime" "$kept"
fi
mksquashfs "$app" "$stage/image" -all-root -no-xattrs -comp zstd -Xcompression-level 22 \
    -no-progress -quiet
cat "$kept" "$stage/image" > "$stage/linux.AppImage"
chmod 755 "$stage/linux.AppImage"

for file in windows.exe linux.AppImage; do
    mv "$stage/$file" "$out/Bugfield-Launcher-$version-$file"
    ls -l "$out/Bugfield-Launcher-$version-$file"
done
