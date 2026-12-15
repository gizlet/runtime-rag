#!/bin/sh
# Packs a ROM file with a RAG WASM web template (rag-{nes,gb,gba}-web) into a
# ready-to-serve or Gizlet Store web game directory.
#
# Usage:
#   ./scripts/pack-web-rom.sh <template-dir-or-tar.gz> <rom-file> <out-dir> [--title "Game Title"]
set -eu

if [ "$#" -lt 3 ]; then
    echo "Usage: $0 <template-dir-or-tar.gz> <rom-file> <out-dir> [--title TITLE]" >&2
    exit 2
fi

template=$1
rom=$2
out=$3
shift 3

title=""
while [ "$#" -gt 0 ]; do
    case "$1" in
        --title)
            title=${2:?missing value for --title}
            shift 2
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 2
            ;;
    esac
done

[ -f "$rom" ] || { echo "ROM not found: $rom" >&2; exit 1; }
rm -rf "$out"
mkdir -p "$out"

if [ -d "$template" ]; then
    cp -R "$template"/. "$out/"
elif [ -f "$template" ]; then
    tar -xzf "$template" -C "$out"
else
    echo "Template not found: $template" >&2
    exit 1
fi

cp "$rom" "$out/rom.bin"

if [ -n "$title" ] && [ -f "$out/index.html" ]; then
    python3 - "$out/index.html" "$title" <<'PY'
import html, pathlib, re, sys
p = pathlib.Path(sys.argv[1])
title = html.escape(sys.argv[2])
text = p.read_text(encoding="utf-8")
text = re.sub(r"<title>.*?</title>", f"<title>{title}</title>", text, count=1, flags=re.S)
p.write_text(text, encoding="utf-8")
PY
fi

echo "Packed RAG web game -> $out (rom.bin: $(wc -c < "$out/rom.bin") bytes)"
