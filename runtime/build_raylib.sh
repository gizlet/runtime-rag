#!/bin/sh
# Builds raylib 6.0 (DRM + OpenGL ES 3.0, SONAME libraylib.so.600) inside the
# locked Debian forky arm64 sysroot so `cargo build --target aarch64-unknown-linux-gnu --features gizlet-os`
# links against the exact Runtime 1 ABI and QEMU/host smoke tests load it cleanly.
set -eu

out=$1
sysroot=/tmp/forky
. /in/build_sysroot.sh
trap 'teardown_forky_sysroot "$sysroot"' EXIT
setup_forky_sysroot "$sysroot" /in/debs

mkdir -p "$sysroot/tmp/raylib-unpack"
tar -xzf /in/raylib-6.0.tar.gz -C "$sysroot/tmp/raylib-unpack"
src=$(echo "$sysroot/tmp/raylib-unpack"/*)
[ -d "$src" ] || { echo "raylib archive sources missing" >&2; exit 1; }
mv "$src" "$sysroot/tmp/raylib"

chroot "$sysroot" /usr/bin/env -i \
    PATH=/usr/sbin:/usr/bin:/sbin:/bin \
    HOME=/tmp \
    LC_ALL=C \
    TZ=UTC \
    SOURCE_DATE_EPOCH="$SOURCE_DATE_EPOCH" \
    /bin/sh -eu -c '
        cd /tmp/raylib/src
        cat > Makefile.rag <<'"'"'EOF'"'"'
CC := gcc
CFLAGS := -O2 -fPIC -fvisibility=hidden -std=gnu99 -D_GNU_SOURCE -DBUILD_LIBTYPE_SHARED \
    -DPLATFORM_DRM -DGRAPHICS_API_OPENGL_ES3 -DEGL_NO_X11 \
    -DSUPPORT_FILEFORMAT_JPG=1 -DRL_DEFAULT_BATCH_BUFFERS=24 \
    -DRL_DEFAULT_BATCH_BUFFER_ELEMENTS=4096 \
    -I. -I/usr/include/libdrm
OBJS := rcore.o rshapes.o rtextures.o rtext.o rmodels.o raudio.o

/tmp/libraylib.so.600: $(OBJS)
	$(CC) -shared -Wl,-soname,libraylib.so.600 -Wl,--as-needed $(OBJS) \
	    -lGLESv2 -lEGL -ldrm -lgbm -lpthread -lrt -lm -ldl -o $@

%.o: %.c
	$(CC) $(CFLAGS) -c $< -o $@
EOF
        make -f Makefile.rag -j"$(nproc 2>/dev/null || echo 4)"
        readelf -h /tmp/libraylib.so.600 | grep -q "Machine:.*AArch64"
        readelf -dW /tmp/libraylib.so.600 | grep -q "(SONAME).*\[libraylib.so.600\]"
        readelf --dyn-syms -W /tmp/libraylib.so.600 | grep -q " GLOBAL  *DEFAULT  *[0-9][0-9]* InitWindow$"
        strip --strip-unneeded /tmp/libraylib.so.600
    '

mkdir -p "$(dirname "/out/$out")"
install -m 0755 "$sysroot/tmp/libraylib.so.600" "/out/$out"
