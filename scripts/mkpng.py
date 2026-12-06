#!/usr/bin/env python3
"""Crea PNG segnaposto 200x120 (arancione) ai percorsi indicati."""
import struct, sys, zlib


def png(path, w=200, h=120):
    raw = b"".join(b"\x00" + b"\xc8\x80\x40" * w for _ in range(h))

    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)

    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


for p in sys.argv[1:]:
    png(p)
