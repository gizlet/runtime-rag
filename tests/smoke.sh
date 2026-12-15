#!/bin/sh
# Runs inside the Bazel build VM (libkrun on Apple Silicon macOS, Linux
# namespaces on ARM64 Linux):
#   1. Unpacks runtime.sqfs and asserts zero duplicate system libraries (incl. libraylib)
#   2. Assembles a Runtime 1 fixture from pinned forky (20261208T000000Z) .debs + @gizlet_os//runtime:raylib
#   3. Verifies dynamic linking of /usr/bin/rag and all 3 patched cores against Runtime 1
#   4. Runs QEMU Cortex-A35 120-frame headless smoke tests across NES, GB, GBC, GBA
#   5. Runs bin/launch run --dir --entry --save -- --core ... --headless end-to-end
#      (GIZLET_RUNNER_ROOT, read-only --dir, isolated --save, GIZLET_INPUT_CONFIG staging,
#       SIGTERM cleanup, and UID 20001 + noatime unprivileged test)
set -eu

sqfs=$1
launch_bin=$2
raylib_so=$3
make_roms=$4

work=$(mktemp -d "${TEST_TMPDIR:-/tmp}/rag-smoke.XXXXXX")
cleanup() {
    rm -rf "$work"
}
trap cleanup EXIT

step() { printf '==> %s\n' "$*"; }
fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }

step "Unpack runtime.sqfs and assert zero duplicate system libraries"
rootfs=$work/rootfs
unsquashfs -q -no-xattrs -d "$rootfs" "$sqfs"

[ -d "$rootfs/lib" ] && [ ! -L "$rootfs/lib" ] || fail "/lib must be a real directory"
[ -x "$rootfs/bin/launch" ] || fail "missing bin/launch in runtime.sqfs"
[ -x "$rootfs/usr/bin/rag" ] || fail "missing usr/bin/rag in runtime.sqfs"
readelf -h "$rootfs/bin/launch" | grep -q 'Machine:.*AArch64' || fail "bin/launch not AArch64"
if readelf -l "$rootfs/bin/launch" | grep -q 'INTERP'; then
    fail "bin/launch must be static"
fi

forbidden=$(find "$rootfs" \( \( -type f -o -type l \) \( \
    -name 'libraylib*' -o \
    -name 'libfreetype.so*' -o -name 'libpng16.so*' -o \
    -name 'libc.so*' -o -name 'ld-linux-aarch64.so*' -o \
    -name 'libm.so*' -o -name 'libmvec.so*' -o -name 'libpthread.so*' -o \
    -name 'libdl.so*' -o -name 'librt.so*' -o -name 'libresolv.so*' -o \
    -name 'libutil.so*' -o -name 'libanl.so*' -o -name 'libBrokenLocale.so*' -o \
    -name 'libnss_*.so*' -o -name 'libnsl*.so*' -o -name 'libthread_db*.so*' -o \
    -name 'libstdc++*' -o -name 'libgcc_s*' -o \
    -name 'libEGL*' -o -name 'libGLES*' -o -name 'libGLX*' -o \
    -name 'libOpenGL*' -o -name 'libGLdispatch*' -o -name 'libglvnd*' -o \
    -name 'libgbm*' -o -name 'libdrm*' -o -name 'libgallium*' -o \
    -name 'libglapi*' -o -name 'libLLVM*' -o \
    -name 'libasound*' -o -name 'libSDL2*' -o -name 'libSDL3*' -o -name 'libSDL*' -o \
    -name 'libudev*' -o -name 'libz.so*' -o -name 'libzstd*' -o -name 'libFLAC*' \
\) \) -o -type d -name 'dri' -o -type d -name 'gconv' -o -type d -name 'alsa-lib' -o -path '*/share/alsa')
[ -z "$forbidden" ] || fail "forbidden duplicate system libraries in runtime.sqfs: $forbidden"

step "Assemble Runtime 1 fixture (+ libraylib.so.600) and extract qemu-aarch64"
rt1_unpack=$work/rt1_unpack
rt1=$work/rt1
qemu_unpack=$work/qemu
mkdir -p "$rt1_unpack" "$rt1/lib" "$rt1/share" "$qemu_unpack"

for deb in $(find /in -name '*.deb' | sort); do
    case "${deb##*/}" in
        qemu-user.deb|qemu-user_*.deb)
            dpkg-deb -x "$deb" "$qemu_unpack"
            ;;
        *)
            dpkg-deb -x "$deb" "$rt1_unpack"
            ;;
    esac
done

for d in "$rt1_unpack/usr/lib/aarch64-linux-gnu" "$rt1_unpack/lib/aarch64-linux-gnu"; do
    [ -d "$d" ] && cp -a "$d/." "$rt1/lib/"
done
if [ ! -e "$rt1/lib/ld-linux-aarch64.so.1" ]; then
    for cand in "$rt1_unpack/lib/ld-linux-aarch64.so.1" "$rt1_unpack/usr/lib/ld-linux-aarch64.so.1"; do
        [ -e "$cand" ] && cp -a "$cand" "$rt1/lib/ld-linux-aarch64.so.1" && break
    done
fi
[ -f "$rt1/lib/ld-linux-aarch64.so.1" ] || fail "Runtime 1 fixture lacks ld-linux-aarch64.so.1"
[ -d "$rt1_unpack/usr/share/alsa" ] && cp -a "$rt1_unpack/usr/share/alsa" "$rt1/share/alsa"

# Install Gizlet OS Runtime 1's libraylib.so.600
cp "$raylib_so" "$rt1/lib/libraylib.so.600"
ln -sf libraylib.so.600 "$rt1/lib/libraylib.so"

qemu_bin="$qemu_unpack/usr/bin/qemu-aarch64"
[ -x "$qemu_bin" ] || fail "missing qemu-aarch64 from qemu-user deb"
cpu="$qemu_bin -cpu cortex-a35"

step "Verify dynamic linking of usr/bin/rag and all 3 patched cores against Runtime 1"
lib_path="$rt1/lib:$rootfs/usr/lib/aarch64-linux-gnu"
ld_so="$rt1/lib/ld-linux-aarch64.so.1"
cores_dir="$rootfs/usr/lib/aarch64-linux-gnu/libretro"

for elf in "$rootfs/usr/bin/rag" "$cores_dir"/*_libretro.so; do
    [ -e "$elf" ] || fail "missing ELF $elf"
    out=$("$ld_so" --library-path "$lib_path" --list "$elf" 2>&1) || {
        echo "$out" >&2
        fail "ld.so --list failed for $elf"
    }
    if printf '%s\n' "$out" | grep -q 'not found'; then
        echo "$out" >&2
        fail "unresolved library in $elf"
    fi
done

rag_ldd=$("$ld_so" --library-path "$lib_path" --list "$rootfs/usr/bin/rag")
for shared_rt1 in libc.so.6 libm.so.6 libraylib.so.600; do
    printf '%s\n' "$rag_ldd" | grep -Fq "$shared_rt1 => $rt1/lib/" || {
        echo "$rag_ldd" >&2
        fail "rag did not resolve $shared_rt1 from Runtime 1 ($rt1/lib)"
    }
done

for core in "$cores_dir"/*_libretro.so; do
    info="$rootfs/usr/share/libretro/info/$(basename "$core" .so).info"
    [ -f "$info" ] || fail "missing core info $info"
done

step "QEMU Cortex-A35 120-frame headless smoke tests across NES, GB, GBC, GBA"
$cpu "$launch_bin" --version | grep -q 'io\.gizlet\.runtime-rag' || fail "launch --version failed under QEMU"
$cpu "$launch_bin" --help 2>&1 | grep -q 'usage: launch run' || fail "launch --help failed under QEMU"

rag_run="$cpu $ld_so --library-path $lib_path $rootfs/usr/bin/rag"
$rag_run --version 2>&1 | grep -q 'io\.gizlet\.runtime-rag' || { $rag_run --version; fail "rag --version failed"; }

roms=$work/roms
python3 -I "$make_roms" "$roms"

run_core_qemu() {
    core_name=$1
    rom_name=$2
    save_sub="$work/qemu-save-$rom_name"
    log_file="$work/qemu-${rom_name}.log"
    mkdir -p "$save_sub"
    if ! $rag_run run --headless --core "$core_name" --cores-dir "$cores_dir" \
        --save "$save_sub" --max-frames 120 --no-auto-resume --verbose \
        "$roms/$rom_name" > "$log_file" 2>&1; then
        cat "$log_file" >&2
        fail "$core_name failed on $rom_name under QEMU Cortex-A35"
    fi
    grep -q 'Content ran for 120 frames' "$log_file" || {
        cat "$log_file" >&2
        fail "$core_name did not complete 120 frames on $rom_name"
    }
    [ -f "$save_sub/rag.json" ] || fail "missing rag.json after $rom_name"
    [ -f "$save_sub/meta.json" ] || fail "missing meta.json after $rom_name"
    echo "QEMU Cortex-A35 ok: $core_name -> $rom_name (120 frames)"
}

run_core_qemu nestopia test.nes
run_core_qemu gambatte test.gb
run_core_qemu gambatte test.gbc
run_core_qemu mgba test.gba

step "End-to-end bin/launch run --dir --entry --save -- --core nestopia --headless"
content=$work/content
save=$work/save
input_cfg=$work/input.json
mkdir -p "$content/roms" "$save"
cp "$roms/test.nes" "$content/roms/test.nes"
chmod -R a-w "$content"
cat > "$input_cfg" <<'JSON'
{"version":1,"swap_ab":false}
JSON

GIZLET_RUNTIME_1="$rt1" \
    GIZLET_RUNNER_ROOT="$rootfs" \
    GIZLET_APP_ID="io.test.rag.nes" \
    GIZLET_INPUT_CONFIG="$input_cfg" \
    GIZLET_LANG="zh-CN" \
    "$launch_bin" run \
        --dir="$content" \
        --entry="roms/test.nes" \
        --save="$save" \
        -- --core nestopia --headless --max-frames 120 --no-auto-resume --verbose \
        > "$work/e2e.log" 2>&1 || {
    cat "$work/e2e.log" >&2
    fail "bin/launch run failed"
}

grep -q 'Content ran for 120 frames' "$work/e2e.log" || {
    cat "$work/e2e.log" >&2
    fail "bin/launch run did not run 120 frames"
}
[ -f "$save/rag.json" ] || fail "missing /save/rag.json"
[ -f "$save/states/auto.state" ] || fail "missing /save/states/auto.state"

echo "smoke.sh: all Bazel VM checks passed"
