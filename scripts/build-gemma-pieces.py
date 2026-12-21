"""Packs the Gemma 4 tokenizer (Apache-2.0) into crates/provider-core/assets/gemma4-pieces.bin.

Source: https://huggingface.co/google/gemma-4-E4B-it/resolve/main/tokenizer.json
Usage:  python scripts/build-gemma-pieces.py <tokenizer.json>

Layout after raw-deflate: u32 merged count, merged pieces in merge priority order, then the
single characters of the vocabulary. Each piece is a length byte followed by UTF-8.
"""
import json
import pathlib
import struct
import sys
import zlib

model = json.load(open(sys.argv[1], encoding="utf8"))["model"]
merged = list(dict.fromkeys("".join(m if isinstance(m, list) else m.split(" ")) for m in model["merges"]))
singles = [p for p in model["vocab"] if len(p) == 1]


def pack(pieces):
    data = [p.encode() for p in pieces]
    return b"".join(bytes([len(d)]) + d for d in data)


raw = struct.pack("<I", len(merged)) + pack(merged) + pack(singles)
deflate = zlib.compressobj(9, zlib.DEFLATED, -15)
out = pathlib.Path(__file__).parent.parent / "crates/provider-core/assets/gemma4-pieces.bin"
out.write_bytes(deflate.compress(raw) + deflate.flush())
print(len(merged), len(singles), len(raw), out.stat().st_size)
