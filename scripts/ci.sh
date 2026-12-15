#!/bin/sh
# CI entry for Gizlet OS ARM64 (ubuntu-24.04-arm):
#   1. Runs shell lint, Cargo workspace tests, C launcher tests, ARM64 rag cross-compile,
#      and Bazel QEMU Cortex-A35 120-frame smoke tests across NES/GB/GBC/GBA.
#   2. Packages dist/io.gizlet.runtime-rag-<ver>-aarch64-unknown-linux-gnu-lite.gzl +
#      dist/sources/*-NOTICE.md + *-source.tar.
#   3. Runs host root + non-root + UID 20001 + noatime GZL verification on ARM64 Linux.
set -eu

project=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$project"

export BAZEL=${BAZEL:-bazel}

if [ "$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>/dev/null || echo 0)" != 0 ]; then
    sudo sysctl -q -w kernel.apparmor_restrict_unprivileged_userns=0
fi

./scripts/dev.sh test
./scripts/dev.sh package
./scripts/dev.sh smoke
