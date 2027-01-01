#!/usr/bin/env python3
"""Compiles a pinned libretro-database tarball into RAG's deterministic offline RGCH v1 cheat DB.

Pure Python 3 stdlib (zero external packages). Deterministic byte-for-byte output with zero
timestamps. Extracts only the 2D platforms shipped by runtime-rag, links each `.cht` pack to
No-Intro/Redump CRC32s and cartridge hardware serials, strips redundant default `.cht` fields,
and writes the upstream CC-BY-SA-4.0 license text alongside the compiled database.

Usage:
  build_cheats_db.py --lock runtime/cheats.lock.json [--archive PATH | --cache-dir DIR] \
      --out-db PATH --out-license PATH
"""

from __future__ import annotations

import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import re
import shutil
import struct
import sys
import tarfile
import time
from urllib.request import Request, urlopen

RGCH_MAGIC = b"RGCH"
RGCH_VERSION = 1
HEADER_SIZE = 64
PLATFORM_DIR_ENTRY_SIZE = 24  # u8 id, 3B pad, u32 count, u32 idx_off, u32 idx_len, u32 str_off, u32 str_len

CHEAT_DEVICE_TAG_RE = re.compile(
    r"\s*\((?:Code\s*Breaker|Action\s*Replay(?:\s*Max)?|Game\s*Shark(?:\s*SP)?|Game\s*Genie|"
    r"Pro\s*Action\s*Replay|Xploder|PAR|GS|GG|CB|AR|RAW|RetroArch|Cheats?)\b[^)]*\)",
    re.IGNORECASE,
)
PAREN_TAG_RE = re.compile(r"\(([^)]+)\)")
BRACKET_TAG_RE = re.compile(r"\[[^\]]*\]")
NON_ALNUM_RE = re.compile(r"[^a-z0-9]+")
REV_TAG_RE = re.compile(
    r"^(?:rev\s*[a-z0-9.]+|v\d+(?:\.\d+)+|prg\s*\d+|beta(?:\s*[a-z0-9.]+)?|"
    r"proto(?:type)?(?:\s*[a-z0-9.]+)?|demo(?:\s*[a-z0-9.]+)?|sample(?:\s*[a-z0-9.]+)?|"
    r"earlier|later|alt(?:\s*[a-z0-9.]+)?)$",
    re.IGNORECASE,
)

GOODTOOLS_REGIONS: dict[str, tuple[str, ...]] = {
    "u": ("USA",),
    "j": ("Japan",),
    "e": ("Europe",),
    "w": ("World",),
    "ue": ("USA", "Europe"),
    "ju": ("Japan", "USA"),
    "je": ("Japan", "Europe"),
    "jue": ("Japan", "USA", "Europe"),
}

KNOWN_REGIONS = (
    "USA",
    "Japan",
    "Europe",
    "World",
    "Korea",
    "China",
    "Taiwan",
    "Brazil",
    "Australia",
    "France",
    "Germany",
    "Spain",
    "Italy",
    "UK",
    "Asia",
    "Canada",
    "Netherlands",
    "Sweden",
)

GAME_BLOCK_RE = re.compile(r"game\s*\((.*?)\n\)", re.DOTALL)
DAT_NAME_RE = re.compile(r'^\s*name\s+"([^"]+)"', re.MULTILINE)
DAT_SERIAL_RE = re.compile(r'\bserial\s+"([^"]+)"')
DAT_CRC_RE = re.compile(r"\bcrc\s+([0-9A-Fa-f]{8})\b")

CHEAT_KEY_RE = re.compile(r"^cheat(\d+)_([a-z0-9_]+)$")


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        while True:
            chunk = fh.read(1 << 20)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def fetch_verified(urls: list[str], checksum: str, dest: Path) -> Path:
    dest.parent.mkdir(parents=True, exist_ok=True)
    if dest.is_file() and sha256_file(dest) == checksum:
        return dest
    tmp = dest.with_suffix(dest.suffix + ".part")
    last_err: Exception | None = None
    for url in urls:
        for attempt in range(3):
            try:
                req = Request(url, headers={"User-Agent": "gizlet-runtime-rag-cheats/0.1"})
                with urlopen(req, timeout=240) as resp, tmp.open("wb") as out:
                    shutil.copyfileobj(resp, out)
                got = sha256_file(tmp)
                if got != checksum:
                    tmp.unlink(missing_ok=True)
                    raise ValueError(f"Checksum mismatch for {dest.name}: got {got}, expected {checksum}")
                tmp.replace(dest)
                return dest
            except Exception as exc:
                tmp.unlink(missing_ok=True)
                last_err = exc
                if attempt < 2:
                    time.sleep(2 * (attempt + 1))
    raise RuntimeError(f"Failed fetching {dest.name}: {last_err}")


def normalize_title(name: str) -> str:
    s = CHEAT_DEVICE_TAG_RE.sub("", name)
    s = PAREN_TAG_RE.sub("", s)
    s = BRACKET_TAG_RE.sub("", s)
    s = NON_ALNUM_RE.sub(" ", s.lower()).strip()
    return s


def strip_device_tags(name: str) -> str:
    return re.sub(r"\s+", " ", CHEAT_DEVICE_TAG_RE.sub("", name)).strip()


def extract_regions(name: str) -> tuple[str, set[str]]:
    found: list[str] = []
    seen: set[str] = set()
    for tag in PAREN_TAG_RE.findall(name):
        parts = [p.strip() for p in re.split(r"[,/]", tag)]
        matched_any = False
        for p in parts:
            for reg in KNOWN_REGIONS:
                if p.lower() == reg.lower():
                    matched_any = True
                    if reg not in seen:
                        seen.add(reg)
                        found.append(reg)
        if not matched_any:
            gt = GOODTOOLS_REGIONS.get(tag.strip().lower())
            if gt:
                matched_any = True
                for reg in gt:
                    if reg not in seen:
                        seen.add(reg)
                        found.append(reg)
        if matched_any:
            break
    return (", ".join(found), seen)


def extract_revisions(name: str) -> frozenset[str]:
    revs: set[str] = set()
    for tag in PAREN_TAG_RE.findall(name):
        norm = re.sub(r"\s+", " ", tag.strip()).lower()
        if REV_TAG_RE.match(norm):
            norm = re.sub(r"^prototype\b", "proto", norm)
            revs.add(norm)
    return frozenset(revs)


def link_pack_to_dat(
    title: str,
    exact_dat: dict[str, tuple[set[int], set[str]]],
    title_dat: dict[str, list[tuple[set[str], frozenset[str], list[int], list[str]]]],
) -> tuple[list[int], list[str]]:
    """Link a cheat pack title to compatible DAT CRCs/serials without cross-region or cross-revision guesses."""
    crc_set: set[int] = set()
    serial_set: set[str] = set()

    stripped = strip_device_tags(title).lower()
    if stripped in exact_dat:
        crc_set.update(exact_dat[stripped][0])
        serial_set.update(exact_dat[stripped][1])
        return (sorted(crc_set)[:255], sorted(serial_set)[:255])

    nt = normalize_title(title)
    candidates = title_dat.get(nt, [])
    if not candidates:
        return ([], [])

    _, pack_regions = extract_regions(title)
    pack_revs = extract_revisions(title)

    # Preserve revision/build distinctions strictly (e.g. Rev 1 != base != Beta/Proto).
    rev_matched = [c for c in candidates if c[1] == pack_revs]
    if not rev_matched:
        return ([], [])

    # Never fall back to incompatible regions; leave unmatched packs for manual/fuzzy selection.
    if pack_regions:
        if "World" in pack_regions:
            matched = [c for c in rev_matched if "World" in c[0]]
        else:
            matched = [
                c
                for c in rev_matched
                if c[0] and ("World" in c[0] or bool(pack_regions & c[0]))
            ]
    else:
        # Regionless pack: only link when all revision-matched candidates agree on a region
        # (or carry no region tags), never across disjoint regional ROM variants.
        non_empty = [c[0] for c in rev_matched if c[0] and "World" not in c[0]]
        if not non_empty:
            matched = rev_matched
        else:
            common = set(non_empty[0])
            for rset in non_empty[1:]:
                common &= rset
            matched = rev_matched if common else []

    for _, _, c_crcs, c_sers in matched:
        crc_set.update(c_crcs)
        serial_set.update(c_sers)

    return (sorted(crc_set)[:255], sorted(serial_set)[:255])


def normalize_serial(raw: str) -> str:
    s = raw.strip().upper()
    s = re.sub(r"\s+", "", s)
    # Strip common Sega MD/32X type prefixes ("GM", "AL") if present with hyphenated code.
    if len(s) > 4 and s[:2] in ("GM", "AL") and (s[2] in ("-", "T", "M", "G") or s[2].isdigit()):
        s = s[2:].lstrip("-")
    # Strip Nintendo cartridge prefix/region forms like AGB-BPEE-USA -> BPEE.
    m = re.match(r"^(?:AGB|DMG|CGB|SNS|SHVC|SNSP|VUE)-([A-Z0-9]{4})-[A-Z0-9]+$", s)
    if m:
        s = m.group(1)
    return s


def parse_dat(text: str) -> list[tuple[str, list[int], list[str]]]:
    entries: list[tuple[str, list[int], list[str]]] = []
    for m in GAME_BLOCK_RE.finditer(text):
        block = m.group(1)
        nm = DAT_NAME_RE.search(block)
        if not nm:
            continue
        name = nm.group(1).strip()
        crcs = sorted({int(c, 16) for c in DAT_CRC_RE.findall(block)})
        serials_set: set[str] = set()
        for raw_s in DAT_SERIAL_RE.findall(block):
            norm = normalize_serial(raw_s)
            if norm:
                serials_set.add(norm)
                # Also index revision-stripped Sega serial (e.g. MK-84507-00 -> MK-84507).
                base = re.sub(r"-\d{2}$", "", norm)
                if base != norm and len(base) >= 4:
                    serials_set.add(base)
        if crcs or serials_set:
            entries.append((name, crcs, sorted(serials_set)))
    return entries


def unquote(val: str) -> str:
    val = val.strip()
    if len(val) >= 2 and val[0] == '"' and val[-1] == '"':
        return val[1:-1]
    return val


def parse_int_auto(val: str, default: int = 0) -> int:
    s = unquote(val).strip()
    if not s:
        return default
    sign = 1
    body = s
    if body[0] in ("+", "-"):
        if body[0] == "-":
            sign = -1
        body = body[1:]
    try:
        if body.lower().startswith("0x"):
            return sign * int(body[2:], 16)
        return sign * int(body, 10)
    except ValueError:
        return default


def parse_bool(val: str) -> bool:
    return unquote(val).strip().lower() in ("true", "1", "yes")


def compact_cht(raw_text: str) -> tuple[str, int, int, int] | None:
    """Parse an upstream `.cht` file, drop invalid/empty entries, strip defaults, force enable=false."""
    raw_items: dict[int, dict[str, str]] = defaultdict(dict)
    for line in raw_text.splitlines():
        s = line.strip()
        if not s or s.startswith("#") or "=" not in s:
            continue
        k, v = s.split("=", 1)
        m = CHEAT_KEY_RE.match(k.strip())
        if not m:
            continue
        idx = int(m.group(1))
        field = m.group(2)
        raw_items[idx][field] = unquote(v)

    valid: list[dict[str, object]] = []
    emu_count = 0
    retro_count = 0

    for idx in sorted(raw_items):
        fields = raw_items[idx]
        handler = parse_int_auto(fields.get("handler", "0"), 0)
        code = fields.get("code", "").strip()
        has_addr = "address" in fields
        # Treat handler=1 as RetroArch RAM cheat; handler=0 requires non-empty code.
        if handler == 1:
            if not has_addr and not code:
                continue
            retro_count += 1
        else:
            handler = 0
            if not code:
                continue
            emu_count += 1

        desc = fields.get("desc", "").strip().replace("\r", " ").replace("\n", " ")
        if not desc:
            desc = f"Cheat #{len(valid) + 1}"

        entry: dict[str, object] = {
            "desc": desc,
            "handler": handler,
            "code": code,
        }
        if handler == 1:
            entry["address"] = parse_int_auto(fields.get("address", "0"), 0) & 0xFFFFFFFF
            entry["value"] = parse_int_auto(fields.get("value", "0"), 0) & 0xFFFFFFFF
            entry["cheat_type"] = parse_int_auto(fields.get("cheat_type", "1"), 1)
            entry["memory_search_size"] = parse_int_auto(fields.get("memory_search_size", "3"), 3)
            entry["address_bit_position"] = parse_int_auto(fields.get("address_bit_position", "0"), 0)
            entry["big_endian"] = parse_bool(fields.get("big_endian", "false"))
            entry["repeat_count"] = max(1, parse_int_auto(fields.get("repeat_count", "1"), 1))
            entry["repeat_add_to_address"] = parse_int_auto(fields.get("repeat_add_to_address", "1"), 1)
            entry["repeat_add_to_value"] = parse_int_auto(fields.get("repeat_add_to_value", "0"), 0)
        valid.append(entry)

    if not valid:
        return None

    lines = [f"cheats = {len(valid)}"]
    for i, e in enumerate(valid):
        desc_s = str(e["desc"]).replace('"', "'")
        lines.append(f'cheat{i}_desc = "{desc_s}"')
        if e["handler"] == 1:
            lines.append(f"cheat{i}_handler = 1")
            lines.append(f"cheat{i}_address = {e['address']}")
            lines.append(f"cheat{i}_value = {e['value']}")
            if e["cheat_type"] != 1:
                lines.append(f"cheat{i}_cheat_type = {e['cheat_type']}")
            if e["memory_search_size"] != 3:
                lines.append(f"cheat{i}_memory_search_size = {e['memory_search_size']}")
            if e["address_bit_position"] != 0:
                lines.append(f"cheat{i}_address_bit_position = {e['address_bit_position']}")
            if e["big_endian"]:
                lines.append(f"cheat{i}_big_endian = true")
            if e["repeat_count"] != 1:
                lines.append(f"cheat{i}_repeat_count = {e['repeat_count']}")
            if e["repeat_add_to_address"] != 1:
                lines.append(f"cheat{i}_repeat_add_to_address = {e['repeat_add_to_address']}")
            if e["repeat_add_to_value"] != 0:
                lines.append(f"cheat{i}_repeat_add_to_value = {e['repeat_add_to_value']}")
            if e["code"]:
                code_s = str(e["code"]).replace('"', "")
                lines.append(f'cheat{i}_code = "{code_s}"')
        else:
            code_s = str(e["code"]).replace('"', "")
            lines.append(f'cheat{i}_code = "{code_s}"')

    return ("\n".join(lines) + "\n", len(valid), emu_count, retro_count)


class StringPool:
    def __init__(self) -> None:
        self._buf = bytearray()
        self._map: dict[str, tuple[int, int]] = {}

    def intern(self, text: str) -> tuple[int, int]:
        hit = self._map.get(text)
        if hit is not None:
            return hit
        raw = text.encode("utf-8")
        if len(raw) > 0xFFFF:
            raw = raw[:0xFFFF]
        off = len(self._buf)
        self._buf.extend(raw)
        pair = (off, len(raw))
        self._map[text] = pair
        return pair

    def bytes(self) -> bytes:
        return bytes(self._buf)


def build_db(lock: dict, archive_path: Path, out_db: Path, out_license: Path) -> None:
    cht_dir_to_pid: dict[str, int] = {}
    dat_file_to_pid: dict[str, int] = {}
    pid_order: list[int] = []
    pid_slug: dict[int, str] = {}

    for plat in lock["platforms"]:
        pid = int(plat["id"])
        pid_order.append(pid)
        pid_slug[pid] = plat["slug"]
        for d in plat["cht_dirs"]:
            cht_dir_to_pid[d] = pid
        for df in plat["dat_files"]:
            dat_file_to_pid[df] = pid

    dat_by_pid: dict[int, list[tuple[str, list[int], list[str]]]] = defaultdict(list)
    packs_by_pid: dict[int, dict[str, tuple[str, int, int, int]]] = defaultdict(dict)
    license_bytes: bytes | None = None

    with tarfile.open(archive_path, "r:*") as tf:
        for member in tf:
            if not member.isfile():
                continue
            parts = member.name.split("/")
            if len(parts) < 2:
                continue
            rel = "/".join(parts[1:])

            if rel == "LICENSE":
                fh = tf.extractfile(member)
                if fh is not None:
                    license_bytes = fh.read()
                continue

            if rel in dat_file_to_pid:
                fh = tf.extractfile(member)
                if fh is not None:
                    pid = dat_file_to_pid[rel]
                    text = fh.read().decode("utf-8", "replace")
                    dat_by_pid[pid].extend(parse_dat(text))
                continue

            if len(parts) >= 4 and parts[1] == "cht" and parts[-1].endswith(".cht"):
                sys_dir = parts[2]
                pid = cht_dir_to_pid.get(sys_dir)
                if pid is None:
                    continue
                fh = tf.extractfile(member)
                if fh is None:
                    continue
                raw_text = fh.read().decode("utf-8", "replace")
                compacted = compact_cht(raw_text)
                if compacted is None:
                    continue
                title = Path(parts[-1]).stem
                # Deduplicate identically titled packs within the same merged platform
                # by keeping the one with more cheats (deterministic tie-break by text).
                prev = packs_by_pid[pid].get(title)
                if prev is None or (compacted[1], compacted[0]) > (prev[1], prev[0]):
                    packs_by_pid[pid][title] = compacted

    if license_bytes is None:
        raise RuntimeError(f"LICENSE missing in {archive_path}")

    out_license.parent.mkdir(parents=True, exist_ok=True)
    header_banner = (
        f"libretro-database ({lock['version']}, commit {lock['commit']})\n"
        f"Source: https://github.com/libretro/libretro-database\n"
        f"License: {lock['license']}\n\n"
    ).encode("utf-8")
    out_license.write_bytes(header_banner + license_bytes)

    # Link each platform's packs to No-Intro/Redump CRCs and hardware serials.
    platform_blobs: list[tuple[int, int, bytes, bytes]] = []  # (pid, count, index_bytes, str_bytes)
    data_blob = bytearray()
    total_packs = 0
    total_cheats = 0
    linked_crc_packs = 0
    linked_serial_packs = 0

    for pid in sorted(pid_order):
        packs = packs_by_pid.get(pid)
        if not packs:
            continue

        # Build DAT lookup tables for this platform.
        exact_dat: dict[str, tuple[set[int], set[str]]] = defaultdict(lambda: (set(), set()))
        title_dat: dict[str, list[tuple[set[str], frozenset[str], list[int], list[str]]]] = defaultdict(list)
        for dat_name, crcs, serials in dat_by_pid.get(pid, []):
            key_exact = dat_name.lower()
            exact_dat[key_exact][0].update(crcs)
            exact_dat[key_exact][1].update(serials)
            nt = normalize_title(dat_name)
            _, rset = extract_regions(dat_name)
            revs = extract_revisions(dat_name)
            if nt:
                title_dat[nt].append((rset, revs, crcs, serials))

        pool = StringPool()
        idx_buf = bytearray()
        sorted_titles = sorted(packs.keys(), key=lambda s: (s.lower(), s))

        for title in sorted_titles:
            cht_text, cheat_count, emu_count, retro_count = packs[title]
            region_str, _ = extract_regions(title)

            crcs, serials = link_pack_to_dat(title, exact_dat, title_dat)
            if crcs:
                linked_crc_packs += 1
            if serials:
                linked_serial_packs += 1

            cht_bytes = cht_text.encode("utf-8")
            cht_off = len(data_blob)
            cht_len = len(cht_bytes)
            data_blob.extend(cht_bytes)

            title_off, title_len = pool.intern(title)
            reg_off, reg_len = pool.intern(region_str)
            ser_refs = [pool.intern(s) for s in serials]

            idx_buf.extend(
                struct.pack(
                    "<IHIHHHHBBII",
                    title_off,
                    title_len,
                    reg_off,
                    reg_len,
                    min(cheat_count, 0xFFFF),
                    min(emu_count, 0xFFFF),
                    min(retro_count, 0xFFFF),
                    len(crcs),
                    len(ser_refs),
                    cht_off,
                    cht_len,
                )
            )
            for c in crcs:
                idx_buf.extend(struct.pack("<I", c))
            for soff, slen in ser_refs:
                idx_buf.extend(struct.pack("<IH", soff, slen))

            total_packs += 1
            total_cheats += cheat_count

        platform_blobs.append((pid, len(sorted_titles), bytes(idx_buf), pool.bytes()))

    platform_count = len(platform_blobs)
    dir_offset = HEADER_SIZE
    cursor = dir_offset + platform_count * PLATFORM_DIR_ENTRY_SIZE

    dir_bytes = bytearray()
    meta_blobs = bytearray()
    for pid, count, idx_bytes, str_bytes in platform_blobs:
        idx_off = cursor
        idx_len = len(idx_bytes)
        cursor += idx_len
        str_off = cursor
        str_len = len(str_bytes)
        cursor += str_len
        dir_bytes.extend(
            struct.pack("<B3xIIIII", pid, count, idx_off, idx_len, str_off, str_len)
        )
        meta_blobs.extend(idx_bytes)
        meta_blobs.extend(str_bytes)

    data_offset = cursor
    data_len = len(data_blob)

    header = struct.pack(
        "<4sIIIIIIII28x",
        RGCH_MAGIC,
        RGCH_VERSION,
        platform_count,
        total_packs,
        dir_offset,
        0,  # reserved (strings are per-platform in PlatformDirEntry)
        0,
        data_offset,
        data_len,
    )
    assert len(header) == HEADER_SIZE

    out_db.parent.mkdir(parents=True, exist_ok=True)
    tmp_db = out_db.with_suffix(out_db.suffix + ".tmp")
    with tmp_db.open("wb") as fh:
        fh.write(header)
        fh.write(dir_bytes)
        fh.write(meta_blobs)
        fh.write(data_blob)
    tmp_db.replace(out_db)

    print(
        f"Built {out_db} ({out_db.stat().st_size / 1e6:.2f} MB raw): "
        f"{platform_count} platforms, {total_packs} packs, {total_cheats} cheats "
        f"(CRC-linked={linked_crc_packs}, serial-linked={linked_serial_packs})"
    )


def main() -> None:
    ap = argparse.ArgumentParser(description="Build deterministic RGCH v1 offline cheat database")
    ap.add_argument("--lock", required=True, type=Path, help="Path to runtime/cheats.lock.json")
    ap.add_argument("--archive", type=Path, help="Pre-fetched libretro-database tarball")
    ap.add_argument("--cache-dir", type=Path, help="Cache dir when downloading from --lock")
    ap.add_argument("--out-db", required=True, type=Path, help="Output cheats.ragdb path")
    ap.add_argument("--out-license", required=True, type=Path, help="Output CC-BY-SA-4.0 copyright file")
    args = ap.parse_args()

    lock = json.loads(args.lock.read_text(encoding="utf-8"))
    if args.archive:
        archive = args.archive
        if not archive.is_file():
            sys.exit(f"ERROR: archive not found: {archive}")
    else:
        cache_dir = args.cache_dir or Path(".cache/sources")
        archive = fetch_verified(lock["urls"], lock["sha256"], cache_dir / lock["filename"])

    build_db(lock, archive, args.out_db, args.out_license)


if __name__ == "__main__":
    main()
