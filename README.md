# RAG · Retro Again (`io.gizlet.runtime-rag`)

Cross-platform native retro game runtime for **Gizlet OS (ARM64)**, **macOS**, **Windows**, and **WASM Web** (`gizlet.io/play/`), built on Rust + `raylib` + `rayui` + `gizlet-device-input`.

Coexists independently alongside `io.gizlet.runtime-retroarch` while sharing `/save/saves/*.srm` battery-save compatibility and standard libretro `.cht` cheat files.

## Built-in Cores (with PPU Layer Separation `include/gizlet_layers.h`)

| System | Core | Extensions | License |
| --- | --- | --- | --- |
| NES / FC | `nestopia` | `.nes`, `.fds`, `.unf`, `.unif` | GPL-2.0-or-later |
| GB / GBC | `gambatte` | `.gb`, `.gbc` | GPL-2.0-or-later |
| GBA | `mgba` | `.gba` | MPL-2.0 |
| SNES / SFC | `bsnes_mercury_performance` | `.sfc`, `.smc` | GPL-3.0-or-later |
| PCE / TG-16 | `beetle_pce_fast` | `.pce` | GPL-2.0-or-later |
| WS / WSC | `beetle_wswan` | `.ws`, `.wsc` | GPL-2.0-or-later |

*(ZIP archives containing any supported ROM are extracted transparently.)*

## Features

- **Visual Rewind Timeline**: XOR + LZ4 ring buffer hard-capped at 32 MiB (0.5 s interval, 120×90 RGB565 filmstrip thumbnails); open it from the `L2` menu, scrub left/right and press `A` to resume live.
- **Instant Highlight Replay & Takeover**: 30 s input-stream ring (~7.2 KiB/min) with 0.5× / 1× instant replay, mid-replay `A`-button live takeover, `.rgr` export, and PNG screenshot export.
- **Pitch-Preserving Bullet Time & Fast Forward**: Real-time WSOLA time-stretching (`0.25×` / `0.35×` / `0.5×`) without pitch drop, plus `2×` / `3×` / `4×` Fast Forward.
- **1-Frame Run-Ahead**: Optional zero-lag input pipeline, toggled per game in the overlay (on by default for NES and GB/GBC on desktop and web, off by default on Gizlet OS).
- **Per-System L1 Display Presets**: Sharp Pixel, Light CRT, GB Micro-Relief Optical Glass (live DMG Green / Pocket Olive / GB Light Cyan / Classic Gray palette swap + 1 px substrate shadow + LCD ghosting), and GBA LCD Color Correction + frame blend.
- **L2 HD-2D Layered Diorama Theater**: Hardware PPU layer separation (`RETRO_ENVIRONMENT_GIZLET_SET_LAYER_CALLBACK = 0x475A0001u`) with Static & Dynamic input-damped parallax, cast shadows, far-background DOF, flat locked HUD, and automatic 2D fallback on Mode 2–5 affine/bitmap frames (≤ 8 draw calls, GLES 3.0 / WebGL 2.0 `mediump`).
- **Native `rayui` Overlay**: Modern translucent pause menu (`GIZLET_LANG` zh-CN/en), auto-resume (`auto.state`), 4 screenshot save slots, live palette/shader controls, cheat toggles, and Gizlet OS `Fn` / `/run/gizlet/{app,power}.sock` integration.

## Usage

### In a Gizlet OS app (`runner`)

An app ships the ROM and names this runtime as its runner; Gizlet OS installs the runtime and starts it:

```toml
[[packages]]
target = "aarch64-unknown-linux-gnu"
tier = "lite"
runner = "github.com/gizlet/runtime-rag"
entry = "rom/game.nes"
args = ["--core", "nestopia"]   # optional: inferred from the extension
```

The runtime's entry is `bin/launch`:

```sh
bin/launch run --dir=<dir> --entry=<relpath> --save=<save_dir> [-- [--core nestopia|gambatte|mgba|bsnes_mercury_performance|beetle_pce_fast|beetle_wswan] [rag args...]]
```

Without `--core`, `.nes`/`.fds`/`.unf`/`.unif` select nestopia, `.gb`/`.gbc` gambatte, `.gba` mgba, `.sfc`/`.smc` bsnes_mercury_performance, `.pce` beetle_pce_fast and `.ws`/`.wsc` beetle_wswan; for a `.zip`, `rag` picks the core itself. Other args after `--` go to `rag run` (for example `--mode hd2d-dynamic`). The launcher runs `rag` in a container with the content read-only at `/run/content` and the save directory at `/save`; system libraries and raylib come from Runtime 1, and `/run/pipewire` is bound read-only when present with `PIPEWIRE_*`/`SPA_PLUGIN_DIR` pointing into Runtime 1. Field rules for runner-based apps: [runtimes.md](https://github.com/gizlet/skill/blob/main/skills/gizlet-dev/references/runtimes.md).

`runtime.sqfs` contains `bin/launch`, `usr/bin/rag`, the six patched cores in `usr/lib/aarch64-linux-gnu/libretro/` with their `.info` files in `usr/share/libretro/info/`, and license files under `usr/share/doc/`. It ships no system libraries.

Invariants for contributors (container, Runtime 1 sharing, budgets, build): [AGENTS.md](AGENTS.md).

### Desktop (macOS / Windows)

```sh
# Build patched libretro cores + native rag binary
python3 cores/build_cores.py --out build/cores
cargo build --release

# Launch any ROM (or .zip)
./target/release/rag run --cores-dir build/cores path/to/game.nes
./target/release/rag run --cores-dir build/cores --mode hd2d-dynamic path/to/game.gba
./target/release/rag run --cores-dir build/cores --mode gb-micro-relief --gb-palette dmg-green path/to/game.gb
```

### Building the Gizlet OS package (ARM64 Schema 3 Runtime)

A new launch starts in `sharp-pixel` with PPU layers and CRT/LCD effects off, even when an older save selected another mode. Pocket Museum passes `--mode=hd2d-dynamic` after the runner's `--` separator to start with dynamic HD-2D. Games can still fall back to 2D on unsupported frames.

On Gizlet OS, `--mode` and in-game display changes last for the current session. Resuming a running game keeps its current mode. Both launch paths share progress and other settings, and leave the saved display preference intact. Desktop and web continue to use the saved mode.

```sh
./scripts/dev.sh build    # ARM64 rag + cores + bin/launch + runtime.sqfs (Bazel)
./scripts/dev.sh test     # Cargo tests + C launcher tests + ARM64 build + QEMU Cortex-A35 120-frame smoke
./scripts/dev.sh package  # dist/io.gizlet.runtime-rag-<ver>-aarch64-unknown-linux-gnu-lite.gzl + NOTICE + -source.tar
```

### WASM Web Templates

```sh
./scripts/ci-web.sh       # Builds rag-{nes,gb,gba}-web-<ver>.tar.gz + Playwright WebGL2 verification
./scripts/pack-web-rom.sh dist/web-releases/rag-nes-web-0.1.0.tar.gz game.nes dist/my-nes-game --title "My NES Game"
```
