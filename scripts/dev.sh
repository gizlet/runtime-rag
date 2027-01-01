#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
project=$PWD
dist=${GIZLET_DIST:-"$project/dist"}
python=${PYTHON:-python3}
bazel=${BAZEL:-bazel}
target=aarch64-unknown-linux-gnu

sha256_of() {
    "$python" -c 'import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest())' "$1"
}

build_rag_arm64() {
    "$bazel" build //runtime:raylib
    raylib_so=$("$bazel" cquery --output=files //runtime:raylib 2>/dev/null | head -n 1)
    [ -f "$raylib_so" ] || { echo "ERROR: //runtime:raylib did not produce libraylib.so ($raylib_so)" >&2; exit 1; }

    raylib_dir="$project/build/raylib-rt1"
    rm -rf "$raylib_dir"
    mkdir -p "$raylib_dir"
    cp "$raylib_so" "$raylib_dir/libraylib.so"
    cp "$raylib_so" "$raylib_dir/libraylib.so.600"

    zig_lib=$(zig env | sed -n -e 's/.*\.lib_dir = "\(.*\)".*/\1/p' -e 's/.*"lib_dir": *"\([^"]*\)".*/\1/p')
    inc="$zig_lib/libc/include"
    [ -d "$inc/generic-glibc" ] || { echo "ERROR: zig glibc headers missing under $inc" >&2; exit 1; }

    GIZLET_RAYLIB_LIB="$raylib_dir" \
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="$project/scripts/zig-cc" \
    CC_aarch64_unknown_linux_gnu="$project/scripts/zig-cc" \
    BINDGEN_EXTRA_CLANG_ARGS_aarch64_unknown_linux_gnu="-isystem $inc/aarch64-linux-gnu -isystem $inc/generic-glibc -isystem $inc/any-linux-any" \
    cargo build --release --locked --target "$target" --features gizlet-os

    RAG_ARM64_BIN="$project/target/$target/release/rag"
    RAG_ARM64_SHA256=$(sha256_of "$RAG_ARM64_BIN")

    notices_dir="$project/build/frontend-notices"
    rm -rf "$notices_dir"
    mkdir -p "$notices_dir/rayui" "$notices_dir/gizlet-device-input" \
        "$notices_dir/fonts-inter" "$notices_dir/fonts-space-grotesk" "$notices_dir/fonts-droid-sans-fallback"
    meta_file="$project/build/cargo-meta-arm64.json"
    cargo metadata --locked --format-version=1 --filter-platform "$target" > "$meta_file"
    rayui_dir=$("$python" -c 'import json, os, sys; m = json.load(open(sys.argv[1], encoding="utf-8")); print(os.path.dirname(next(p["manifest_path"] for p in m["packages"] if p["name"] == "rayui")))' "$meta_file")
    device_input_dir=$("$python" -c 'import json, os, sys; m = json.load(open(sys.argv[1], encoding="utf-8")); print(os.path.dirname(next(p["manifest_path"] for p in m["packages"] if p["name"] == "gizlet-device-input")))' "$meta_file")
    install -m 644 "$rayui_dir/LICENSE" "$notices_dir/rayui/copyright"
    install -m 644 "$device_input_dir/LICENSE" "$notices_dir/gizlet-device-input/copyright"
    install -m 644 "$rayui_dir/fonts/Inter-OFL.txt" "$notices_dir/fonts-inter/copyright"
    install -m 644 "$rayui_dir/fonts/SpaceGrotesk-OFL.txt" "$notices_dir/fonts-space-grotesk/copyright"
    install -m 644 "$rayui_dir/fonts/DroidSansFallback-LICENSE.txt" "$notices_dir/fonts-droid-sans-fallback/copyright"

    RAG_ARM64_NOTICES="$project/build/frontend-notices.tar"
    "$python" - "$notices_dir" "$RAG_ARM64_NOTICES" <<'PY'
import os, sys, tarfile
src_dir, out_tar = sys.argv[1], sys.argv[2]
with tarfile.open(out_tar, "w") as tf:
    for root, dirs, files in os.walk(src_dir):
        dirs.sort()
        for name in sorted(files):
            full = os.path.join(root, name)
            rel = os.path.relpath(full, src_dir).replace(os.sep, "/")
            info = tf.gettarinfo(full, arcname=rel)
            info.uid = info.gid = 0
            info.uname = info.gname = "root"
            info.mtime = 1795325029
            info.mode = 0o644
            with open(full, "rb") as fh:
                tf.addfile(info, fh)
PY
    RAG_ARM64_NOTICES_SHA256=$(sha256_of "$RAG_ARM64_NOTICES")
    export RAG_ARM64_BIN RAG_ARM64_SHA256 RAG_ARM64_NOTICES RAG_ARM64_NOTICES_SHA256
}

extract_docs_from_sqfs() {
    sqfs=$1
    out_docs=$2
    if command -v unsquashfs >/dev/null 2>&1; then
        unsquashfs -q -no-xattrs -d "$out_docs" "$sqfs" usr/share/doc
        return
    fi
    mkdir -p "$out_docs/usr/share/doc"
}

case ${1:-} in
    build)
        build_rag_arm64
        "$bazel" build \
            --repo_env=RAG_ARM64_BIN --repo_env=RAG_ARM64_SHA256 \
            --repo_env=RAG_ARM64_NOTICES --repo_env=RAG_ARM64_NOTICES_SHA256 \
            //runtime:cores //runtime:launcher //runtime:runtime
        ;;
    test)
        for script in scripts/dev.sh scripts/ci.sh \
            scripts/pack-web-rom.sh scripts/zig-cc \
            runtime/build_sysroot.sh runtime/build_raylib.sh runtime/build_launcher.sh runtime/build_cores.sh runtime/build_runtime.sh \
            tests/smoke.sh tests/host_smoke.sh; do
            sh -n "$script"
        done
        for script in scripts/ci-desktop.sh scripts/ci-web.sh; do
            bash -n "$script"
        done
        cargo test --workspace --locked
        build_rag_arm64
        "$bazel" test \
            --repo_env=RAG_ARM64_BIN --repo_env=RAG_ARM64_SHA256 \
            --repo_env=RAG_ARM64_NOTICES --repo_env=RAG_ARM64_NOTICES_SHA256 \
            //...
        ;;
    package)
        if [ "$#" -gt 2 ] || [ "${2:-$target}" != "$target" ]; then
            echo "This command packages Gizlet OS $target (use scripts/ci-desktop.sh or scripts/ci-web.sh for desktop/web)." >&2
            exit 2
        fi
        build_rag_arm64
        "$bazel" build \
            --repo_env=RAG_ARM64_BIN --repo_env=RAG_ARM64_SHA256 \
            --repo_env=RAG_ARM64_NOTICES --repo_env=RAG_ARM64_NOTICES_SHA256 \
            //runtime:launcher //runtime:cheats_db //runtime:runtime
        mkdir -p "$dist" "$dist/sources"
        staging=$(mktemp -d)
        docs_tmp=$(mktemp -d)
        trap 'rm -rf "$staging" "$docs_tmp"' EXIT
        mkdir -p "$staging/bin" "$staging/licenses"
        install -m 755 bazel-bin/runtime/launch "$staging/bin/launch"
        install -m 644 bazel-bin/runtime/runtime.sqfs "$staging/runtime.sqfs"
        install -m 644 bazel-bin/runtime/libretro-database.copyright "$staging/licenses/libretro-database-CC-BY-SA-4.0.txt"
        install -m 644 LICENSE "$staging/licenses/io.gizlet.runtime-rag-MIT.txt"
        install -m 644 "$project/build/frontend-notices/rayui/copyright" "$staging/licenses/rayui-MIT.txt"
        install -m 644 "$project/build/frontend-notices/gizlet-device-input/copyright" "$staging/licenses/gizlet-device-input-MIT.txt"
        install -m 644 "$project/build/frontend-notices/fonts-inter/copyright" "$staging/licenses/Inter-OFL.txt"
        install -m 644 "$project/build/frontend-notices/fonts-space-grotesk/copyright" "$staging/licenses/SpaceGrotesk-OFL.txt"
        install -m 644 "$project/build/frontend-notices/fonts-droid-sans-fallback/copyright" "$staging/licenses/DroidSansFallback-LICENSE.txt"
        "$python" scripts/manifest.py gizlet.toml "$staging/manifest.json"
        version=$("$python" -c 'import json, sys; print(json.load(open(sys.argv[1]))["version"])' "$staging/manifest.json")

        extract_docs_from_sqfs "$staging/runtime.sqfs" "$docs_tmp"
        "$python" scripts/notice.py cores/cores.lock.json runtime/sources.lock.json \
            "$docs_tmp/usr/share/doc" "$version" "$staging/NOTICE.md" runtime/cheats.lock.json
        cp "$staging/NOTICE.md" "$dist/sources/io.gizlet.runtime-rag-$version-NOTICE.md"

        "$python" scripts/pack.py "$staging" "$dist"
        "$python" scripts/sources.py cores/cores.lock.json runtime/sources.lock.json "$version" \
            "$dist/sources/io.gizlet.runtime-rag-$version-source.tar"
        ls -lh "$dist" "$dist/sources"
        ;;
    smoke)
        if [ "$(uname -s)/$(uname -m)" != Linux/aarch64 ]; then
            echo "Run host smoke test on ARM64 Linux." >&2
            exit 2
        fi
        exec sh "$project/tests/host_smoke.sh" "$dist"
        ;;
    *)
        echo "Usage: $0 build|test|package [TARGET]|smoke" >&2
        exit 2
        ;;
esac
