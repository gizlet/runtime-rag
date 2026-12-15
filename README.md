# RAG · Retro Again (`io.gizlet.runtime-rag`)

Cross-platform native retro game runtime for **Gizlet OS (ARM64)**, **macOS**, **Windows**, and **WASM Web** (`gizlet.io/play/`), built on Rust + `raylib` + `rayui` + `gizlet-device-input`.

Supports **NES (`nestopia`)**, **GB/GBC (`gambatte`)**, and **GBA (`mgba`)** with:
- Visual Rewind Timeline (XOR + LZ4 32 MiB ring buffer with 120×90 thumbnails)
- Instant Highlight Replay & Takeover (30s input-stream ring + PNG/replay export)
- Pitch-preserving Bullet Time (WSOLA 0.5× / 0.35× / 0.25×) and Fast Forward (2×–4×)
- Native `rayui` L2 overlay menu, auto-resume, 4 screenshot save slots, `/save/saves/*.srm` compatibility, 1-frame Run-Ahead, cheats, and live palette swap
- Per-system L1 display presets (Sharp Pixel, Light CRT, GB Micro-Relief Optical Glass, GBA LCD Color Correction)
- L2 PPU-layered HD-2D Diorama Theater (`include/gizlet_layers.h`) across all three cores
