#!/usr/bin/env bash
# Desktop CI build, test, and package script (macOS arm64/x64, Windows x64).
# Usage: ./scripts/ci-desktop.sh <target1> [target2 ...]
set -euo pipefail

project=$(cd "$(dirname "$0")/.." && pwd)
cd "$project"
python=${PYTHON:-python3}

if [ "$#" -lt 1 ]; then
    echo "Usage: $0 <rust-target> [...]" >&2
    exit 2
fi

version=$("$python" -c '
import re
txt = open("gizlet.toml", encoding="utf-8").read()
m = re.search(r"^version\s*=\s*\"([^\"]+)\"", txt, re.M)
print(m.group(1))
')

# Run workspace unit tests on host first.
cargo test --workspace --locked

mkdir -p dist/desktop
host_os=$(uname -s)
host_arch=$(uname -m)

for target in "$@"; do
    echo "=== Building desktop target: $target ==="
    stage="build/desktop-stage/$target"
    rm -rf "$stage"
    mkdir -p "$stage/cores" "$stage/info" "$stage/licenses"

    "$python" cores/build_cores.py --out "$stage/cores" --licenses-dir "$stage/licenses" --target "$target"
    cp cores/info/*.info "$stage/info/"
    cp LICENSE README.md "$stage/"
    cp LICENSE "$stage/licenses/rag-MIT.txt"

    "$python" - "$target" "$stage" "$version" <<'PY'
import json, pathlib, shutil, subprocess, sys
target, stage_s, version = sys.argv[1], sys.argv[2], sys.argv[3]
stage = pathlib.Path(stage_s)
lic = stage / "licenses"
meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version=1", "--filter-platform", target],
    encoding="utf-8",
))
def pkg_dir(name: str) -> pathlib.Path:
    return pathlib.Path(next(p["manifest_path"] for p in meta["packages"] if p["name"] == name)).parent

rayui = pkg_dir("rayui")
devin = pkg_dir("gizlet-device-input")
raylib_sys = pkg_dir("raylib-sys")

shutil.copy2(rayui / "LICENSE", lic / "rayui-MIT.txt")
for font_lic in ("Inter-OFL.txt", "SpaceGrotesk-OFL.txt", "DroidSansFallback-LICENSE.txt"):
    src = rayui / "fonts" / font_lic
    if src.is_file():
        shutil.copy2(src, lic / font_lic)
shutil.copy2(devin / "LICENSE", lic / "gizlet-device-input-MIT.txt")
rl_lic = raylib_sys / "raylib" / "LICENSE"
if rl_lic.is_file():
    shutil.copy2(rl_lic, lic / "raylib-ZLIB.txt")

notice = f"""# Third-Party Software Notices — RAG ({version}, {target})

This distribution bundles RAG (`rag`, MIT) with dynamically loaded libretro cores
and supporting libraries. Complete license texts are included under `licenses/`.

| Component | License | License Text |
| --- | --- | --- |
| RAG (`rag`) | MIT | `licenses/rag-MIT.txt` |
| Nestopia UE (`cores/nestopia_libretro.*`) | GPL-2.0-or-later | `licenses/nestopia-GPL-2.0.txt` |
| Gambatte (`cores/gambatte_libretro.*`) | GPL-2.0-or-later | `licenses/gambatte-GPL-2.0.txt` |
| mGBA (`cores/mgba_libretro.*`) | MPL-2.0 | `licenses/mgba-MPL-2.0.txt` |
| libinih (bundled in mGBA) | BSD-3-Clause | `licenses/libinih-BSD-3-Clause.txt` |
| bsnes-mercury Performance (`cores/bsnes_mercury_performance_libretro.*`) | GPL-3.0-or-later | `licenses/bsnes-mercury-copyright.txt`, `licenses/GPL-3.0.txt`, `licenses/LGPL-2.1.txt` |
| Beetle PCE Fast (`cores/mednafen_pce_fast_libretro.*`) | GPL-2.0-or-later | `licenses/beetle-pce-fast-copyright.txt`, `licenses/GPL-2.0.txt`, `licenses/GPL-3.0.txt`, `licenses/LGPL-2.1.txt` |
| Beetle WonderSwan (`cores/mednafen_wswan_libretro.*`, NEC V30MZ by Bryan McPhail) | GPL-2.0-or-later | `licenses/beetle-wswan-copyright.txt`, `licenses/GPL-2.0.txt`, `licenses/GPL-3.0.txt`, `licenses/LGPL-2.1.txt` |
| raylib 6.0 | zlib/libpng | `licenses/raylib-ZLIB.txt` |
| gizlet/rayui | MIT | `licenses/rayui-MIT.txt` |
| gizlet/device-input | MIT | `licenses/gizlet-device-input-MIT.txt` |
| Inter & Space Grotesk fonts | OFL-1.1 | `licenses/Inter-OFL.txt`, `licenses/SpaceGrotesk-OFL.txt` |
| DroidSansFallback font | Apache-2.0 | `licenses/DroidSansFallback-LICENSE.txt` |

Source code and build scripts for all patched cores are published alongside
this release at https://github.com/gizlet/runtime-rag.
"""
(stage / "NOTICE.md").write_text(notice, encoding="utf-8")
PY

    if [ "$target" = "x86_64-apple-darwin" ]; then
        MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --release --locked --target "$target"
    elif [ "$target" = "aarch64-apple-darwin" ]; then
        MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --release --locked --target "$target"
    else
        cargo build --release --locked --target "$target"
    fi

    bin_name="rag"
    if [ "$target" = "x86_64-pc-windows-msvc" ]; then
        bin_name="rag.exe"
    fi
    cp "target/$target/release/$bin_name" "$stage/$bin_name"

    # Run native 120-frame headless smoke across all 6 cores if this target matches the runner host!
    can_run=0
    case "$host_os/$host_arch:$target" in
        Darwin/arm64:aarch64-apple-darwin) can_run=1 ;;
        Darwin/x86_64:x86_64-apple-darwin) can_run=1 ;;
        MINGW*:x86_64-pc-windows-msvc|MSYS*:x86_64-pc-windows-msvc|CYGWIN*:x86_64-pc-windows-msvc) can_run=1 ;;
    esac

    if [ "$can_run" -eq 1 ]; then
        echo "=== Running 120-frame headless smoke on $target ==="
        smoke_dir="build/desktop-smoke-$target"
        rm -rf "$smoke_dir"
        mkdir -p "$smoke_dir/roms" "$smoke_dir/save"
        "$python" tests/make_roms.py "$smoke_dir/roms"
        RAG_CORES_DIR="$stage/cores" RAG_SMOKE_DIR="$smoke_dir" \
            cargo test --locked --test display_mode -- --ignored
        for pair in \
            "nestopia:test.nes" \
            "gambatte:test.gb" \
            "gambatte:test.gbc" \
            "mgba:test.gba" \
            "bsnes_mercury_performance:test.sfc" \
            "beetle_pce_fast:test.pce" \
            "beetle_wswan:test.ws" \
            "beetle_wswan:test.wsc"; do
            core=${pair%%:*}
            rom=${pair#*:}
            "$stage/$bin_name" run --headless --core "$core" --cores-dir "$stage/cores" \
                --save "$smoke_dir/save/$rom" --max-frames 120 --no-auto-resume \
                "$smoke_dir/roms/$rom"
        done
    fi

    # Package release archive.
    case "$target" in
        aarch64-apple-darwin)
            tar -C "$stage" -czf "dist/desktop/rag-$version-macos-arm64.tar.gz" .
            ;;
        x86_64-apple-darwin)
            tar -C "$stage" -czf "dist/desktop/rag-$version-macos-x64.tar.gz" .
            ;;
        x86_64-pc-windows-msvc)
            "$python" - "$stage" "dist/desktop/rag-$version-windows-x64.zip" <<'PY'
import pathlib, sys, zipfile
src = pathlib.Path(sys.argv[1])
out = pathlib.Path(sys.argv[2])
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as zf:
    for p in sorted(src.rglob("*")):
        if p.is_file():
            zf.write(p, p.relative_to(src).as_posix())
PY
            ;;
        *)
            tar -C "$stage" -czf "dist/desktop/rag-$version-$target.tar.gz" .
            ;;
    esac
done

ls -lh dist/desktop/
