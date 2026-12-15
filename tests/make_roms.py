"""Writes tiny synthetic ROMs for smoke tests across all 3 shipped RAG cores (NES, GB, GBC, GBA).

Each ROM sets up the CPU and enters an endless loop; zero third-party code, logos, or copyrighted assets.

Usage: make_roms.py OUTPUT_DIR
"""

from pathlib import Path
import sys


def nes() -> bytes:
    prg = bytearray(0x4000)
    prg[0:5] = bytes([0x78, 0xD8, 0x4C, 0x02, 0xC0])  # sei; cld; jmp $C002
    prg[0x3FFA:0x4000] = bytes([0x00, 0xC0] * 3)
    return b"NES\x1a" + bytes([1, 1, 0, 0]) + bytes(8) + bytes(prg) + bytes(0x2000)


def gb(cgb: bool = False) -> bytes:
    rom = bytearray(0x8000)
    rom[0x100:0x104] = bytes([0x00, 0xC3, 0x50, 0x01])  # nop; jp $0150
    rom[0x134:0x143] = (b"GIZLET GBC" if cgb else b"GIZLET GB").ljust(15, b"\0")
    rom[0x143] = 0x80 if cgb else 0x00
    rom[0x150:0x153] = bytes([0xF3, 0x18, 0xFE])  # di; jr -2
    check = 0
    for byte in rom[0x134:0x14D]:
        check = (check - byte - 1) & 0xFF
    rom[0x14D] = check
    return bytes(rom)


def gba() -> bytes:
    rom = bytearray(0x400)
    rom[0:4] = (0xEA00002E).to_bytes(4, "little")  # b 0xC0
    rom[0xA0:0xAC] = b"GIZLETTEST\0\0"
    rom[0xB2] = 0x96
    rom[0xBD] = (-(sum(rom[0xA0:0xBD]) + 0x19)) & 0xFF
    rom[0xC0:0xC4] = (0xEAFFFFFE).to_bytes(4, "little")  # b .
    return bytes(rom)


def main() -> None:
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    for name, data in {
        "test.nes": nes(),
        "test.gb": gb(False),
        "test.gbc": gb(True),
        "test.gba": gba(),
    }.items():
        (out / name).write_bytes(data)


if __name__ == "__main__":
    main()
