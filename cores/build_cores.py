#!/usr/bin/env python3
"""Fetch, verify SHA-256, patch (--fuzz=0), and compile the 15 RAG libretro cores.

Supports:
  - macOS (aarch64-apple-darwin, x86_64-apple-darwin) -> *_libretro.dylib
  - Windows (x86_64-pc-windows-msvc) -> *_libretro.dll
  - Linux ARM64 (aarch64-unknown-linux-gnu) -> *_libretro.so
  - WASM Emscripten (wasm32-unknown-emscripten) -> lib*_libretro.a (static archives, nestopia/gambatte/mgba)

Usage:
  build_cores.py --out DIR [--target TARGET]
                 [--cores nestopia,gambatte,...]
                 [--cache-dir DIR] [--work-dir DIR]
                 [--licenses-dir DIR] [--system-dir DIR]
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import time
from urllib.request import Request, urlopen

DEFAULT_CORES = ",".join([
    "nestopia",
    "gambatte",
    "mgba",
    "bsnes_mercury_performance",
    "beetle_pce_fast",
    "beetle_wswan",
    "genesis_plus_gx",
    "picodrive",
    "stella2014",
    "mednafen_ngp",
    "handy",
    "mednafen_vb",
    "gw",
    "bluemsx",
    "fake08",
])

CORE_BUNDLED_DEPS: dict[str, list[str]] = {
    "mgba": ["libinih"],
    "fake08": ["z8lua"],
    "picodrive": [
        "picodrive-libpicofe",
        "picodrive-emu2413",
        "picodrive-libchdr",
        "picodrive-dr_libs",
    ],
}


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        while True:
            chunk = fh.read(1 << 20)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def fetch_verified(urls: list[str], expected_sha: str, dest: Path) -> Path:
    dest.parent.mkdir(parents=True, exist_ok=True)
    if dest.is_file() and sha256_file(dest) == expected_sha:
        return dest
    tmp = dest.with_suffix(dest.suffix + ".part")
    last_err = None
    for url in urls:
        for attempt in range(3):
            try:
                print(f"[cores] Downloading {dest.name} from {url} ...", flush=True)
                req = Request(url, headers={"User-Agent": "gizlet-runtime-rag/0.3"})
                with urlopen(req, timeout=180) as resp, tmp.open("wb") as out:
                    shutil.copyfileobj(resp, out)
                got = sha256_file(tmp)
                if got != expected_sha:
                    tmp.unlink(missing_ok=True)
                    raise ValueError(f"SHA-256 mismatch for {dest.name}: got {got}, want {expected_sha}")
                tmp.replace(dest)
                return dest
            except Exception as exc:
                tmp.unlink(missing_ok=True)
                last_err = exc
                if attempt < 2:
                    time.sleep(2 * (attempt + 1))
    raise RuntimeError(f"Failed downloading {dest.name}: {last_err}")


def extract_tar(archive: Path, dest: Path, strip_components: int = 1) -> None:
    if dest.exists():
        shutil.rmtree(dest)
    dest.mkdir(parents=True, exist_ok=True)
    with tarfile.open(archive, "r:*") as tf:
        members = tf.getmembers()
        for m in members:
            parts = Path(m.name).parts
            if len(parts) <= strip_components:
                continue
            rel = Path(*parts[strip_components:])
            if rel.is_absolute() or ".." in rel.parts:
                continue
            target = dest / rel
            if m.isdir():
                target.mkdir(parents=True, exist_ok=True)
            elif m.isfile():
                target.parent.mkdir(parents=True, exist_ok=True)
                src = tf.extractfile(m)
                if src is not None:
                    with src, target.open("wb") as out:
                        shutil.copyfileobj(src, out)


def apply_patch_fuzz0(src_dir: Path, patch_file: Path) -> None:
    """Apply a unified diff strictly with zero fuzz. Uses `patch` or `git apply`."""
    patch_bin = shutil.which("patch")
    if patch_bin:
        with patch_file.open("rb") as pf:
            res = subprocess.run(
                [patch_bin, "--batch", "-d", str(src_dir), "-p1", "--fuzz=0"],
                stdin=pf,
                capture_output=True,
            )
            if res.returncode == 0:
                return
            # Retry with git apply --ignore-whitespace when upstream files use CRLF (e.g. Windows).
            git_bin = shutil.which("git")
            if git_bin:
                res_git = subprocess.run(
                    [git_bin, "apply", "--ignore-whitespace", "-p1", str(patch_file.resolve())],
                    cwd=str(src_dir),
                    capture_output=True,
                )
                if res_git.returncode == 0:
                    return
            sys.stderr.write(res.stderr.decode(errors="replace"))
            sys.stderr.write(res.stdout.decode(errors="replace"))
            raise RuntimeError(f"patch failed on {src_dir} with {patch_file}")
    # Fallback (e.g. Windows runners with Git for Windows): git apply
    git_bin = shutil.which("git")
    if not git_bin:
        raise RuntimeError("Neither `patch` nor `git` found in PATH")
    res = subprocess.run(
        [git_bin, "apply", "--ignore-whitespace", "-p1", str(patch_file.resolve())],
        cwd=str(src_dir),
        capture_output=True,
    )
    if res.returncode != 0:
        sys.stderr.write(res.stderr.decode(errors="replace"))
        raise RuntimeError(f"git apply failed on {src_dir} with {patch_file}")


def run_cmd(cmd: list[str], env: dict | None = None) -> None:
    print("+", " ".join(cmd), flush=True)
    subprocess.run(cmd, check=True, env=env)


def find_built_artifact(build_dir: Path, stem: str, static: bool) -> Path:
    if static:
        patterns = [f"lib{stem}.a", f"{stem}.a", f"{stem}.lib"]
    else:
        patterns = [f"{stem}.so", f"{stem}.dylib", f"{stem}.dll", f"lib{stem}.so", f"lib{stem}.dylib"]
    for pat in patterns:
        matches = list(build_dir.rglob(pat))
        if matches:
            return matches[0]
    raise FileNotFoundError(f"Could not locate built artifact for {stem} under {build_dir}")


def install_bluemsx_cbios(bluemsx_dir: Path, system_dir: Path) -> None:
    """Copy ONLY open-source BSD-2-Clause C-BIOS machines & XML DBs (zero proprietary BIOSes)."""
    src_root = bluemsx_dir / "system" / "bluemsx"
    dst_root = system_dir / "bluemsx"
    if dst_root.exists():
        shutil.rmtree(dst_root)
    db_src = src_root / "Databases"
    if db_src.is_dir():
        shutil.copytree(db_src, dst_root / "Databases")
    for machine in ("MSX - C-BIOS", "MSX2 - C-BIOS", "MSX2+ - C-BIOS"):
        m_src = src_root / "Machines" / machine
        if m_src.is_dir():
            shutil.copytree(m_src, dst_root / "Machines" / machine)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True, help="Output directory for built core artifacts")
    ap.add_argument("--target", default="", help="Target triple (optional; defaults to host)")
    ap.add_argument("--cores", default=DEFAULT_CORES, help="Comma-separated core list")
    ap.add_argument("--cache-dir", default="", help="Tarball download cache directory")
    ap.add_argument("--work-dir", default="", help="Scratch build directory")
    ap.add_argument("--licenses-dir", default="", help="Optional directory to copy upstream core license texts into")
    ap.add_argument("--system-dir", default="", help="Optional directory to install open-source fallback system data (C-BIOS)")
    ap.add_argument("--jobs", type=int, default=os.cpu_count() or 4)
    args = ap.parse_args()

    repo = Path(__file__).resolve().parent.parent
    lock = json.loads((repo / "cores" / "cores.lock.json").read_text(encoding="utf-8"))
    wanted = [c.strip() for c in args.cores.split(",") if c.strip()]
    out_dir = Path(args.out).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)

    cache_dir = Path(args.cache_dir).resolve() if args.cache_dir else (repo / ".cache" / "cores")
    work_dir = Path(args.work_dir).resolve() if args.work_dir else (repo / "build" / "cores-work")
    target = args.target.strip()
    is_wasm = target == "wasm32-unknown-emscripten"
    is_macos_x64 = target == "x86_64-apple-darwin"
    is_macos_arm64 = target == "aarch64-apple-darwin"
    is_msvc = target == "x86_64-pc-windows-msvc" or (not target and os.name == "nt")

    needed_deps: set[str] = set()
    for c in wanted:
        needed_deps.update(CORE_BUNDLED_DEPS.get(c, []))

    tarballs: dict[str, Path] = {}
    for entry in lock["cores"]:
        if entry["name"] in wanted:
            tarballs[entry["name"]] = fetch_verified(
                entry["urls"], entry["sha256"], cache_dir / entry["filename"]
            )
    for dep in lock.get("bundled_deps", []):
        if dep["name"] in needed_deps:
            tarballs[dep["name"]] = fetch_verified(
                dep["urls"], dep["sha256"], cache_dir / dep["filename"]
            )

    src_root = work_dir / "src"
    build_root = work_dir / f"cmake-{target or 'host'}"
    src_root.mkdir(parents=True, exist_ok=True)
    if build_root.exists():
        shutil.rmtree(build_root)
    build_root.mkdir(parents=True, exist_ok=True)

    licenses_dir = Path(args.licenses_dir).resolve() if args.licenses_dir else None
    if licenses_dir:
        licenses_dir.mkdir(parents=True, exist_ok=True)
    system_dir = Path(args.system_dir).resolve() if args.system_dir else None
    if system_dir:
        system_dir.mkdir(parents=True, exist_ok=True)

    core_dirs: dict[str, Path] = {}
    for entry in lock["cores"]:
        name = entry["name"]
        if name not in wanted:
            continue
        cdir = src_root / name
        strip_n = int(entry.get("strip_components", 1))
        extract_tar(tarballs[name], cdir, strip_components=strip_n)
        if entry.get("patch"):
            apply_patch_fuzz0(cdir, repo / entry["patch"])
        if name == "mgba":
            inih_dir = cdir / "src" / "third-party" / "inih"
            inih_tmp = src_root / "_libinih"
            extract_tar(tarballs["libinih"], inih_tmp, strip_components=1)
            inih_dir.mkdir(parents=True, exist_ok=True)
            for fname in ("ini.c", "ini.h", "LICENSE.txt"):
                src_f = inih_tmp / fname
                if src_f.is_file():
                    shutil.copy2(src_f, inih_dir / fname)
        elif name == "picodrive":
            extract_tar(tarballs["picodrive-libpicofe"], cdir / "platform" / "libpicofe", strip_components=1)
            extract_tar(tarballs["picodrive-emu2413"], cdir / "pico" / "sound" / "emu2413", strip_components=1)
            extract_tar(tarballs["picodrive-libchdr"], cdir / "pico" / "cd" / "libchdr", strip_components=1)
            extract_tar(tarballs["picodrive-dr_libs"], cdir / "platform" / "common" / "dr_libs", strip_components=1)
        elif name == "fake08":
            extract_tar(tarballs["z8lua"], cdir / "libs" / "z8lua", strip_components=1)
        elif name == "bluemsx" and system_dir is not None:
            install_bluemsx_cbios(cdir, system_dir)

        if licenses_dir:
            lic_root = repo / "cores" / "licenses"
            if name == "nestopia" and (cdir / "COPYING").is_file():
                shutil.copy2(cdir / "COPYING", licenses_dir / "nestopia-GPL-2.0.txt")
            elif name == "gambatte" and (cdir / "COPYING").is_file():
                shutil.copy2(cdir / "COPYING", licenses_dir / "gambatte-GPL-2.0.txt")
            elif name == "mgba":
                if (cdir / "LICENSE").is_file():
                    shutil.copy2(cdir / "LICENSE", licenses_dir / "mgba-MPL-2.0.txt")
                inih_lic = cdir / "src" / "third-party" / "inih" / "LICENSE.txt"
                if inih_lic.is_file():
                    shutil.copy2(inih_lic, licenses_dir / "libinih-BSD-3-Clause.txt")
            elif name == "bsnes_mercury_performance":
                for src_name, dst_name in (
                    ("bsnes-mercury-copyright", "bsnes-mercury-copyright.txt"),
                    ("GPL-3.0.txt", "GPL-3.0.txt"),
                    ("LGPL-2.1.txt", "LGPL-2.1.txt"),
                ):
                    lic_src = lic_root / src_name
                    if lic_src.is_file():
                        shutil.copy2(lic_src, licenses_dir / dst_name)
            elif name == "beetle_pce_fast":
                for src_name, dst_name in (
                    ("beetle-pce-fast-copyright", "beetle-pce-fast-copyright.txt"),
                    ("GPL-2.0.txt", "GPL-2.0.txt"),
                    ("GPL-3.0.txt", "GPL-3.0.txt"),
                    ("LGPL-2.1.txt", "LGPL-2.1.txt"),
                ):
                    lic_src = lic_root / src_name
                    if lic_src.is_file():
                        shutil.copy2(lic_src, licenses_dir / dst_name)
            elif name == "beetle_wswan":
                for src_name, dst_name in (
                    ("beetle-wswan-copyright", "beetle-wswan-copyright.txt"),
                    ("GPL-2.0.txt", "GPL-2.0.txt"),
                    ("GPL-3.0.txt", "GPL-3.0.txt"),
                    ("LGPL-2.1.txt", "LGPL-2.1.txt"),
                ):
                    lic_src = lic_root / src_name
                    if lic_src.is_file():
                        shutil.copy2(lic_src, licenses_dir / dst_name)
            elif name == "genesis_plus_gx" and (cdir / "LICENSE.txt").is_file():
                shutil.copy2(cdir / "LICENSE.txt", licenses_dir / "genesis_plus_gx-LICENSE.txt")
            elif name == "picodrive" and (cdir / "COPYING").is_file():
                shutil.copy2(cdir / "COPYING", licenses_dir / "picodrive-COPYING.txt")
            elif name == "stella2014" and (cdir / "stella" / "license.txt").is_file():
                shutil.copy2(cdir / "stella" / "license.txt", licenses_dir / "stella2014-GPL-2.0.txt")
            elif name == "mednafen_ngp" and (cdir / "COPYING").is_file():
                shutil.copy2(cdir / "COPYING", licenses_dir / "mednafen_ngp-GPL-2.0.txt")
            elif name == "handy" and (cdir / "lynx" / "license.txt").is_file():
                shutil.copy2(cdir / "lynx" / "license.txt", licenses_dir / "handy-ZLIB.txt")
            elif name == "mednafen_vb" and (cdir / "COPYING").is_file():
                shutil.copy2(cdir / "COPYING", licenses_dir / "mednafen_vb-GPL-2.0.txt")
            elif name == "gw" and (cdir / "LICENSE").is_file():
                shutil.copy2(cdir / "LICENSE", licenses_dir / "gw-ZLIB.txt")
            elif name == "bluemsx":
                if (cdir / "license.txt").is_file():
                    shutil.copy2(cdir / "license.txt", licenses_dir / "bluemsx-LICENSE.txt")
                cbios_lic = cdir / "system" / "bluemsx" / "Machines" / "MSX - C-BIOS" / "cbios.txt"
                if cbios_lic.is_file():
                    shutil.copy2(cbios_lic, licenses_dir / "cbios-BSD-2-Clause.txt")
                gpl2 = lic_root / "GPL-2.0.txt"
                if gpl2.is_file():
                    shutil.copy2(gpl2, licenses_dir / "GPL-2.0.txt")
            elif name == "fake08" and (cdir / "LICENSE.MD").is_file():
                shutil.copy2(cdir / "LICENSE.MD", licenses_dir / "fake08-MIT.txt")
        core_dirs[name] = cdir

    cmake_prefix = []
    if is_wasm:
        emcmake = shutil.which("emcmake")
        if not emcmake:
            emsdk = os.environ.get("EMSDK", "")
            cand = Path(emsdk) / "upstream" / "emscripten" / "emcmake"
            emcmake = str(cand) if cand.is_file() else ""
        if not emcmake:
            raise RuntimeError("emcmake not found; activate Emscripten SDK before building WASM cores")
        cmake_prefix = [emcmake]

    common_cmake_flags = [
        "-DCMAKE_BUILD_TYPE=Release",
        f"-DGIZLET_INCLUDE_DIR={repo / 'include'}",
    ]
    if is_macos_x64:
        common_cmake_flags += ["-DCMAKE_OSX_ARCHITECTURES=x86_64", "-DCMAKE_OSX_DEPLOYMENT_TARGET=11.0"]
    elif is_macos_arm64:
        common_cmake_flags += ["-DCMAKE_OSX_ARCHITECTURES=arm64", "-DCMAKE_OSX_DEPLOYMENT_TARGET=11.0"]
    if is_msvc:
        common_cmake_flags += ["-A", "x64"]

    cmake_specs = [
        ("nestopia", "NESTOPIA_SRC_DIR", "nestopia_libretro"),
        ("gambatte", "GAMBATTE_SRC_DIR", "gambatte_libretro"),
        ("bsnes_mercury_performance", "BSNES_SRC_DIR", "bsnes_mercury_performance_libretro"),
        ("beetle_pce_fast", "PCE_SRC_DIR", "mednafen_pce_fast_libretro"),
        ("beetle_wswan", "WSWAN_SRC_DIR", "mednafen_wswan_libretro"),
        ("genesis_plus_gx", "GPGX_SRC_DIR", "genesis_plus_gx_libretro"),
        ("picodrive", "PICODRIVE_SRC_DIR", "picodrive_libretro"),
        ("stella2014", "STELLA2014_SRC_DIR", "stella2014_libretro"),
        ("mednafen_ngp", "NGP_SRC_DIR", "mednafen_ngp_libretro"),
        ("handy", "HANDY_SRC_DIR", "handy_libretro"),
        ("mednafen_vb", "VB_SRC_DIR", "mednafen_vb_libretro"),
        ("gw", "GW_SRC_DIR", "gw_libretro"),
        ("bluemsx", "BLUEMSX_SRC_DIR", "bluemsx_libretro"),
        ("fake08", "FAKE08_SRC_DIR", "fake08_libretro"),
    ]
    selected_cmake = [spec for spec in cmake_specs if spec[0] in wanted]
    if selected_cmake:
        cm_build = build_root / "rag-cores"
        cfg = cmake_prefix + [
            "cmake",
            "-S", str(repo / "cores"),
            "-B", str(cm_build),
            f"-DRAG_CORE_STATIC={'ON' if is_wasm else 'OFF'}",
        ] + common_cmake_flags
        for name, cmake_var, _stem in selected_cmake:
            if name in core_dirs:
                cfg.append(f"-D{cmake_var}={core_dirs[name]}")
        run_cmd(cfg)
        for _name, _cmake_var, stem in selected_cmake:
            bld = ["cmake", "--build", str(cm_build), "--target", stem, "--parallel", str(args.jobs)]
            if is_msvc:
                bld += ["--config", "Release"]
            run_cmd(bld)
            art = find_built_artifact(cm_build, stem, is_wasm)
            dest_name = f"lib{stem}.a" if is_wasm else art.name
            shutil.copy2(art, out_dir / dest_name)
            print(f"[cores] Built {out_dir / dest_name}", flush=True)

    # Build mGBA via mGBA's own CMakeLists.txt
    if "mgba" in core_dirs:
        mgba_build = build_root / "mgba"
        cfg = cmake_prefix + [
            "cmake",
            "-S", str(core_dirs["mgba"]),
            "-B", str(mgba_build),
            "-DCMAKE_POLICY_VERSION_MINIMUM=3.5",
            "-DBUILD_LIBRETRO=ON",
            "-DSKIP_LIBRARY=ON",
            f"-DLIBRETRO_STATIC={'ON' if is_wasm else 'OFF'}",
            "-DBUILD_QT=OFF", "-DBUILD_SDL=OFF", "-DBUILD_PERF=OFF", "-DBUILD_PYTHON=OFF",
            "-DBUILD_TEST=OFF", "-DBUILD_SUITE=OFF", "-DBUILD_CINEMA=OFF", "-DBUILD_ROM_TEST=OFF",
            "-DBUILD_OPENEMU=OFF", "-DBUILD_GL=OFF", "-DBUILD_GLES2=OFF", "-DBUILD_GLES3=OFF",
            "-DUSE_ZLIB=OFF", "-DUSE_LIBZIP=OFF", "-DUSE_PNG=OFF", "-DUSE_SQLITE3=OFF",
            "-DUSE_ELF=OFF", "-DUSE_FFMPEG=OFF", "-DUSE_DISCORD_RPC=OFF",
            "-DUSE_LUA=OFF", "-DUSE_LZMA=OFF", "-DUSE_MINIZIP=OFF", "-DUSE_EPOXY=OFF",
            "-DENABLE_SCRIPTING=OFF", "-DUSE_GDB_STUB=OFF", "-DUSE_DEBUGGERS=OFF",
            "-DM_CORE_GB=OFF", "-DM_CORE_GBA=ON", "-DBUILD_LTO=OFF",
        ] + common_cmake_flags
        if is_msvc:
            cfg.append("-DCMAKE_WINDOWS_EXPORT_ALL_SYMBOLS=ON")
        if is_wasm:
            # Disable POSIX anonymous mmap()/munmap() on Emscripten so mGBA's VFileMemChunk
            # savestates and RAM buffers use standard calloc()/free() inside WASM linear memory.
            cfg += ["-DCMAKE_C_EXTENSIONS=ON", "-DCMAKE_C_FLAGS=-D_GNU_SOURCE -DDISABLE_ANON_MMAP"]
        run_cmd(cfg)
        bld = ["cmake", "--build", str(mgba_build), "--target", "mgba_libretro", "--parallel", str(args.jobs)]
        if is_msvc:
            bld += ["--config", "Release"]
        run_cmd(bld)
        art = find_built_artifact(mgba_build, "mgba_libretro", is_wasm)
        dest_name = "libmgba_libretro.a" if is_wasm else art.name
        shutil.copy2(art, out_dir / dest_name)
        print(f"[cores] Built {out_dir / dest_name}", flush=True)


if __name__ == "__main__":
    main()
