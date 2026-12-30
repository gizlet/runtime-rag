"""Writes tiny synthetic ROMs for smoke tests across all 15 shipped RAG cores
(NES, GB, GBC, GBA, SNES, PCE, PCE-CD, WS, WSC, MD, 32X, Atari 2600, NGP,
Atari Lynx, Virtual Boy, Game & Watch, MSX, PICO-8 .p8 & .p8.png).

Each ROM sets up the CPU and enters an endless loop (or draws a solid color);
zero third-party code, logos, copyrighted BIOSes, or copyrighted assets.

Usage: make_roms.py OUTPUT_DIR
"""

import bz2
import io
from pathlib import Path
import struct
import sys
import tarfile
import zlib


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


def snes() -> bytes:
    # 128 KiB LoROM (minimum valid SNES header size exponent 0x07) with header at $7FC0.
    rom = bytearray(0x20000)
    rom[0:3] = bytes([0x78, 0x80, 0xFE])  # sei; bra -2
    rom[0x7FC0:0x7FD5] = b"GIZLET TEST".ljust(21)
    rom[0x7FD5] = 0x20  # LoROM, slow
    rom[0x7FD7] = 0x07  # 128 KiB (1 KiB << 7)
    check = (sum(rom) + 0x1FE) & 0xFFFF
    rom[0x7FDC:0x7FDE] = (check ^ 0xFFFF).to_bytes(2, "little")
    rom[0x7FDE:0x7FE0] = check.to_bytes(2, "little")
    rom[0x7FFC:0x7FFE] = (0x8000).to_bytes(2, "little")
    return bytes(rom)


def pce() -> bytes:
    # 32 KiB HuCard: bank 0 mapped at $E000 with reset vectors at its end.
    rom = bytearray(0x8000)
    rom[0:4] = bytes([0x78, 0xD4, 0x80, 0xFE])  # sei; csh; bra -2
    rom[0x1FF6:0x2000] = bytes([0x00, 0xE0] * 5)
    return bytes(rom)


def pce_synthetic_bios() -> bytes:
    # 256 KiB synthetic PCE-CD BIOS stub for smoke testing syscard3.pce loading (zero copyrighted bytes).
    rom = bytearray(0x40000)
    rom[0:4] = bytes([0x78, 0xD4, 0x80, 0xFE])  # sei; csh; bra -2
    rom[0x1FF6:0x2000] = bytes([0x00, 0xE0] * 5)
    return bytes(rom)


def pce_cd_track() -> bytes:
    # 16 raw MODE1/2352 sectors (zeroed) for minimal synthetic .cue/.bin smoke test.
    return bytes(16 * 2352)


def wswan(color: bool = False) -> bytes:
    # 128 KiB WonderSwan ROM: reset at FFFF:0000 (file offset 0x1FFF0), 16-byte footer.
    rom = bytearray(0x20000)
    rom[0x1FFF0:0x1FFF3] = bytes([0xFA, 0xEB, 0xFE])  # cli; jmp -2
    rom[0x1FFF6] = 0x01  # publisher
    rom[0x1FFF7] = 0x01 if color else 0x00  # 0x01 = WSC, 0x00 = mono WS
    rom[0x1FFF8] = 0x01  # game id
    rom[0x1FFFA] = 0x00  # 1 Mbit (128 KiB)
    checksum = sum(rom[:-2]) & 0xFFFF
    rom[-2:] = checksum.to_bytes(2, "little")
    return bytes(rom)


def md() -> bytes:
    # 64 KiB Mega Drive ROM: 68000 vectors at $0000, header at $0100, bra.s -2 at $0200.
    rom = bytearray(0x10000)
    rom[0:4] = (0x00FFFE00).to_bytes(4, "big")  # Initial SP
    rom[4:8] = (0x00000200).to_bytes(4, "big")  # Initial PC
    rom[0x100:0x110] = b"SEGA MEGA DRIVE "
    rom[0x120:0x150] = b"GIZLET MD SMOKE TEST".ljust(48)
    rom[0x150:0x180] = b"GIZLET MD SMOKE TEST".ljust(48)
    rom[0x1A0:0x1A4] = (0x00000000).to_bytes(4, "big")
    rom[0x1A4:0x1A8] = (0x0000FFFF).to_bytes(4, "big")
    rom[0x1F0:0x1F3] = b"JUE"
    rom[0x200:0x202] = bytes([0x60, 0xFE])  # bra.s -2
    return bytes(rom)


def sega32x() -> bytes:
    # 64 KiB Sega 32X ROM: 68000 vector table + 32X header + bra.s -2 loop.
    rom = bytearray(md())
    rom[0x100:0x110] = b"SEGA 32X        "
    rom[0x3C0:0x3C4] = b"MARS"
    return bytes(rom)


def atari2600() -> bytes:
    # 4 KiB Atari 2600 ROM: 6502 sei; cld; jmp $F002 with reset vector at $FFFC.
    rom = bytearray(0x1000)
    rom[0:5] = bytes([0x78, 0xD8, 0x4C, 0x02, 0xF0])
    rom[0x0FFA:0x1000] = bytes([0x00, 0xF0] * 3)
    return bytes(rom)


def ngp() -> bytes:
    # 512 KiB Neo Geo Pocket ROM: entry at $00200028, TLCS-900h `jr -2` (0x68 0xFE).
    rom = bytearray(0x80000)
    rom[0x1C:0x20] = (0x00200028).to_bytes(4, "little")  # Entry PC
    rom[0x23] = 0x10  # Color-compatible flag
    rom[0x24:0x30] = b"GIZLET NGP  "
    rom[0x28:0x2A] = bytes([0x68, 0xFE])  # jr -2
    return bytes(rom)


def lynx() -> bytes:
    # Minimal Atari Lynx BLL homebrew (.o) with HOME_HEADER ("BS93") loaded at $0200:
    # `bra +8` skips the 10-byte header into `sei; bra -2` (no RSA-encrypted LNX loader needed).
    code = bytes([0x78, 0x80, 0xFE])  # sei; bra -2
    return bytes([0x80, 0x08]) + struct.pack(">HH", 0x020A, 10 + len(code)) + b"BS93" + code


def vboy() -> bytes:
    # 64 KiB Virtual Boy ROM: V810 reset vector at end (-0x10) executes `jr 0` (0x00 0xA8 0x00 0x00).
    rom = bytearray(0x10000)
    rom[0xFDD0:0xFDE4] = b"GIZLET VB TEST".ljust(20)
    # Reset vector at 0xFFFFFFF0 (file offset len - 0x10): 32-bit V810 `jr 0` = opcode 0x2A << 10 = 0xA800, disp=0.
    rom[-0x10:-0x0C] = bytes([0x00, 0xA8, 0x00, 0x00])
    return bytes(rom)


def _gw_encode_bs(lua_src: bytes) -> bytes:
    """Encode a Lua string into GW's bstree.h bit-stream format (BS_LITERAL + bytes + NUL + BS_EOF)."""
    bits = "111"  # BS_LITERAL (token 63)
    for b in lua_src + b"\x00":
        bits += f"{b:08b}"
    bits += "11011111111111001001011"  # BS_EOF (token 54)
    if len(bits) % 8:
        bits += "0" * (8 - len(bits) % 8)
    return bytes(int(bits[i : i + 8], 2) for i in range(0, len(bits), 8))


def gw_mgw() -> bytes:
    # Minimal bzip2-compressed tar v7 archive containing main.bs + empty 160x120 RLE background.
    lua_code = (
        b'local img = system.newimage()\n'
        b'img.picture.data = system.loadbin("bg.rle")\n'
        b'system.setbackground(img.picture)\n'
        b'return function() end\n'
    )
    main_bs = _gw_encode_bs(lua_code)
    w, h = 160, 120
    # rl_image_create reads network (big-endian) fields: u16 w, u16 h, u32 used,
    # h * u32 row_offsets, and u16 RLE data per row: [chunk0_off=1, numrle=1, transparent(w)].
    bg_rle = (
        struct.pack(">HHI", w, h, 0)
        + struct.pack(f">{h}I", *([0] * h))
        + struct.pack(">HHH", 1, 1, w)
    )

    tar_buf = io.BytesIO()
    with tarfile.open(fileobj=tar_buf, mode="w", format=tarfile.USTAR_FORMAT) as tf:
        for name, payload in (("main.bs", main_bs), ("bg.rle", bg_rle)):
            info = tarfile.TarInfo(name=name)
            info.size = len(payload)
            info.mode = 0o644
            tf.addfile(info, io.BytesIO(payload))
    return bz2.compress(tar_buf.getvalue())


def msx() -> bytes:
    # 32 KiB MSX1 cartridge ROM: "AB" header at $4000, init=$4010, Z80 `di; jr -2`.
    rom = bytearray(0x8000)
    rom[0:2] = b"AB"
    rom[2:4] = (0x4010).to_bytes(2, "little")
    rom[0x10:0x13] = bytes([0xF3, 0x18, 0xFE])  # di; jr -2
    return bytes(rom)


def pico8_p8() -> bytes:
    return (
        b"pico-8 cartridge // http://www.pico-8.com\n"
        b"version 32\n"
        b"__lua__\n"
        b"function _init()\n"
        b"  t = 0\n"
        b"end\n"
        b"function _update()\n"
        b"  t = t + 1\n"
        b"end\n"
        b"function _draw()\n"
        b"  cls(1)\n"
        b"  rectfill(16, 16, 111, 111, 7)\n"
        b"end\n"
    )


def _png_chunk(tag: bytes, data: bytes) -> bytes:
    return (
        struct.pack(">I", len(data))
        + tag
        + data
        + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    )


def pico8_p8_png() -> bytes:
    """Build a valid 160x205 RGBA `.p8.png` cartridge with uncompressed Lua embedded in LSBs."""
    w, h = 160, 205
    cart = bytearray(0x8005)
    lua = b"function _draw() cls(2) end\n"
    cart[0x4300 : 0x4300 + len(lua)] = lua
    cart[0x8000] = 32  # PICO-8 cart version

    # PICO-8 stego byte layout per RGBA pixel: R=bits[5:4], G=bits[3:2], B=bits[1:0], A=bits[7:6]
    rows = bytearray()
    for y in range(h):
        rows.append(0)  # PNG filter type None
        for x in range(w):
            idx = y * w + x
            byte = cart[idx] if idx < len(cart) else 0
            r = (byte >> 4) & 0x03
            g = (byte >> 2) & 0x03
            b = byte & 0x03
            a = 0xFC | ((byte >> 6) & 0x03)
            rows.extend((r, g, b, a))

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(rows), 1)
    return b"\x89PNG\r\n\x1a\n" + _png_chunk(b"IHDR", ihdr) + _png_chunk(b"IDAT", idat) + _png_chunk(b"IEND", b"")


def main() -> None:
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    for name, data in {
        "test.nes": nes(),
        "test.gb": gb(False),
        "test.gbc": gb(True),
        "test.gba": gba(),
        "test.sfc": snes(),
        "test.pce": pce(),
        "test.ws": wswan(False),
        "test.wsc": wswan(True),
        "test.md": md(),
        "test.32x": sega32x(),
        "test.a26": atari2600(),
        "test.ngp": ngp(),
        "test.o": lynx(),
        "test.vb": vboy(),
        "test.mgw": gw_mgw(),
        "test.rom": msx(),
        "test.p8": pico8_p8(),
        "test.p8.png": pico8_p8_png(),
    }.items():
        (out / name).write_bytes(data)

    # Synthetic PCE-CD fixture (.cue + raw track01.bin + synthetic syscard3.pce in bios/)
    pce_cd = out / "pce_cd"
    (pce_cd / "bios").mkdir(parents=True, exist_ok=True)
    (pce_cd / "track01.bin").write_bytes(pce_cd_track())
    (pce_cd / "test.cue").write_text(
        'FILE "track01.bin" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n',
        encoding="utf-8",
    )
    (pce_cd / "bios" / "syscard3.pce").write_bytes(pce_synthetic_bios())


if __name__ == "__main__":
    main()
