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
"$python" cores/build_cores.py --out "$wasm_cores" --licenses-dir "$wasm_cores/licenses" --target "$target"

export EMCC_CFLAGS="-O3 -sUSE_GLFW=3 -sGL_ENABLE_GET_PROC_ADDRESS=1 -sALLOW_MEMORY_GROWTH=1 -sSTACK_SIZE=4194304"

meta_json=$(cargo metadata --locked --format-version=1 --filter-platform "$target")
device_input=$("$python" -c 'import json, os, sys; print(os.path.dirname(next(p["manifest_path"] for p in json.loads(sys.stdin.read())["packages"] if p["name"] == "gizlet-device-input")))' <<< "$meta_json")
rayui_dir=$("$python" -c 'import json, os, sys; print(os.path.dirname(next(p["manifest_path"] for p in json.loads(sys.stdin.read())["packages"] if p["name"] == "rayui")))' <<< "$meta_json")
raylib_sys_dir=$("$python" -c 'import json, os, sys; print(os.path.dirname(next(p["manifest_path"] for p in json.loads(sys.stdin.read())["packages"] if p["name"] == "raylib-sys")))' <<< "$meta_json")

mkdir -p dist/web-templates dist/web-releases

# 2. Build 3 single-core WASM templates: rag-nes-web, rag-gb-web, rag-gba-web.
for spec in "nes:core-nestopia" "gb:core-gambatte" "gba:core-mgba"; do
    IFS=: read -r slug feat <<EOF
$spec
EOF
    echo "=== Building WASM template: rag-$slug-web ($feat) ==="
    out="dist/web-templates/rag-$slug-web"
    rm -rf "$out"
    mkdir -p "$out/licenses"

    # Link all WASM templates through em++ so Rust's Wasm-EH runtime ABI is consistent across cores.
    RAG_STATIC_CORE_DIR="$wasm_cores" \
    cargo rustc --release --locked --target "$target" --bin rag --features "$feat" -- \
        -C linker=em++ \
        -C link-arg=--js-library -C "link-arg=$project/web/rag_web.js" \
        -C link-arg=--js-library -C "link-arg=$device_input/web/src/emscripten.js" \
        -C link-arg=-sALLOW_MEMORY_GROWTH=1 -C link-arg=-sINITIAL_MEMORY=134217728 -C link-arg=-sSTACK_SIZE=4194304 \
        -C link-arg=-sGL_ENABLE_GET_PROC_ADDRESS=1 -C link-arg=-sUSE_GLFW=3 \
        -C "link-arg=-sEXPORTED_FUNCTIONS=_main,_rag_web_checkpoint" \
        -C "link-arg=-sEXPORTED_RUNTIME_METHODS=FS,UTF8ToString,addRunDependency,removeRunDependency"

    cp "target/$target/release/rag.js" "target/$target/release/rag.wasm" "$out/"
    cp web/handheld.css web/handheld.js web/player.js "$out/"
    sed "s|\"/sdk/input/1.js\"|\"${GIZLET_INPUT_URL:-/sdk/input/1.js}\"|" web/index.html > "$out/index.html"
    cp LICENSE "$out/LICENSE"
    cp LICENSE "$out/licenses/rag-MIT.txt"
    cp "$rayui_dir/LICENSE" "$out/licenses/rayui-MIT.txt"
    cp "$rayui_dir"/fonts/{Inter-OFL.txt,SpaceGrotesk-OFL.txt,DroidSansFallback-LICENSE.txt} "$out/licenses/"
    cp "$device_input/LICENSE" "$out/licenses/gizlet-device-input-MIT.txt"
    cp "$raylib_sys_dir/raylib/LICENSE" "$out/licenses/raylib-ZLIB.txt"

    case "$slug" in
        nes)
            cp "$wasm_cores/licenses/nestopia-GPL-2.0.txt" "$out/licenses/"
            core_rows="| Nestopia UE (statically linked into \`rag.wasm\`) | GPL-2.0-or-later | \`licenses/nestopia-GPL-2.0.txt\` |"
            ;;
        gb)
            cp "$wasm_cores/licenses/gambatte-GPL-2.0.txt" "$out/licenses/"
            core_rows="| Gambatte (statically linked into \`rag.wasm\`) | GPL-2.0-or-later | \`licenses/gambatte-GPL-2.0.txt\` |"
            ;;
        gba)
            cp "$wasm_cores/licenses/mgba-MPL-2.0.txt" "$wasm_cores/licenses/libinih-BSD-3-Clause.txt" "$out/licenses/"
            core_rows="| mGBA (statically linked into \`rag.wasm\`) | MPL-2.0 | \`licenses/mgba-MPL-2.0.txt\` |
| libinih (bundled in mGBA) | BSD-3-Clause | \`licenses/libinih-BSD-3-Clause.txt\` |"
            ;;
    esac

    cat > "$out/NOTICE.md" <<EOF
# Third-Party Software Notices — rag-$slug-web ($version)

This WebAssembly template statically links RAG (\`rag\`, MIT) with its single
libretro core and supporting libraries. Complete license texts are included
under \`licenses/\`.

| Component | License | License Text |
| --- | --- | --- |
| RAG (\`rag\`) | MIT | \`licenses/rag-MIT.txt\` |
$core_rows
| raylib 6.0 | zlib/libpng | \`licenses/raylib-ZLIB.txt\` |
| gizlet/rayui | MIT | \`licenses/rayui-MIT.txt\` |
| gizlet/device-input | MIT | \`licenses/gizlet-device-input-MIT.txt\` |
| Inter & Space Grotesk fonts | OFL-1.1 | \`licenses/Inter-OFL.txt\`, \`licenses/SpaceGrotesk-OFL.txt\` |
| DroidSansFallback font | Apache-2.0 | \`licenses/DroidSansFallback-LICENSE.txt\` |

Source code and patches are published at https://github.com/gizlet/runtime-rag.
EOF

    tar -C "$out" -czf "dist/web-releases/rag-$slug-web-$version.tar.gz" .
done

# 3. Verify all 3 templates with Playwright WebGL2 headless Chromium + pack-web-rom.sh!
smoke_roms="$project/build/wasm-smoke-roms"
rm -rf "$smoke_roms"
"$python" tests/make_roms.py "$smoke_roms"

playtest_failed=0
for pair in "nes:test.nes" "gb:test.gb" "gba:test.gba"; do
    slug=${pair%%:*}
    rom=${pair#*:}
    packed="$project/build/wasm-packed-$slug"
    rm -rf "$packed"
    ./scripts/pack-web-rom.sh "dist/web-releases/rag-$slug-web-$version.tar.gz" "$smoke_roms/$rom" "$packed" --title "RAG Smoke $slug"
    play_err="$project/build/wasm-playtest-$slug.err"
    if ! DEBUG="pw:browser*" GIZLET_INPUT_SDK="$device_input/web/src" RAG_WEB_DIR="$packed" node web/playtest.mjs 2>"$play_err"; then
        echo "Playwright verification FAILED for rag-$slug-web" >&2
        tail -n 120 "$play_err" >&2 || true
        echo "=== DIAG 1: Retry rag-$slug-web with --js-flags=--no-wasm-tier-up ===" >&2
        if RAG_JS_FLAGS="--no-wasm-tier-up" GIZLET_INPUT_SDK="$device_input/web/src" RAG_WEB_DIR="$packed" node web/playtest.mjs; then
            echo "DIAG 1 RESULT: PASSED with --no-wasm-tier-up (V8 Turboshaft issue)!" >&2
        else
            echo "DIAG 1 RESULT: STILL FAILED with --no-wasm-tier-up" >&2
        fi
        case "$slug" in
            nes) df="core-nestopia" ;;
            gb)  df="core-gambatte" ;;
            gba) df="core-mgba" ;;
        esac
        echo "=== DIAG 2: Rebuild rag-$slug-web with emmalloc-memvalidate + STACK_OVERFLOW_CHECK=2 + ASSERTIONS=2 + -g2 ===" >&2
        RAG_STATIC_CORE_DIR="$wasm_cores" \
        cargo rustc --release --locked --target "$target" --bin rag --features "$df" -- \
            -C linker=em++ \
            -C link-arg=--js-library -C "link-arg=$project/web/rag_web.js" \
            -C link-arg=--js-library -C "link-arg=$device_input/web/src/emscripten.js" \
            -C link-arg=-sALLOW_MEMORY_GROWTH=1 -C link-arg=-sINITIAL_MEMORY=134217728 -C link-arg=-sSTACK_SIZE=4194304 \
            -C link-arg=-sGL_ENABLE_GET_PROC_ADDRESS=1 -C link-arg=-sUSE_GLFW=3 \
            -C link-arg=-sMALLOC=emmalloc-memvalidate -C link-arg=-sSTACK_OVERFLOW_CHECK=2 -C link-arg=-sASSERTIONS=2 -C link-arg=-g2 \
            -C "link-arg=-sEXPORTED_FUNCTIONS=_main,_rag_web_checkpoint" \
            -C "link-arg=-sEXPORTED_RUNTIME_METHODS=FS,UTF8ToString,addRunDependency,removeRunDependency" || true
        cp "target/$target/release/rag.js" "target/$target/release/rag.wasm" "$packed/" || true
        if GIZLET_INPUT_SDK="$device_input/web/src" RAG_WEB_DIR="$packed" node web/playtest.mjs; then
            echo "DIAG 2 RESULT: PASSED with emmalloc-memvalidate!" >&2
        else
            echo "DIAG 2 RESULT: FAILED with emmalloc-memvalidate" >&2
        fi
        playtest_failed=1
    fi
done
if [ "$playtest_failed" -ne 0 ]; then
    exit 1
fi

ls -lh dist/web-releases/
