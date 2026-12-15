# RAG · Retro Again (`io.gizlet.runtime-rag`) Contract

This repository implements the Gizlet Schema 3 `kind = "runtime"` retro game runtime across four targets: Gizlet OS (ARM64), macOS (arm64/x64), Windows (x64), and WASM (`wasm32-unknown-emscripten`).

## Invariants
1. **Independent runtime**: Coexists alongside `io.gizlet.runtime-retroarch` without modifying it. Keeps `/save/saves/*.srm` battery save compatibility and core inference (`.nes/.fds/.unf/.unif` -> `nestopia`, `.gb/.gbc` -> `gambatte`, `.gba` -> `mgba`).
2. **Debian snapshot alignment & Runtime 1 reuse**: Gizlet OS build aligns to Debian `forky` arm64 snapshot `20261208T000000Z` and dynamically links Runtime 1's `libraylib.so.600` (`@gizlet_os//runtime:raylib`), glibc, Mesa, ALSA, FreeType, PNG, zlib, and udev. NEVER bundle duplicate system libraries inside `runtime.sqfs`.
3. **Unified Runner CLI & container isolation**:
   `bin/launch run --dir=<rom_dir> --entry=<rom_relpath> --save=<save_dir> [-- [--core nestopia|gambatte|mgba] [rag args...]]`
   Mounts Runtime 1, `/run/content` (ro), `/save` (rw), `/dev/{dri,input,snd}`, `/run/udev`, and `/run/gizlet/{app,power}.sock`; forwards `GIZLET_APP_ID`, `GIZLET_LANG`, `GIZLET_SWAP_AB`, `GIZLET_INPUT_CONFIG`, and `GIZLET_FONT_DIR`.
4. **PPU layer extension (`include/gizlet_layers.h`)**: Optional libretro environment extension `RETRO_ENVIRONMENT_GIZLET_SET_LAYER_CALLBACK (0x475A0001u)`. Zero overhead when disabled; automatic 2D fallback when `fallback_2d_hint = 1`.
5. **Performance & memory budgets (RK3326 + Mali-G31)**: Rewind ring hard-capped at 32 MiB; HD-2D GLES3/WebGL2 shaders use `precision mediump float;` and ≤ 8 draw calls per frame; `RL_DEFAULT_BATCH_BUFFERS=24`.
6. **Compliance**: Ship `*-NOTICE.md` and `*-source.tar` (containing `rag`, all modified core sources & patches, and Debian corresponding sources) with every release; preserve `/usr/share/doc/*/copyright` inside `runtime.sqfs`.
