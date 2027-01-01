#!/usr/bin/env python3
"""Writes NOTICE.md for io.gizlet.runtime-rag from cores/cores.lock.json, runtime/sources.lock.json,
and optional runtime/cheats.lock.json.

Usage: notice.py CORES_LOCK SOURCES_LOCK DOC_DIR VERSION OUTPUT_MD [CHEATS_LOCK]
"""

import json
from pathlib import Path
import sys


def main() -> None:
    if len(sys.argv) not in (6, 7):
        sys.exit(f"usage: {sys.argv[0]} CORES_LOCK SOURCES_LOCK DOC_DIR VERSION OUTPUT_MD [CHEATS_LOCK]")

    cores_lock_path, sources_lock_path, doc_dir, version, output = (
        Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3]), sys.argv[4], Path(sys.argv[5])
    )
    cheats_lock = (
        json.loads(Path(sys.argv[6]).read_text(encoding="utf-8"))
        if len(sys.argv) == 7
        else None
    )
    cores_lock = json.loads(cores_lock_path.read_text(encoding="utf-8"))
    sources_lock = json.loads(sources_lock_path.read_text(encoding="utf-8"))
    snapshot = sources_lock["snapshot"]
    release = f"https://github.com/gizlet/runtime-rag/releases/tag/v{version}"

    installed_docs = sorted(p.name for p in doc_dir.iterdir() if p.is_dir()) if doc_dir.is_dir() else []
    lines = [
        f"# RAG · Retro Again Runtime {version} for Gizlet OS: notices",
        "",
        "This Schema 3 `kind = \"runtime\"` package contains the native Rust `rag` frontend",
        "(MIT License), the static ARM64 `bin/launch` container runner (MIT License), six",
        "libretro cores patched with Gizlet's PPU layer separation extension",
        "(`include/gizlet_layers.h`): `nestopia` (NES/FC), `gambatte` (GB/GBC), `mgba` (GBA),",
        "`snes9x2010` (SNES/SFC), `beetle_pce_fast` (PCE/TG-16/PCE-CD), and",
        "`beetle_wswan` (WS/WSC); plus nine standard 2D libretro cores: `genesis_plus_gx`",
        "(MD/Genesis/SMS/GG/Sega CD), `picodrive` (Sega 32X/MD), `stella2014` (Atari 2600),",
        "`mednafen_ngp` (Neo Geo Pocket/Color), `handy` (Atari Lynx), `mednafen_vb`",
        "(Virtual Boy), `gw` (Game & Watch), `bluemsx` (MSX/MSX2), and `fake08` (PICO-8).",
        "",
        "It reuses Gizlet OS Runtime 1 (`libc6`, `libraylib.so.600`, Mesa, ALSA, `libudev1`,",
        "`libstdc++6`, `libgcc-s1`, `zlib1g`, `libzstd1`, `libfreetype6`, `libpng16-16t64`) and",
        "contains no games, proprietary BIOS/firmware files, or copyrighted game artwork.",
        "For `bluemsx`, only the open-source clean-room C-BIOS replacement (BSD-2-Clause) is",
        "bundled as a fallback when no user-provided MSX BIOS is present.",
        "",
        "Each core keeps its upstream license: GPL-2.0-or-later for `nestopia`, `gambatte`,",
        "`beetle_pce_fast`, `beetle_wswan`, `stella2014`, `mednafen_ngp`, `mednafen_vb`, and",
        "`bluemsx`; MPL-2.0 for `mgba`; Zlib for `handy` and `gw`; MIT for `fake08` (and",
        "bundled `z8lua`); non-commercial licenses for `snes9x2010`, `genesis_plus_gx`, and",
        "`picodrive`; BSD-3-Clause for `libinih` and `libchdr`; and BSD-2-Clause for C-BIOS.",
        "Bundled core components also include Xiph.Org Tremor (BSD-3-Clause) and `Blip_Buffer`",
        "(LGPL-2.1+), and the NEC V30MZ CPU core in `beetle_wswan` credited to Bryan McPhail",
        "(`permissive-v30mz`). The full copyright and license texts are preserved inside",
        "`runtime.sqfs` under `/usr/share/doc/<name>/copyright`, with complete GPL/LGPL texts",
        "under `/usr/share/common-licenses/{GPL-2,GPL-3,LGPL-2.1}`.",
        "",
        "## Corresponding source",
        "",
        f"The complete corresponding source is attached to {release} as",
        f"`io.gizlet.runtime-rag-{version}-source.tar`: every upstream core archive and submodule",
        f"listed below, Debian `forky` (`{snapshot}`) `glibc` source for static `bin/launch`, all",
        "patches (`cores/patches/*.patch`), the Rust frontend sources, the C runner sources,",
        "and all Bazel/Debian lockfiles.",
        "",
        "## Shipped cores and third-party components",
        "",
        "| Component | Version | License | SHA-256 |",
        "| --- | --- | --- | --- |",
    ]
    for entry in cores_lock.get("cores", []) + cores_lock.get("bundled_deps", []):
        lines.append(
            f"| {entry['name']} | {entry['version']} | {entry['license']} | `{entry['sha256']}` |"
        )
    for src in sources_lock.get("debian_sources", []):
        lines.append(
            f"| {src['name']} (Debian forky) | {src['version']} | LGPL-2.1-or-later | see `sources.lock.json` |"
        )
    if cheats_lock is not None:
        lines.append(
            f"| {cheats_lock['name']} (bundled offline cheat database, `/usr/share/rag/cheats.ragdb`) "
            f"| {cheats_lock['version']} | {cheats_lock['license']} | `{cheats_lock['sha256']}` |"
        )
    lines += [
        "| C-BIOS (bundled open-source MSX fallback in blueMSX) | 0.23 | BSD-2-Clause | `/usr/share/doc/cbios/copyright` |",
        "| gizlet/rayui (embedded UI library) | v0.6.0 | MIT | `licenses/rayui-MIT.txt` |",
        "| gizlet/device-input (embedded input library) | v2.1.0 | MIT | `licenses/gizlet-device-input-MIT.txt` |",
        "| Inter font (embedded via rayui) | bundled | OFL-1.1 | `licenses/Inter-OFL.txt` |",
        "| Space Grotesk font (embedded via rayui) | bundled | OFL-1.1 | `licenses/SpaceGrotesk-OFL.txt` |",
        "| DroidSansFallback font (embedded via rayui) | bundled | Apache-2.0 | `licenses/DroidSansFallback-LICENSE.txt` |",
    ]

    if installed_docs:
        lines += [
            "",
            "## License texts inside `runtime.sqfs`",
            "",
            *[f"- `/usr/share/doc/{name}/copyright`" for name in installed_docs],
        ]

    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text("\n".join(lines) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
