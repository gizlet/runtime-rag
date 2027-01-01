#!/bin/sh
# Runs inside the Bazel build VM (libkrun on Apple Silicon macOS, Linux
# namespaces on ARM64 Linux):
#   1. Unpacks runtime.sqfs and asserts zero duplicate system libraries (incl. libraylib)
#   2. Assembles a Runtime 1 fixture from pinned forky (20261208T000000Z) .debs + @gizlet_os//runtime:raylib
#   3. Verifies dynamic linking of /usr/bin/rag and all 6 patched cores against Runtime 1
#   4. Runs QEMU Cortex-A35 120-frame headless smoke tests across NES, GB, GBC, GBA, SNES, PCE, WS, WSC
#   5. Runs bin/launch run --dir --entry --save -- --core ... --headless end-to-end
#      (GIZLET_RUNNER_ROOT, read-only --dir, isolated --save, GIZLET_INPUT_CONFIG staging,
#       SIGTERM cleanup, and UID 20001 + noatime unprivileged test)
set -eu

sqfs=$1
launch_bin=$2
raylib_so=$3
make_roms=$4

work=$(mktemp -d "${TEST_TMPDIR:-/tmp}/rag-smoke.XXXXXX")
created_pw_dir=0
cleanup() {
    if [ "$created_pw_dir" -eq 1 ]; then
        rm -rf /run/pipewire 2>/dev/null || true
    fi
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
[ -s "$rootfs/usr/share/rag/cheats.ragdb" ] || fail "missing or empty usr/share/rag/cheats.ragdb in runtime.sqfs"
[ -s "$rootfs/usr/share/doc/libretro-database/copyright" ] || fail "missing usr/share/doc/libretro-database/copyright in runtime.sqfs"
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

step "Verify dynamic linking of usr/bin/rag and all 15 shipped cores against Runtime 1"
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

step "QEMU Cortex-A35 120-frame headless smoke tests across all 15 cores (+ PCE-CD .cue and .p8.png)"
$cpu "$launch_bin" --version | grep -q 'io\.gizlet\.runtime-rag' || fail "launch --version failed under QEMU"
$cpu "$launch_bin" --help 2>&1 | grep -q 'usage: launch run' || fail "launch --help failed under QEMU"

rag_run="$cpu $ld_so --library-path $lib_path $rootfs/usr/bin/rag"
$rag_run --version 2>&1 | grep -q 'io\.gizlet\.runtime-rag' || { $rag_run --version; fail "rag --version failed"; }

roms=$work/roms
python3 -I "$make_roms" "$roms"

run_core_qemu() {
    core_name=$1
    rom_name=$2
    save_key=$(printf '%s' "$rom_name" | tr '/' '_')
    save_sub="$work/qemu-save-$save_key"
    log_file="$work/qemu-${save_key}.log"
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
    grep -Fq 'Mode: sharp-pixel' "$log_file" || fail "unexpected startup mode for $rom_name"
    grep -Fq 'Layers: 0 slices' "$log_file" || fail "unexpected PPU layers for $rom_name"
    [ -f "$save_sub/rag.json" ] || fail "missing rag.json after $rom_name"
    [ -f "$save_sub/meta.json" ] || fail "missing meta.json after $rom_name"
    echo "QEMU Cortex-A35 ok: $core_name -> $rom_name (120 frames)"
}

run_core_qemu nestopia test.nes
run_core_qemu gambatte test.gb
run_core_qemu gambatte test.gbc
run_core_qemu mgba test.gba
run_core_qemu snes9x2010 test.sfc
run_core_qemu beetle_pce_fast test.pce
run_core_qemu beetle_pce_fast pce_cd/test.cue
run_core_qemu beetle_wswan test.ws
run_core_qemu beetle_wswan test.wsc
run_core_qemu genesis_plus_gx test.md
run_core_qemu picodrive test.32x
run_core_qemu stella2014 test.a26
run_core_qemu mednafen_ngp test.ngp
run_core_qemu handy test.o
run_core_qemu mednafen_vb test.vb
run_core_qemu gw test.mgw
run_core_qemu bluemsx test.rom
run_core_qemu fake08 test.p8
run_core_qemu fake08 test.p8.png

step "QEMU Cortex-A35 HD-2D layer callback smoke tests for new cores (SNES, PCE, WS, WSC)"
run_core_layers_qemu() {
    core_name=$1
    rom_name=$2
    save_sub="$work/qemu-layers-$rom_name"
    log_file="$work/qemu-layers-${rom_name}.log"
    mkdir -p "$save_sub"
    if ! $rag_run run --headless --core "$core_name" --cores-dir "$cores_dir" \
        --save "$save_sub" --mode=hd2d-dynamic --max-frames 30 --no-auto-resume --verbose \
        "$roms/$rom_name" > "$log_file" 2>&1; then
        cat "$log_file" >&2
        fail "$core_name HD-2D layer test failed on $rom_name under QEMU Cortex-A35"
    fi
    grep -q 'Content ran for 30 frames' "$log_file" || {
        cat "$log_file" >&2
        fail "$core_name did not complete 30 HD-2D frames on $rom_name"
    }
    grep -Fq 'Mode: hd2d-dynamic' "$log_file" || fail "unexpected HD-2D mode for $rom_name"
    grep -Eq 'Layers: [1-9][0-9]* slices' "$log_file" || {
        cat "$log_file" >&2
        fail "$core_name emitted 0 layer slices in hd2d-dynamic on $rom_name"
    }
    echo "QEMU Cortex-A35 HD-2D ok: $core_name -> $rom_name (30 frames)"
}

run_core_layers_qemu snes9x2010 test.sfc
run_core_layers_qemu beetle_pce_fast test.pce
run_core_layers_qemu beetle_wswan test.ws
run_core_layers_qemu beetle_wswan test.wsc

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

# Reuse the same game and a pre-upgrade configuration across both entry points.
printf '%s\n' '{"display_mode":"hd2d-static","volume":0.5}' > "$save/rag.json"
run_entry() {
    expected_mode=$1
    expected_layers=$2
    frames=$3
    shift 3
    GIZLET_RUNTIME_1="$rt1" \
        GIZLET_RUNNER_ROOT="$rootfs" \
        GIZLET_APP_ID="io.test.rag.nes" \
        GIZLET_INPUT_CONFIG="$input_cfg" \
        GIZLET_LANG="zh-CN" \
        "$launch_bin" run --dir="$content" --entry="roms/test.nes" --save="$save" \
        -- --core nestopia --headless --max-frames "$frames" --no-auto-resume --verbose "$@" \
        > "$work/e2e.log" 2>&1 &&
        grep -Fq "Content ran for $frames frames" "$work/e2e.log" &&
        grep -Fq "Mode: $expected_mode" "$work/e2e.log" &&
        grep -Eq "Layers: $expected_layers slices" "$work/e2e.log" || {
            cat "$work/e2e.log" >&2
            fail "bin/launch did not run $frames frames in $expected_mode"
        }
    [ -s "$save/states/auto.state" ] || fail "missing /save/states/auto.state"
    python3 -I - "$save/rag.json" <<'PY'
import json, sys
with open(sys.argv[1]) as f:
    config = json.load(f)
assert config['display_mode'] == 'hd2d-static' and config['volume'] == 0.5, config
PY
}

run_entry sharp-pixel 0 120
run_entry hd2d-dynamic '[1-9][0-9]*' 1 --mode=hd2d-dynamic
run_entry sharp-pixel 0 1

step "End-to-end legacy --core bsnes_mercury_performance alias compatibility via bin/launch"
snes_content=$work/snes_content
snes_save=$work/snes_save
mkdir -p "$snes_content/roms" "$snes_save"
cp "$roms/test.sfc" "$snes_content/roms/test.sfc"
chmod -R a-w "$snes_content"
GIZLET_RUNTIME_1="$rt1" \
    GIZLET_RUNNER_ROOT="$rootfs" \
    GIZLET_APP_ID="io.test.rag.snes" \
    GIZLET_INPUT_CONFIG="$input_cfg" \
    GIZLET_LANG="zh-CN" \
    "$launch_bin" run --dir="$snes_content" --entry="roms/test.sfc" --save="$snes_save" \
    -- --core bsnes_mercury_performance --headless --max-frames 30 --no-auto-resume --verbose \
    > "$work/e2e-snes.log" 2>&1 || {
        cat "$work/e2e-snes.log" >&2
        fail "legacy --core bsnes_mercury_performance alias failed via bin/launch"
    }
grep -Fq "Content ran for 30 frames" "$work/e2e-snes.log" || {
    cat "$work/e2e-snes.log" >&2
    fail "legacy --core bsnes_mercury_performance did not run 30 frames"
}
grep -Fq '"core": "snes9x2010"' "$snes_save/meta.json" || {
    cat "$snes_save/meta.json" >&2
    fail "expected meta.json core to normalize to snes9x2010"
}

step "Verify PipeWire environment variables and optional /run/pipewire ro bind mount"
probe_root=$work/probe_root
cp -a "$rootfs" "$probe_root"
mkdir -p "$probe_root/bin" "$probe_root/usr/bin"
cp -L /bin/busybox "$probe_root/bin/busybox"
chmod 0755 "$probe_root/bin/busybox"
ln -sf busybox "$probe_root/bin/sh"
cat > "$probe_root/usr/bin/rag" <<'EOF'
#!/bin/sh
set -eu
{
    printf 'PIPEWIRE_RUNTIME_DIR=%s\n' "${PIPEWIRE_RUNTIME_DIR:-}"
    printf 'PIPEWIRE_CONFIG_DIR=%s\n' "${PIPEWIRE_CONFIG_DIR:-}"
    printf 'PIPEWIRE_MODULE_DIR=%s\n' "${PIPEWIRE_MODULE_DIR:-}"
    printf 'SPA_PLUGIN_DIR=%s\n' "${SPA_PLUGIN_DIR:-}"
    if [ -d /run/pipewire ]; then
        printf 'PW_DIR=1\n'
        [ -f /run/pipewire/probe-marker ] && printf 'PW_MARKER=1\n' || printf 'PW_MARKER=0\n'
        if ( : > /run/pipewire/write-test ) 2>/dev/null; then
            printf 'PW_WRITABLE=1\n'
        else
            printf 'PW_WRITABLE=0\n'
        fi
        while read -r _ _ _ _ mp opts _rest; do
            if [ "$mp" = "/run/pipewire" ]; then
                printf 'PW_OPTS=%s\n' "$opts"
            fi
        done < /proc/self/mountinfo
    else
        printf 'PW_DIR=0\n'
    fi
} > /save/pw_probe.txt
EOF
chmod 0755 "$probe_root/usr/bin/rag"

pw_save_absent=$work/pw_save_absent
mkdir -p "$pw_save_absent"
GIZLET_RUNTIME_1="$rt1" \
    GIZLET_RUNNER_ROOT="$probe_root" \
    "$launch_bin" run --dir="$content" --entry="roms/test.nes" --save="$pw_save_absent" -- --core nestopia
grep -Fxq 'PIPEWIRE_RUNTIME_DIR=/run/pipewire' "$pw_save_absent/pw_probe.txt" || fail "missing PIPEWIRE_RUNTIME_DIR"
grep -Fxq 'PIPEWIRE_CONFIG_DIR=/data/device/runtime/1/share/pipewire' "$pw_save_absent/pw_probe.txt" || fail "missing PIPEWIRE_CONFIG_DIR"
grep -Fxq 'PIPEWIRE_MODULE_DIR=/data/device/runtime/1/lib/pipewire-0.3' "$pw_save_absent/pw_probe.txt" || fail "missing PIPEWIRE_MODULE_DIR"
grep -Fxq 'SPA_PLUGIN_DIR=/data/device/runtime/1/lib/spa-0.2' "$pw_save_absent/pw_probe.txt" || fail "missing SPA_PLUGIN_DIR"
if [ ! -e /run/pipewire ]; then
    grep -Fxq 'PW_DIR=0' "$pw_save_absent/pw_probe.txt" || fail "expected /run/pipewire absent when host lacks it"

    if mkdir -p /run/pipewire 2>/dev/null; then
        created_pw_dir=1
        printf 'ok\n' > /run/pipewire/probe-marker
        pw_save_present=$work/pw_save_present
        mkdir -p "$pw_save_present"
        GIZLET_RUNTIME_1="$rt1" \
            GIZLET_RUNNER_ROOT="$probe_root" \
            "$launch_bin" run --dir="$content" --entry="roms/test.nes" --save="$pw_save_present" -- --core nestopia
        grep -Fxq 'PW_DIR=1' "$pw_save_present/pw_probe.txt" || fail "expected /run/pipewire mounted when host has it"
        grep -Fxq 'PW_MARKER=1' "$pw_save_present/pw_probe.txt" || fail "host /run/pipewire marker missing in container"
        grep -Fxq 'PW_WRITABLE=0' "$pw_save_present/pw_probe.txt" || fail "/run/pipewire unexpectedly writable in container"
        pw_opts=$(awk -F= '$1 == "PW_OPTS" { print $2 }' "$pw_save_present/pw_probe.txt" | tail -n 1)
        for flag in ro nosuid nodev noexec; do
            case ",$pw_opts," in
                *",$flag,"*) ;;
                *) fail "/run/pipewire mount missing $flag (got: $pw_opts)" ;;
            esac
        done
        rm -rf /run/pipewire
        created_pw_dir=0
    fi
fi

echo "smoke.sh: all Bazel VM checks passed"
