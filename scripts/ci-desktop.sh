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
    mkdir -p "$stage/cores" "$stage/info"

    "$python" cores/build_cores.py --out "$stage/cores" --target "$target"
    cp cores/info/*.info "$stage/info/"
    cp LICENSE README.md "$stage/"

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

    # Run native 120-frame headless smoke across all 3 cores if this target matches the runner host!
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
        for pair in "nestopia:test.nes" "gambatte:test.gb" "gambatte:test.gbc" "mgba:test.gba"; do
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
