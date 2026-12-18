#!/bin/bash
# Builds a Windows release of one workspace package on Linux, with nothing installed
# system-wide: cargo-zigbuild (through uv) links with zig, `windres` here stands in for
# MinGW's with zig's resource compiler, and GPUI's Direct3D shaders are compiled by
# compile_shaders.c with Wine's d3dcompiler_47.
#
#   tools/cross/build-windows.sh <package> [cargo build args...]
#
# Output: target/x86_64-pc-windows-gnu/release/<binary>.exe. Work files: target/cross/.
set -euo pipefail
root=$(cd "$(dirname "$(readlink -f "$0")")/../.." && pwd)
package=${1:?usage: build-windows.sh <package> [cargo build args...]}
shift
target=x86_64-pc-windows-gnu
work=$root/target/cross
zig() { uvx --from cargo-zigbuild python -m ziglang "$@"; }
mkdir -p "$work/shaders"
cd "$root"

# GPUI's Direct3D shaders, for a package that draws with GPUI: the shader source and module
# list from the gpui_renderer_d3d11 crate this build uses.
if cargo tree -q -p "$package" --target "$target" -e normal -i gpui_renderer_d3d11 >/dev/null 2>&1; then
    d3d11=$(cargo metadata --format-version 1 --filter-platform "$target" |
        uv run --no-project python -I -c "import json,sys,os; print(os.path.dirname(next(p['manifest_path'] for p in json.load(sys.stdin)['packages'] if p['name'] == 'gpui_renderer_d3d11')))")
    modules=$(sed -n '/SHADER_MODULES/,/];/p' "$d3d11/build.rs" | grep -o '"[a-z_]*"' | tr -d '"')
    [ -n "$modules" ] || { echo "no shader modules found in $d3d11/build.rs" >&2; exit 1; }

    zig cc -target x86_64-windows-gnu -O2 -o "$work/compile_shaders.exe" tools/cross/compile_shaders.c
    export WINEPREFIX=$work/wine WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml="
    rm -f "$work"/shaders/*.cso
    wine "$work/compile_shaders.exe" "$(winepath -w "$d3d11/src/shaders.hlsl")" "$(winepath -w "$work/shaders")" $modules
    for m in $modules; do
        for s in vs ps; do [ -s "$work/shaders/${m}_$s.cso" ] || { echo "missing shader ${m}_$s.cso" >&2; exit 1; }; done
    done
fi

RC=$root/tools/cross/windres GPUI_SHADERS_DIR=$work/shaders \
    uvx --from cargo-zigbuild cargo-zigbuild build --release -p "$package" --target "$target" "$@"
