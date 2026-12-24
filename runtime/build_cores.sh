#!/bin/sh
set -eu

out=$1
sysroot=/tmp/forky
. /in/build_sysroot.sh
trap 'teardown_forky_sysroot "$sysroot"' EXIT
setup_forky_sysroot "$sysroot" /in/debs

src_root="$sysroot/tmp/core-src"
mkdir -p "$src_root/nestopia" "$src_root/gambatte" "$src_root/mgba" "$src_root/libinih" \
         "$src_root/bsnes" "$src_root/pce" "$src_root/wswan" \
         "$src_root/genesis_plus_gx" "$src_root/picodrive" "$src_root/stella2014" \
         "$src_root/mednafen_ngp" "$src_root/handy" "$src_root/mednafen_vb" \
         "$src_root/gw" "$src_root/bluemsx" "$src_root/fake08"

# Unpack and apply --fuzz=0 patches in the bookworm host VM (which has tar/xz/patch).
tar -xzf /in/sources/nestopia-d071ee07.tar.gz --strip-components=1 -C "$src_root/nestopia"
patch --batch -d "$src_root/nestopia" -p1 --fuzz=0 < /in/patches/nestopia-gizlet-layers.patch

tar -xzf /in/sources/gambatte-c29be25d.tar.gz --strip-components=1 -C "$src_root/gambatte"
patch --batch -d "$src_root/gambatte" -p1 --fuzz=0 < /in/patches/gambatte-gizlet-layers.patch

tar -xJf /in/sources/mgba_0.10.5+dfsg.orig.tar.xz --strip-components=1 -C "$src_root/mgba"
patch --batch -d "$src_root/mgba" -p1 --fuzz=0 < /in/patches/mgba-gizlet-layers.patch

tar -xJf /in/sources/libretro-bsnes-mercury_094+git20220807.orig.tar.xz --strip-components=1 -C "$src_root/bsnes"
patch --batch -d "$src_root/bsnes" -p1 --fuzz=0 < /in/patches/bsnes-mercury-gizlet-layers.patch

# Beetle PCE Fast orig tarball has no leading top-level directory (strip_components = 0).
tar -xzf /in/sources/libretro-beetle-pce-fast_0.9.38.7+git20160609.orig.tar.gz -C "$src_root/pce"
patch --batch -d "$src_root/pce" -p1 --fuzz=0 < /in/patches/beetle-pce-fast-gizlet-layers.patch

tar -xJf /in/sources/libretro-beetle-wswan_0.9.35.1+git20260420.orig.tar.xz --strip-components=1 -C "$src_root/wswan"
patch --batch -d "$src_root/wswan" -p1 --fuzz=0 < /in/patches/beetle-wswan-gizlet-layers.patch

tar -xzf /in/sources/libinih_63.orig.tar.gz --strip-components=1 -C "$src_root/libinih"
mkdir -p "$src_root/mgba/src/third-party/inih"
cp "$src_root/libinih/ini.c" "$src_root/libinih/ini.h" "$src_root/libinih/LICENSE.txt" \
    "$src_root/mgba/src/third-party/inih/"

# Unpack 9 standard 2D libretro cores and their pinned submodules.
tar -xzf /in/sources/genesis_plus_gx-51348f65.tar.gz --strip-components=1 -C "$src_root/genesis_plus_gx"

tar -xzf /in/sources/picodrive-dbdec263.tar.gz --strip-components=1 -C "$src_root/picodrive"
mkdir -p "$src_root/picodrive/platform/libpicofe" \
         "$src_root/picodrive/pico/sound/emu2413" \
         "$src_root/picodrive/pico/cd/libchdr" \
         "$src_root/picodrive/platform/common/dr_libs"
tar -xzf /in/sources/picodrive-libpicofe-9ed58226.tar.gz --strip-components=1 -C "$src_root/picodrive/platform/libpicofe"
tar -xzf /in/sources/picodrive-emu2413-a2dfc20f.tar.gz --strip-components=1 -C "$src_root/picodrive/pico/sound/emu2413"
tar -xzf /in/sources/picodrive-libchdr-e62ac599.tar.gz --strip-components=1 -C "$src_root/picodrive/pico/cd/libchdr"
tar -xzf /in/sources/picodrive-dr_libs-dd762b86.tar.gz --strip-components=1 -C "$src_root/picodrive/platform/common/dr_libs"

tar -xzf /in/sources/stella2014-7d1361e4.tar.gz --strip-components=1 -C "$src_root/stella2014"
patch --batch -d "$src_root/stella2014" -p1 --fuzz=0 < /in/patches/stella2014-msvc.patch

tar -xzf /in/sources/beetle_ngp-a50d5ac2.tar.gz --strip-components=1 -C "$src_root/mednafen_ngp"

tar -xzf /in/sources/handy-bc55d462.tar.gz --strip-components=1 -C "$src_root/handy"

tar -xzf /in/sources/beetle_vb-3d8052cf.tar.gz --strip-components=1 -C "$src_root/mednafen_vb"
patch --batch -d "$src_root/mednafen_vb" -p1 --fuzz=0 < /in/patches/mednafen-vb-msvc.patch

tar -xzf /in/sources/gw-864cffd1.tar.gz --strip-components=1 -C "$src_root/gw"

tar -xzf /in/sources/bluemsx-75de53a3.tar.gz --strip-components=1 -C "$src_root/bluemsx"

tar -xzf /in/sources/fake08-814991a2.tar.gz --strip-components=1 -C "$src_root/fake08"
mkdir -p "$src_root/fake08/libs/z8lua"
tar -xzf /in/sources/z8lua-e6928578.tar.gz --strip-components=1 -C "$src_root/fake08/libs/z8lua"

# Generate mGBA's minimal Linux glibc flags.h, version.c, and parallel Makefile for libretro.
mkdir -p "$src_root/mgba/gen_include/mgba"
cat > "$src_root/mgba/gen_include/mgba/flags.h" <<'EOF'
#ifndef FLAGS_H
#define FLAGS_H
#define M_CORE_GBA
#define USE_PTHREADS
#define HAVE_LOCALTIME_R
#define HAVE_STRDUP
#define HAVE_STRNDUP
#define HAVE_VASPRINTF
#define HAVE_LOCALE
#define HAVE_NEWLOCALE
#define HAVE_FREELOCALE
#define HAVE_USELOCALE
#define HAVE_SETLOCALE
#define HAVE_FUTIMENS
#define HAVE_STRTOF_L
#define HAVE_SNPRINTF_L
#endif
EOF

cat > "$src_root/mgba/version.c" <<'EOF'
#include <mgba/core/version.h>
MGBA_EXPORT const char* const gitCommit = "0.10.5-rag";
MGBA_EXPORT const char* const gitCommitShort = "0.10.5";
MGBA_EXPORT const char* const gitBranch = "release";
MGBA_EXPORT const int gitRevision = 1005;
MGBA_EXPORT const char* const binaryName = "mgba";
MGBA_EXPORT const char* const projectName = "mGBA";
MGBA_EXPORT const char* const projectVersion = "0.10.5";
EOF

cat > "$src_root/mgba/Makefile.rag" <<'EOF'
CC := gcc
CFLAGS := -std=c11 -O3 -DNDEBUG -fPIC -fno-strict-aliasing \
    -D__LIBRETRO__ -DCOLOR_16_BIT -DCOLOR_5_6_5 -DDISABLE_THREADING \
    -DMGBA_STANDALONE -DMINIMAL_CORE=2 -DM_CORE_GBA -DUSE_PTHREADS \
    -D_GNU_SOURCE -DHAVE_STRDUP -DHAVE_STRNDUP -DHAVE_LOCALTIME_R \
    -DHAVE_VASPRINTF -DHAVE_LOCALE -DHAVE_NEWLOCALE -DHAVE_FREELOCALE \
    -DHAVE_USELOCALE -DHAVE_SETLOCALE -DHAVE_FUTIMENS -DHAVE_STRTOF_L \
    -Igen_include -Isrc -Iinclude -I/in/include

SRCS := \
    version.c \
    src/arm/arm.c src/arm/decoder-arm.c src/arm/decoder-thumb.c src/arm/decoder.c \
    src/arm/isa-arm.c src/arm/isa-thumb.c \
    src/core/bitmap-cache.c src/core/cache-set.c src/core/cheats.c src/core/config.c \
    src/core/core.c src/core/directories.c src/core/input.c src/core/interface.c \
    src/core/library.c src/core/lockstep.c src/core/log.c src/core/map-cache.c \
    src/core/mem-search.c src/core/rewind.c src/core/serialize.c src/core/sync.c \
    src/core/thread.c src/core/tile-cache.c src/core/timing.c \
    src/gb/audio.c \
    src/gba/audio.c src/gba/bios.c \
    src/gba/cart/ereader.c src/gba/cart/gpio.c src/gba/cart/matrix.c src/gba/cart/vfame.c \
    src/gba/cheats.c src/gba/cheats/codebreaker.c src/gba/cheats/gameshark.c src/gba/cheats/parv3.c \
    src/gba/core.c src/gba/dma.c src/gba/gba.c src/gba/hle-bios.c src/gba/input.c \
    src/gba/io.c src/gba/memory.c src/gba/overrides.c \
    src/gba/renderers/cache-set.c src/gba/renderers/common.c src/gba/renderers/gl.c \
    src/gba/renderers/software-bg.c src/gba/renderers/software-mode0.c \
    src/gba/renderers/software-obj.c src/gba/renderers/video-software.c \
    src/gba/savedata.c src/gba/serialize.c src/gba/sharkport.c src/gba/sio.c \
    src/gba/sio/gbp.c src/gba/sio/joybus.c src/gba/timer.c src/gba/video.c \
    src/platform/libretro/libretro.c src/platform/posix/memory.c \
    src/third-party/blip_buf/blip_buf.c src/third-party/inih/ini.c \
    src/util/circle-buffer.c src/util/configuration.c src/util/convolve.c \
    src/util/crc32.c src/util/elf-read.c src/util/export.c src/util/formatting.c \
    src/util/gbk-table.c src/util/hash.c src/util/patch-fast.c src/util/patch-ips.c \
    src/util/patch-ups.c src/util/patch.c src/util/png-io.c src/util/ring-fifo.c \
    src/util/string.c src/util/table.c src/util/text-codec.c src/util/vfs.c \
    src/util/vfs/vfs-dirent.c src/util/vfs/vfs-fd.c src/util/vfs/vfs-fifo.c src/util/vfs/vfs-mem.c

OBJS := $(SRCS:.c=.o)

all: mgba_libretro.so

mgba_libretro.so: $(OBJS)
	$(CC) -shared -Wl,--no-undefined -o $@ $(OBJS) -lm

%.o: %.c
	$(CC) $(CFLAGS) -c -o $@ $<
EOF

chroot "$sysroot" /usr/bin/env -i \
    PATH=/usr/sbin:/usr/bin:/sbin:/bin \
    HOME=/tmp \
    LC_ALL=C \
    TZ=UTC \
    SOURCE_DATE_EPOCH="$SOURCE_DATE_EPOCH" \
    /bin/sh -eu -c '
        jobs=$(nproc 2>/dev/null || echo 4)
        stage=/tmp/cores-stage
        mkdir -p "$stage/usr/lib/aarch64-linux-gnu/libretro" \
                 "$stage/usr/share/libretro/system/bluemsx/Machines" \
                 "$stage/usr/share/doc/nestopia" \
                 "$stage/usr/share/doc/gambatte" \
                 "$stage/usr/share/doc/mgba" \
                 "$stage/usr/share/doc/libinih" \
                 "$stage/usr/share/doc/bsnes-mercury" \
                 "$stage/usr/share/doc/beetle-pce-fast" \
                 "$stage/usr/share/doc/beetle-wswan" \
                 "$stage/usr/share/doc/genesis-plus-gx" \
                 "$stage/usr/share/doc/picodrive" \
                 "$stage/usr/share/doc/stella2014" \
                 "$stage/usr/share/doc/mednafen-ngp" \
                 "$stage/usr/share/doc/handy" \
                 "$stage/usr/share/doc/mednafen-vb" \
                 "$stage/usr/share/doc/gw" \
                 "$stage/usr/share/doc/bluemsx" \
                 "$stage/usr/share/doc/cbios" \
                 "$stage/usr/share/doc/fake08" \
                 "$stage/usr/share/common-licenses"

        # 1. Nestopia (NES/FC)
        make -C /tmp/core-src/nestopia/libretro -j"$jobs" platform=unix \
            GIT_VERSION=" rag" CPPFLAGS="-I/in/include" \
            GCC_FLAGS="-O3 -fomit-frame-pointer"
        strip --strip-unneeded /tmp/core-src/nestopia/libretro/nestopia_libretro.so
        install -m 0755 /tmp/core-src/nestopia/libretro/nestopia_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/nestopia_libretro.so"
        install -m 0644 /tmp/core-src/nestopia/COPYING "$stage/usr/share/doc/nestopia/copyright"

        # 2. Gambatte (GB/GBC)
        make -C /tmp/core-src/gambatte -f Makefile.libretro -j"$jobs" platform=unix \
            HAVE_NETWORK=0 GIT_VERSION=" rag" INCFLAGS_PLATFORM="-I/in/include"
        strip --strip-unneeded /tmp/core-src/gambatte/gambatte_libretro.so
        install -m 0755 /tmp/core-src/gambatte/gambatte_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/gambatte_libretro.so"
        install -m 0644 /tmp/core-src/gambatte/COPYING "$stage/usr/share/doc/gambatte/copyright"

        # 3. mGBA (GBA)
        make -C /tmp/core-src/mgba -f Makefile.rag -j"$jobs"
        strip --strip-unneeded /tmp/core-src/mgba/mgba_libretro.so
        install -m 0755 /tmp/core-src/mgba/mgba_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/mgba_libretro.so"
        install -m 0644 /tmp/core-src/mgba/LICENSE "$stage/usr/share/doc/mgba/copyright"
        install -m 0644 /tmp/core-src/libinih/LICENSE.txt "$stage/usr/share/doc/libinih/copyright"

        # 4. bsnes-mercury Performance (SNES / SFC)
        make -C /tmp/core-src/bsnes -j"$jobs" platform=unix PROFILE=performance \
            CPPFLAGS="-I/in/include -O3"
        strip --strip-unneeded /tmp/core-src/bsnes/bsnes_mercury_performance_libretro.so
        install -m 0755 /tmp/core-src/bsnes/bsnes_mercury_performance_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/bsnes_mercury_performance_libretro.so"
        install -m 0644 /in/licenses/bsnes-mercury-copyright "$stage/usr/share/doc/bsnes-mercury/copyright"

        # 5. Beetle PCE Fast (PC Engine / TurboGrafx-16 / PCE-CD)
        make -C /tmp/core-src/pce -j"$jobs" platform=unix CPPFLAGS="-I/in/include"
        strip --strip-unneeded /tmp/core-src/pce/mednafen_pce_fast_libretro.so
        install -m 0755 /tmp/core-src/pce/mednafen_pce_fast_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/mednafen_pce_fast_libretro.so"
        install -m 0644 /in/licenses/beetle-pce-fast-copyright "$stage/usr/share/doc/beetle-pce-fast/copyright"

        # 6. Beetle WonderSwan (WS / WSC)
        make -C /tmp/core-src/wswan -j"$jobs" platform=unix CPPFLAGS="-I/in/include"
        strip --strip-unneeded /tmp/core-src/wswan/mednafen_wswan_libretro.so
        install -m 0755 /tmp/core-src/wswan/mednafen_wswan_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/mednafen_wswan_libretro.so"
        install -m 0644 /in/licenses/beetle-wswan-copyright "$stage/usr/share/doc/beetle-wswan/copyright"

        # 7. Genesis Plus GX (MD / SMS / GG / Sega CD)
        make -C /tmp/core-src/genesis_plus_gx -f Makefile.libretro -j"$jobs" platform=unix \
            HAVE_CHD=1 HAVE_CDROM=0 GIT_VERSION=" rag"
        strip --strip-unneeded /tmp/core-src/genesis_plus_gx/genesis_plus_gx_libretro.so
        install -m 0755 /tmp/core-src/genesis_plus_gx/genesis_plus_gx_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/genesis_plus_gx_libretro.so"
        install -m 0644 /tmp/core-src/genesis_plus_gx/LICENSE.txt \
            "$stage/usr/share/doc/genesis-plus-gx/copyright"

        # 8. PicoDrive (Sega 32X / MD)
        make -C /tmp/core-src/picodrive -f Makefile.libretro -j"$jobs" platform=unix \
            ARCH=aarch64 PLATFORM_TREMOR=1 PLATFORM_ZLIB=1 GIT_REVISION="-rag"
        strip --strip-unneeded /tmp/core-src/picodrive/picodrive_libretro.so
        install -m 0755 /tmp/core-src/picodrive/picodrive_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/picodrive_libretro.so"
        install -m 0644 /tmp/core-src/picodrive/COPYING \
            "$stage/usr/share/doc/picodrive/copyright"

        # 9. Stella 2014 (Atari 2600)
        make -C /tmp/core-src/stella2014 -j"$jobs" platform=unix GIT_VERSION=" rag"
        strip --strip-unneeded /tmp/core-src/stella2014/stella2014_libretro.so
        install -m 0755 /tmp/core-src/stella2014/stella2014_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/stella2014_libretro.so"
        install -m 0644 /tmp/core-src/stella2014/stella/license.txt \
            "$stage/usr/share/doc/stella2014/copyright"

        # 10. Beetle NeoPop (Neo Geo Pocket / Color)
        make -C /tmp/core-src/mednafen_ngp -j"$jobs" platform=unix GIT_VERSION=" rag"
        strip --strip-unneeded /tmp/core-src/mednafen_ngp/mednafen_ngp_libretro.so
        install -m 0755 /tmp/core-src/mednafen_ngp/mednafen_ngp_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/mednafen_ngp_libretro.so"
        install -m 0644 /tmp/core-src/mednafen_ngp/COPYING \
            "$stage/usr/share/doc/mednafen-ngp/copyright"

        # 11. Handy (Atari Lynx)
        make -C /tmp/core-src/handy -j"$jobs" platform=unix GIT_VERSION=" rag"
        strip --strip-unneeded /tmp/core-src/handy/handy_libretro.so
        install -m 0755 /tmp/core-src/handy/handy_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/handy_libretro.so"
        install -m 0644 /tmp/core-src/handy/lynx/license.txt \
            "$stage/usr/share/doc/handy/copyright"

        # 12. Beetle VB (Virtual Boy)
        make -C /tmp/core-src/mednafen_vb -j"$jobs" platform=unix \
            HAVE_GLES=0 HAVE_OPENGL=0 HAVE_VR=0 GIT_VERSION=" rag"
        strip --strip-unneeded /tmp/core-src/mednafen_vb/mednafen_vb_libretro.so
        install -m 0755 /tmp/core-src/mednafen_vb/mednafen_vb_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/mednafen_vb_libretro.so"
        install -m 0644 /tmp/core-src/mednafen_vb/COPYING \
            "$stage/usr/share/doc/mednafen-vb/copyright"

        # 13. GW (Game & Watch)
        make -C /tmp/core-src/gw -f Makefile.libretro -j"$jobs" platform=unix
        strip --strip-unneeded /tmp/core-src/gw/gw_libretro.so
        install -m 0755 /tmp/core-src/gw/gw_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/gw_libretro.so"
        install -m 0644 /tmp/core-src/gw/LICENSE \
            "$stage/usr/share/doc/gw/copyright"

        # 14. blueMSX (MSX / MSX2) + open-source BSD-2-Clause C-BIOS fallback (no proprietary BIOSes)
        make -C /tmp/core-src/bluemsx -f Makefile.libretro -j"$jobs" platform=unix \
            GIT_VERSION=" rag" \
            CC="cc -std=gnu11 -Wno-incompatible-pointer-types -Wno-int-conversion -Wno-implicit-function-declaration"
        strip --strip-unneeded /tmp/core-src/bluemsx/bluemsx_libretro.so
        install -m 0755 /tmp/core-src/bluemsx/bluemsx_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/bluemsx_libretro.so"
        install -m 0644 /tmp/core-src/bluemsx/license.txt \
            "$stage/usr/share/doc/bluemsx/copyright"
        cp -r /tmp/core-src/bluemsx/system/bluemsx/Databases \
            "$stage/usr/share/libretro/system/bluemsx/Databases"
        for m in "MSX - C-BIOS" "MSX2 - C-BIOS" "MSX2+ - C-BIOS"; do
            cp -r "/tmp/core-src/bluemsx/system/bluemsx/Machines/$m" \
                "$stage/usr/share/libretro/system/bluemsx/Machines/$m"
        done
        install -m 0644 "/tmp/core-src/bluemsx/system/bluemsx/Machines/MSX - C-BIOS/cbios.txt" \
            "$stage/usr/share/doc/cbios/copyright"

        # 15. FAKE-08 (PICO-8)
        make -C /tmp/core-src/fake08/platform/libretro -j"$jobs" platform=unix
        strip --strip-unneeded /tmp/core-src/fake08/platform/libretro/fake08_libretro.so
        install -m 0755 /tmp/core-src/fake08/platform/libretro/fake08_libretro.so \
            "$stage/usr/lib/aarch64-linux-gnu/libretro/fake08_libretro.so"
        install -m 0644 /tmp/core-src/fake08/LICENSE.MD \
            "$stage/usr/share/doc/fake08/copyright"

        # Install complete GPL/LGPL texts referenced by the Debian copyright summaries.
        install -m 0644 /in/licenses/GPL-2.0.txt "$stage/usr/share/common-licenses/GPL-2"
        install -m 0644 /in/licenses/GPL-3.0.txt "$stage/usr/share/common-licenses/GPL-3"
        install -m 0644 /in/licenses/LGPL-2.1.txt "$stage/usr/share/common-licenses/LGPL-2.1"

        for so in "$stage/usr/lib/aarch64-linux-gnu/libretro"/*_libretro.so; do
            readelf -h "$so" | grep -q "Machine:.*AArch64"
        done

        tar --sort=name --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 --numeric-owner \
            -C "$stage" -czf /tmp/cores-aarch64.tar.gz .
    '

mkdir -p "$(dirname "/out/$out")"
install -m 0644 "$sysroot/tmp/cores-aarch64.tar.gz" "/out/$out"
