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

# Build shared offline cheat database once for all desktop targets.
cheats_stage="build/desktop-cheats"
mkdir -p "$cheats_stage"
"$python" scripts/build_cheats_db.py \
    --lock runtime/cheats.lock.json \
    --cache-dir .cache/sources \
    --out-db "$cheats_stage/cheats.ragdb" \
    --out-license "$cheats_stage/libretro-database-CC-BY-SA-4.0.txt"

mkdir -p dist/desktop
host_os=$(uname -s)
host_arch=$(uname -m)

for target in "$@"; do
    echo "=== Building desktop target: $target ==="
    stage="build/desktop-stage/$target"
    rm -rf "$stage"
    mkdir -p "$stage/cores" "$stage/info" "$stage/licenses" "$stage/system" "$stage/data"

    "$python" cores/build_cores.py \
        --out "$stage/cores" \
        --licenses-dir "$stage/licenses" \
        --system-dir "$stage/system" \
        --target "$target"
    cp cores/info/*.info "$stage/info/"
    cp "$cheats_stage/cheats.ragdb" "$stage/data/cheats.ragdb"
    cp "$cheats_stage/libretro-database-CC-BY-SA-4.0.txt" "$stage/licenses/libretro-database-CC-BY-SA-4.0.txt"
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

lock = json.loads(pathlib.Path("cores/cores.lock.json").read_text(encoding="utf-8"))
cheats_lock = json.loads(pathlib.Path("runtime/cheats.lock.json").read_text(encoding="utf-8"))
core_rows = []
for entry in lock.get("cores", []) + lock.get("bundled_deps", []):
    core_rows.append(
        f"| {entry['name']} ({entry['version']}) | {entry['license']} | `{entry['sha256']}` |"
    )
core_rows.append(
    f"| {cheats_lock['name']} ({cheats_lock['version']}, `data/cheats.ragdb`) | {cheats_lock['license']} | `{cheats_lock['sha256']}` |"
)
lic_files = sorted(p.name for p in lic.iterdir() if p.is_file())
lic_bullets = "\n".join(f"- `licenses/{name}`" for name in lic_files)

notice = f"""# Third-Party Software Notices — RAG ({version}, {target})

This distribution bundles RAG (`rag`, MIT) with dynamically loaded libretro cores
and supporting libraries. No games or proprietary BIOS/firmware files are included
(only open-source BSD-2-Clause C-BIOS is bundled as an MSX fallback for `bluemsx`).
Complete license texts are included under `licenses/`.

| Component | License | Reference / SHA-256 |
| --- | --- | --- |
| RAG (`rag`) | MIT | `licenses/rag-MIT.txt` |
{chr(10).join(core_rows)}
| C-BIOS (bundled open-source MSX fallback) | BSD-2-Clause | `licenses/cbios-BSD-2-Clause.txt` |
| raylib 6.0 | zlib/libpng | `licenses/raylib-ZLIB.txt` |
| gizlet/rayui | MIT | `licenses/rayui-MIT.txt` |
| gizlet/device-input | MIT | `licenses/gizlet-device-input-MIT.txt` |
| Inter & Space Grotesk fonts | OFL-1.1 | `licenses/Inter-OFL.txt`, `licenses/SpaceGrotesk-OFL.txt` |
| DroidSansFallback font | Apache-2.0 | `licenses/DroidSansFallback-LICENSE.txt` |

## Bundled license texts

{lic_bullets}

Source code and build scripts for all shipped cores are published alongside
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

    # Run native 120-frame headless smoke across all 15 cores if this target matches the runner host!
    can_run=0
    case "$host_os/$host_arch:$target" in
        Darwin/arm64:aarch64-apple-darwin) can_run=1 ;;
        Darwin/x86_64:x86_64-apple-darwin) can_run=1 ;;
        MINGW*:x86_64-pc-windows-msvc|MSYS*:x86_64-pc-windows-msvc|CYGWIN*:x86_64-pc-windows-msvc) can_run=1 ;;
    esac

    if [ "$can_run" -eq 1 ]; then
        echo "=== Running 120-frame headless smoke across all 15 cores on $target ==="
        smoke_dir="build/desktop-smoke-$target"
        rm -rf "$smoke_dir"
        mkdir -p "$smoke_dir/roms" "$smoke_dir/save"
        "$python" tests/make_roms.py "$smoke_dir/roms"
        RAG_CORES_DIR="$stage/cores" RAG_SMOKE_DIR="$smoke_dir" \
            cargo test --locked --test display_mode -- --ignored
        RAG_CORES_DIR="$stage/cores" RAG_SMOKE_DIR="$smoke_dir" RAG_CHEATS_DB="$stage/data/cheats.ragdb" \
            cargo test --locked --test cheats_db -- --ignored
        for pair in \
            "nestopia:test.nes" \
            "gambatte:test.gb" \
            "gambatte:test.gbc" \
            "mgba:test.gba" \
            "snes9x2010:test.sfc" \
            "beetle_pce_fast:test.pce" \
            "beetle_pce_fast:pce_cd/test.cue" \
            "beetle_wswan:test.ws" \
            "beetle_wswan:test.wsc" \
            "genesis_plus_gx:test.md" \
            "picodrive:test.32x" \
            "stella2014:test.a26" \
            "mednafen_ngp:test.ngp" \
            "handy:test.o" \
            "mednafen_vb:test.vb" \
            "gw:test.mgw" \
            "bluemsx:test.rom" \
            "fake08:test.p8" \
            "fake08:test.p8.png"; do
            core=${pair%%:*}
            rom=${pair#*:}
            save_key=${rom//\//_}
            "$stage/$bin_name" run --headless --core "$core" --cores-dir "$stage/cores" \
                --save "$smoke_dir/save/$save_key" --max-frames 120 --no-auto-resume \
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
