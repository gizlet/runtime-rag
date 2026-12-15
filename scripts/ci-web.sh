#!/usr/bin/env bash
# WASM Web CI build, Playwright WebGL2 verification, and template packaging.
# Requires Emscripten SDK (EMSDK) active and `npm ci --prefix web` completed.
set -euo pipefail

project=$(cd "$(dirname "$0")/.." && pwd)
cd "$project"
python=${PYTHON:-python3}

: "${EMSDK:?Activate Emscripten 7.0.1 with emsdk_env.sh first}"

version=$("$python" -c '
import re
txt = open("gizlet.toml", encoding="utf-8").read()
m = re.search(r"^version\s*=\s*\"([^\"]+)\"", txt, re.M)
print(m.group(1))
')

target=wasm32-unknown-emscripten
sysroot="$EMSDK/upstream/emscripten/cache/sysroot"
export CMAKE_TOOLCHAIN_FILE_wasm32_unknown_emscripten="$EMSDK/upstream/emscripten/cmake/Modules/Platform/Emscripten.cmake"
export BINDGEN_EXTRA_CLANG_ARGS_wasm32_unknown_emscripten="--sysroot=$sysroot"

# 1. Build all 3 patched static libretro archives (.a) via emcmake.
wasm_cores="$project/build/wasm-cores"
rm -rf "$wasm_cores"
"$python" cores/build_cores.py --out "$wasm_cores" --target "$target"

export EMCC_CFLAGS="-sUSE_GLFW=3"

device_input=$(cargo metadata --locked --format-version=1 --filter-platform "$target" | "$python" -c \
    'import json, sys; print(next(p["manifest_path"] for p in json.load(sys.stdin)["packages"] if p["name"] == "gizlet-device-input"))')
device_input=$(dirname "$device_input")

mkdir -p dist/web-templates dist/web-releases

# 2. Build 3 single-core WASM templates: rag-nes-web, rag-gb-web, rag-gba-web.
for spec in "nes:core-nestopia:1" "gb:core-gambatte:1" "gba:core-mgba:0"; do
    IFS=: read -r slug feat needs_cxx <<EOF
$spec
EOF
    echo "=== Building WASM template: rag-$slug-web ($feat) ==="
    out="dist/web-templates/rag-$slug-web"
    rm -rf "$out"
    mkdir -p "$out"

    cxx_args=()
    if [ "$needs_cxx" = "1" ]; then
        cxx_args=(-C link-arg=-lc++ -C link-arg=-lc++abi)
    fi

    RAG_STATIC_CORE_DIR="$wasm_cores" \
    cargo rustc --release --locked --target "$target" --bin rag --features "$feat" -- \
        -C link-arg=--js-library -C "link-arg=$project/web/rag_web.js" \
        -C link-arg=--js-library -C "link-arg=$device_input/web/src/emscripten.js" \
        -C link-arg=-sASYNCIFY -C link-arg=-sASYNCIFY_STACK_SIZE=131072 \
        -C link-arg=-sALLOW_MEMORY_GROWTH=1 -C link-arg=-sSTACK_SIZE=4194304 \
        -C link-arg=-sGL_ENABLE_GET_PROC_ADDRESS=1 -C link-arg=-sUSE_GLFW=3 \
        -C "link-arg=-sEXPORTED_RUNTIME_METHODS=FS,UTF8ToString,addRunDependency,removeRunDependency" \
        "${cxx_args[@]}"

    cp "target/$target/release/rag.js" "target/$target/release/rag.wasm" "$out/"
    cp web/handheld.css web/handheld.js web/player.js "$out/"
    sed "s|\"/sdk/input/1.js\"|\"${GIZLET_INPUT_URL:-/sdk/input/1.js}\"|" web/index.html > "$out/index.html"
    cp LICENSE "$out/LICENSE"

    tar -C "$out" -czf "dist/web-releases/rag-$slug-web-$version.tar.gz" .
done

# 3. Verify all 3 templates with Playwright WebGL2 headless Chromium + pack-web-rom.sh!
smoke_roms="$project/build/wasm-smoke-roms"
rm -rf "$smoke_roms"
"$python" tests/make_roms.py "$smoke_roms"

for pair in "nes:test.nes" "gb:test.gb" "gba:test.gba"; do
    slug=${pair%%:*}
    rom=${pair#*:}
    packed="$project/build/wasm-packed-$slug"
    rm -rf "$packed"
    ./scripts/pack-web-rom.sh "dist/web-releases/rag-$slug-web-$version.tar.gz" "$smoke_roms/$rom" "$packed" --title "RAG Smoke $slug"
    GIZLET_INPUT_SDK="$device_input/web/src" RAG_WEB_DIR="$packed" node web/playtest.mjs
done

ls -lh dist/web-releases/
