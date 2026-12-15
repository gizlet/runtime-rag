#!/usr/bin/env python3
"""Collects SHA-256 verified upstream core tarballs, Debian glibc sources, and repository files into *-source.tar.

Usage: sources.py CORES_LOCK SOURCES_LOCK VERSION OUTPUT_TAR
"""

from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import shutil
import sys
import tarfile
import time
from urllib.request import Request, urlopen

SNAPSHOT_URL = "https://snapshot.debian.org/archive/debian/{snapshot}/{path}"
EXCLUDE_TOP = {".git", ".cache", "dist", "target", "build", "__pycache__", "node_modules"}


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while True:
            chunk = f.read(1 << 20)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def fetch_verified(urls: list[str], checksum: str, dest: Path) -> Path:
    dest.parent.mkdir(parents=True, exist_ok=True)
    if dest.is_file() and sha256_file(dest) == checksum:
        return dest
    tmp = dest.with_suffix(dest.suffix + ".part")
    last_err = None
    for url in urls:
        for attempt in range(3):
            try:
                req = Request(url, headers={"User-Agent": "gizlet-runtime-rag-sources/0.1"})
                with urlopen(req, timeout=180) as response, tmp.open("wb") as stream:
                    shutil.copyfileobj(response, stream)
                if sha256_file(tmp) != checksum:
                    tmp.unlink(missing_ok=True)
                    raise ValueError(f"Checksum mismatch for {dest.name}")
                tmp.replace(dest)
                return dest
            except Exception as exc:
                tmp.unlink(missing_ok=True)
                last_err = exc
                if attempt < 2:
                    time.sleep(2 * (attempt + 1))
    raise RuntimeError(f"Failed fetching {dest.name}: {last_err}")


def should_include_repo_file(rel: Path) -> bool:
    parts = rel.parts
    if not parts:
        return False
    if parts[0] in EXCLUDE_TOP or parts[0].startswith("bazel-"):
        return False
    if any(p in ("__pycache__", "node_modules") for p in parts):
        return False
    if rel.suffix in (".gzl", ".sqfs", ".wasm", ".o", ".a", ".so", ".dylib", ".dll"):
        return False
    return True


def main() -> None:
    if len(sys.argv) != 5:
        sys.exit(f"usage: {sys.argv[0]} CORES_LOCK SOURCES_LOCK VERSION OUTPUT_TAR")

    cores_lock_path = Path(sys.argv[1])
    sources_lock_path = Path(sys.argv[2])
    version = sys.argv[3]
    output_tar = Path(sys.argv[4])
    project = Path(__file__).resolve().parent.parent
    cache_dir = project / ".cache" / "sources"

    cores_lock = json.loads(cores_lock_path.read_text(encoding="utf-8"))
    sources_lock = json.loads(sources_lock_path.read_text(encoding="utf-8"))
    snapshot = sources_lock["snapshot"]

    tasks: list[tuple[list[str], str, Path]] = []
    manifest_lines: list[str] = []

    for entry in cores_lock.get("cores", []) + cores_lock.get("bundled_deps", []):
        manifest_lines.append(f"{entry['name']}={entry['version']} ({entry['license']})\n")
        tasks.append((entry["urls"], entry["sha256"], cache_dir / entry["filename"]))

    for src in sources_lock.get("debian_sources", []):
        manifest_lines.append(f"{src['name']}={src['version']} (debian:{snapshot})\n")
        for f in src["files"]:
            url = SNAPSHOT_URL.format(snapshot=snapshot, path=f["path"])
            tasks.append(([url], f["sha256"], cache_dir / f["filename"]))

    with ThreadPoolExecutor(max_workers=4) as pool:
        fetched = [pool.submit(fetch_verified, urls, sha, dest) for urls, sha, dest in tasks]
        downloaded_paths = sorted(t.result() for t in fetched)

    sources_list_path = cache_dir / "sources.list"
    sources_list_path.write_text("".join(sorted(manifest_lines)), encoding="utf-8")

    output_tar.parent.mkdir(parents=True, exist_ok=True)
    with tarfile.open(output_tar, "w", format=tarfile.PAX_FORMAT) as archive:
        archive.add(sources_list_path, arcname="sources.list")
        for path in downloaded_paths:
            archive.add(path, arcname=f"sources/{path.name}")
        for path in sorted(project.rglob("*")):
            if path.is_symlink() or not path.is_file():
                continue
            rel = path.relative_to(project)
            if should_include_repo_file(rel):
                archive.add(path, arcname=f"runtime-rag/{rel.as_posix()}")

    print(f"Wrote corresponding source ({version}) -> {output_tar} ({output_tar.stat().st_size / 1e6:.1f} MB)")


if __name__ == "__main__":
    main()
