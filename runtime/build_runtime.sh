#!/bin/sh
set -eu

out=$1
runtime=/tmp/runtime
mkdir -p "$runtime"

# Verify rag ARM64 binary was supplied via RAG_ARM64_BIN before assembling runtime.sqfs.
if ! readelf -h /in/rag 2>/dev/null | grep -q 'Machine:.*AArch64'; then
    echo "ERROR: /in/rag is not an AArch64 ELF binary (run via ./scripts/dev.sh or set RAG_ARM64_BIN)" >&2
    exit 1
fi

tar -xzf /in/cores-aarch64.tar.gz -C "$runtime"

install -D -m 0755 /in/launch "$runtime/bin/launch"
install -D -m 0755 /in/rag "$runtime/usr/bin/rag"
install -D -m 0644 /in/LICENSE "$runtime/usr/share/doc/runtime-rag/copyright"
install -D -m 0644 /in/cheats.ragdb "$runtime/usr/share/rag/cheats.ragdb"
install -D -m 0644 /in/libretro-database.copyright "$runtime/usr/share/doc/libretro-database/copyright"
mkdir -p "$runtime/usr/share/doc"
tar -xf /in/frontend-notices.tar -C "$runtime/usr/share/doc"

mkdir -p "$runtime/usr/share/libretro/info"
for info in /in/info/*.info; do
    install -m 0644 "$info" "$runtime/usr/share/libretro/info/$(basename "$info")"
done

# /lib must be a real empty directory (never a symlink) so bin/launch mounts a
# tmpfs there and bind-mounts Runtime 1's ld-linux-aarch64.so.1 onto it.
rm -rf "$runtime/lib" "$runtime/lib64"
mkdir -p "$runtime/lib"

mkdir -p "$runtime/etc" "$runtime/dev" "$runtime/proc" "$runtime/sys" \
    "$runtime/tmp" "$runtime/run" "$runtime/save" "$runtime/data/device/runtime/1"
cat > "$runtime/etc/ld.so.conf" <<'EOF'
/data/device/runtime/1/lib
/usr/lib/aarch64-linux-gnu
/lib/aarch64-linux-gnu
EOF
: > "$runtime/etc/asound.conf"
: > "$runtime/etc/resolv.conf"
chmod 0644 "$runtime/etc/ld.so.conf" "$runtime/etc/asound.conf" "$runtime/etc/resolv.conf"
chmod -R u-s,g-s "$runtime"

# Assert zero duplicate libc6 / libraylib / Mesa / ALSA / SDL / Runtime 1 libraries.
forbidden=$(find "$runtime" \( \( -type f -o -type l \) \( \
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
if [ -n "$forbidden" ]; then
    echo "ERROR: forbidden system libraries present in runtime.sqfs:" >&2
    echo "$forbidden" >&2
    exit 1
fi

absolute=$(find "$runtime" -type l -lname '/*')
[ -z "$absolute" ] || { echo "ERROR: absolute symlinks in runtime.sqfs: $absolute" >&2; exit 1; }

for required in \
    bin/launch \
    usr/bin/rag \
    usr/share/rag/cheats.ragdb \
    usr/share/doc/runtime-rag/copyright \
    usr/share/doc/libretro-database/copyright \
    usr/share/doc/rayui/copyright \
    usr/share/doc/gizlet-device-input/copyright \
    usr/share/doc/fonts-inter/copyright \
    usr/share/doc/fonts-space-grotesk/copyright \
    usr/share/doc/fonts-droid-sans-fallback/copyright \
    usr/share/doc/nestopia/copyright \
    usr/share/doc/gambatte/copyright \
    usr/share/doc/mgba/copyright \
    usr/share/doc/libinih/copyright \
    usr/share/doc/snes9x2010/copyright \
    usr/share/doc/beetle-pce-fast/copyright \
    usr/share/doc/beetle-wswan/copyright \
    usr/share/doc/genesis-plus-gx/copyright \
    usr/share/doc/picodrive/copyright \
    usr/share/doc/stella2014/copyright \
    usr/share/doc/mednafen-ngp/copyright \
    usr/share/doc/handy/copyright \
    usr/share/doc/mednafen-vb/copyright \
    usr/share/doc/gw/copyright \
    usr/share/doc/bluemsx/copyright \
    usr/share/doc/cbios/copyright \
    usr/share/doc/fake08/copyright \
    usr/share/common-licenses/GPL-2 \
    usr/share/common-licenses/GPL-3 \
    usr/share/common-licenses/LGPL-2.1 \
    usr/lib/aarch64-linux-gnu/libretro/nestopia_libretro.so \
    usr/lib/aarch64-linux-gnu/libretro/gambatte_libretro.so \
    usr/lib/aarch64-linux-gnu/libretro/mgba_libretro.so \
    usr/lib/aarch64-linux-gnu/libretro/snes9x2010_libretro.so \
    usr/lib/aarch64-linux-gnu/libretro/mednafen_pce_fast_libretro.so \
    usr/lib/aarch64-linux-gnu/libretro/mednafen_wswan_libretro.so \
    usr/lib/aarch64-linux-gnu/libretro/genesis_plus_gx_libretro.so \
    usr/lib/aarch64-linux-gnu/libretro/picodrive_libretro.so \
    usr/lib/aarch64-linux-gnu/libretro/stella2014_libretro.so \
    usr/lib/aarch64-linux-gnu/libretro/mednafen_ngp_libretro.so \
    usr/lib/aarch64-linux-gnu/libretro/handy_libretro.so \
    usr/lib/aarch64-linux-gnu/libretro/mednafen_vb_libretro.so \
    usr/lib/aarch64-linux-gnu/libretro/gw_libretro.so \
    usr/lib/aarch64-linux-gnu/libretro/bluemsx_libretro.so \
    usr/lib/aarch64-linux-gnu/libretro/fake08_libretro.so \
    usr/share/libretro/info/nestopia_libretro.info \
    usr/share/libretro/info/gambatte_libretro.info \
    usr/share/libretro/info/mgba_libretro.info \
    usr/share/libretro/info/snes9x2010_libretro.info \
    usr/share/libretro/info/mednafen_pce_fast_libretro.info \
    usr/share/libretro/info/mednafen_wswan_libretro.info \
    usr/share/libretro/info/genesis_plus_gx_libretro.info \
    usr/share/libretro/info/picodrive_libretro.info \
    usr/share/libretro/info/stella2014_libretro.info \
    usr/share/libretro/info/mednafen_ngp_libretro.info \
    usr/share/libretro/info/handy_libretro.info \
    usr/share/libretro/info/mednafen_vb_libretro.info \
    usr/share/libretro/info/gw_libretro.info \
    usr/share/libretro/info/bluemsx_libretro.info \
    usr/share/libretro/info/fake08_libretro.info; do
    [ -e "$runtime/$required" ] || { echo "ERROR: missing $required in runtime" >&2; exit 1; }
done

epoch=$SOURCE_DATE_EPOCH
find "$runtime" -exec touch -h -d "@$epoch" {} +
unset SOURCE_DATE_EPOCH
mkdir -p "$(dirname "/out/$out")"
mksquashfs "$runtime" "/out/$out" -comp zstd -noappend -no-xattrs -all-root \
    -all-time "$epoch" -mkfs-time "$epoch" -no-progress -quiet
