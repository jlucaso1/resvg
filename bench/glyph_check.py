#!/usr/bin/env python3
"""Count ink pixels in rendered PNGs and text characters in an SVG.

Usage:

    python3 bench/glyph_check.py bench/corpus-generated/text-heavy-real.svg out.png [more.png ...]

Ink means a pixel differs from the top-left corner pixel, which the
corpus text files paint as the background rect. Character count
excludes spaces. Ligatures can merge characters into one glyph, so
the shaped glyph count is at most the character count.
"""

import json
import re
import struct
import sys
import zlib


def decode_png(path):
    with open(path, "rb") as f:
        data = f.read()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", path
    pos = 8
    idat = b""
    width = height = color_type = None
    while pos < len(data):
        length, kind = struct.unpack(">I4s", data[pos : pos + 8])
        chunk = data[pos + 8 : pos + 8 + length]
        if kind == b"IHDR":
            width, height, bit_depth, color_type = struct.unpack(">IIBB", chunk[:10])
            assert bit_depth == 8, path
        elif kind == b"IDAT":
            idat += chunk
        elif kind == b"IEND":
            break
        pos += 12 + length
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}[color_type]
    raw = zlib.decompress(idat)
    stride = width * channels
    rows = []
    prev = bytearray(stride)
    offset = 0
    for _ in range(height):
        filt = raw[offset]
        line = bytearray(raw[offset + 1 : offset + 1 + stride])
        offset += 1 + stride
        if filt == 1:
            for i in range(channels, stride):
                line[i] = (line[i] + line[i - channels]) & 0xFF
        elif filt == 2:
            for i in range(stride):
                line[i] = (line[i] + prev[i]) & 0xFF
        elif filt == 3:
            for i in range(stride):
                left = line[i - channels] if i >= channels else 0
                line[i] = (line[i] + ((left + prev[i]) >> 1)) & 0xFF
        elif filt == 4:
            for i in range(stride):
                a = line[i - channels] if i >= channels else 0
                b = prev[i]
                c = prev[i - channels] if i >= channels else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pred = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                line[i] = (line[i] + pred) & 0xFF
        rows.append(bytes(line))
        prev = line
    return width, height, channels, rows


def ink_pixels(path):
    width, height, channels, rows = decode_png(path)
    background = rows[0][:channels]
    ink = 0
    for row in rows:
        for x in range(width):
            if row[x * channels : (x + 1) * channels] != background:
                ink += 1
    return {"png": path, "width": width, "height": height, "ink_pixels": ink}


def text_characters(svg_path):
    with open(svg_path, encoding="utf-8") as f:
        svg = f.read()
    texts = re.findall(r"<text\b[^>]*>(.*?)</text>", svg, re.S)
    chars = 0
    for text in texts:
        plain = re.sub(r"<[^>]+>", "", text)
        chars += sum(1 for ch in plain if ch != " ")
    return chars


def main():
    if len(sys.argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    svg = sys.argv[1]
    out = {"svg_text_characters": text_characters(svg), "renders": []}
    for png in sys.argv[2:]:
        out["renders"].append(ink_pixels(png))
    print(json.dumps(out, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
