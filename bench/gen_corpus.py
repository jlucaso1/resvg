#!/usr/bin/env python3
"""Generate the deterministic SVG corpus used by bench.py.

Run from the repository root:

    python3 bench/gen_corpus.py bench/corpus-generated

The same seed always produces byte-identical files.
"""

import argparse
import hashlib
import json
import os
import random
import sys


def icon_small() -> str:
    parts = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48">',
        '<rect width="48" height="48" rx="10" fill="#2050a0"/>',
        '<path d="M24 8 L29 19 L41 20 L31.5 28 L34.5 40 L24 33 L13.5 40 L16.5 28 L7 20 L19 19 Z" fill="#ffd23f" stroke="#7a4a00" stroke-width="1.5" stroke-linejoin="round"/>',
        '<circle cx="24" cy="24" r="4" fill="#ffffff"/>',
        "</svg>",
    ]
    return "\n".join(parts) + "\n"


def icon_medium(rng: random.Random) -> str:
    parts = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">',
        '<rect width="256" height="256" fill="#eef2f7"/>',
    ]
    palette = ["#2050a0", "#c23b2e", "#2e7d46", "#e8a13a", "#5b3a8c", "#1c7a8c"]
    for i in range(240):
        x = 8 + (i % 16) * 15
        y = 8 + (i // 16) * 15
        c = palette[rng.randrange(len(palette))]
        shape = rng.randrange(3)
        if shape == 0:
            parts.append(f'<circle cx="{x + 5}" cy="{y + 5}" r="5" fill="{c}" opacity="0.85"/>')
        elif shape == 1:
            parts.append(f'<rect x="{x}" y="{y}" width="10" height="10" rx="2" fill="{c}" opacity="0.85"/>')
        else:
            parts.append(
                f'<path d="M{x + 5} {y} L{x + 10} {y + 10} L{x} {y + 10} Z" fill="{c}" opacity="0.85"/>'
            )
    parts.append("</svg>")
    return "\n".join(parts) + "\n"


def large_illustration(rng: random.Random) -> str:
    w, h = 2000, 1500
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">',
        "<defs>",
        '<linearGradient id="sky" x1="0" y1="0" x2="0" y2="1">',
        '<stop offset="0" stop-color="#7fb2e5"/><stop offset="0.6" stop-color="#cfe7fa"/>',
        '<stop offset="1" stop-color="#f7e8c3"/></linearGradient>',
        '<radialGradient id="sun" cx="0.5" cy="0.5" r="0.5">',
        '<stop offset="0" stop-color="#fff3b0"/><stop offset="1" stop-color="#ffb703" stop-opacity="0"/>',
        "</radialGradient>",
        "</defs>",
        f'<rect width="{w}" height="{h}" fill="url(#sky)"/>',
        f'<circle cx="1650" cy="260" r="340" fill="url(#sun)"/>',
    ]
    palette = ["#2e7d46", "#2050a0", "#c23b2e", "#e8a13a", "#5b3a8c", "#1c7a8c", "#7a4a8c"]
    for layer in range(6):
        base_y = 1050 - layer * 130
        d = [f"M0 {base_y}"]
        x = 0
        while x < w:
            x += rng.randrange(60, 220)
            y = base_y + rng.randrange(-160, 140)
            cx = x - rng.randrange(30, 110)
            cy = y + rng.randrange(-120, 120)
            d.append(f"Q{cx} {cy} {min(x, w)} {y}")
        d.append(f"L{w} {h} L0 {h} Z")
        color = palette[layer % len(palette)]
        parts.append(f'<path d="{" ".join(d)}" fill="{color}" opacity="0.55"/>')
    for i in range(900):
        x = rng.randrange(0, w)
        y = rng.randrange(0, h - 200)
        r = rng.randrange(4, 26)
        c = palette[rng.randrange(len(palette))]
        kind = rng.randrange(3)
        if kind == 0:
            parts.append(f'<circle cx="{x}" cy="{y}" r="{r}" fill="{c}" opacity="0.5"/>')
        elif kind == 1:
            parts.append(f'<ellipse cx="{x}" cy="{y}" rx="{r * 2}" ry="{r}" fill="{c}" opacity="0.45"/>')
        else:
            x2 = x + rng.randrange(-40, 40)
            y2 = y + rng.randrange(-40, 40)
            parts.append(
                f'<path d="M{x} {y} Q{x + r} {y - r} {x2} {y2}" fill="none" stroke="{c}" '
                f'stroke-width="{rng.randrange(2, 7)}" opacity="0.6"/>'
            )
    parts.append("</svg>")
    return "\n".join(parts) + "\n"


def gradient_filter(rng: random.Random) -> str:
    parts = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="900" viewBox="0 0 1200 900">',
        "<defs>",
        '<linearGradient id="g1" x1="0" y1="0" x2="1" y2="1">',
        '<stop offset="0" stop-color="#ff5a5a"/><stop offset="0.5" stop-color="#ffd23f"/>',
        '<stop offset="1" stop-color="#3a86ff"/></linearGradient>',
        '<radialGradient id="g2" cx="0.35" cy="0.35" r="0.8">',
        '<stop offset="0" stop-color="#ffffff"/><stop offset="0.4" stop-color="#8ecae6"/>',
        '<stop offset="1" stop-color="#023047"/></radialGradient>',
        '<pattern id="dots" width="24" height="24" patternUnits="userSpaceOnUse">',
        '<circle cx="12" cy="12" r="5" fill="#222222" opacity="0.35"/></pattern>',
        '<filter id="blur8"><feGaussianBlur stdDeviation="8"/></filter>',
        '<filter id="shadow" x="-40%" y="-40%" width="180%" height="180%">',
        '<feDropShadow dx="10" dy="14" stdDeviation="6" flood-color="#000000" flood-opacity="0.45"/></filter>',
        '<filter id="turb"><feTurbulence type="fractalNoise" baseFrequency="0.012 0.02" numOctaves="3" seed="7"/>',
        '<feDisplacementMap in="SourceGraphic" scale="26"/></filter>',
        '<clipPath id="clip1"><circle cx="400" cy="420" r="300"/></clipPath>',
        '<mask id="fade"><rect width="1200" height="900" fill="url(#g1)"/></mask>',
        "</defs>",
        '<rect width="1200" height="900" fill="url(#g2)"/>',
        '<rect width="1200" height="900" fill="url(#dots)"/>',
        '<g clip-path="url(#clip1)"><rect x="80" y="100" width="640" height="640" fill="url(#g1)" filter="url(#blur8)"/></g>',
    ]
    palette = ["#ff5a5a", "#ffd23f", "#3a86ff", "#2e7d46", "#5b3a8c"]
    for i in range(160):
        x = rng.randrange(40, 1160)
        y = rng.randrange(40, 860)
        r = rng.randrange(10, 60)
        c = palette[rng.randrange(len(palette))]
        filt = ' filter="url(#shadow)"' if i % 8 == 0 else ""
        parts.append(f'<circle cx="{x}" cy="{y}" r="{r}" fill="{c}" opacity="0.65"{filt}/>')
    parts.append('<circle cx="850" cy="280" r="150" fill="#ffd23f" filter="url(#turb)" opacity="0.8"/>')
    parts.append('<rect x="60" y="640" width="1080" height="180" fill="#ffffff" opacity="0.35" mask="url(#fade)"/>')
    parts.append("</svg>")
    return "\n".join(parts) + "\n"


def _text_heavy(rng: random.Random, families) -> str:
    words = [
        "rendering", "vector", "glyph", "shaping", "ligature", "kerning",
        "baseline", "paragraph", "typography", "fallbacks", "raster", "canvas",
    ]
    parts = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="1200" viewBox="0 0 1600 1200">',
        '<rect width="1600" height="1200" fill="#fdfcf8"/>',
        '<defs><path id="arc" d="M80 1080 Q800 880 1520 1080"/></defs>',
    ]
    y = 90
    line = 0
    while y < 1020:
        size = (18, 24, 32, 44, 20)[line % 5]
        family = families[line % 5]
        weight = ' font-weight="bold"' if line % 4 == 0 else ""
        style = ' font-style="italic"' if line % 6 == 0 else ""
        text = " ".join(rng.choice(words) for _ in range(rng.randrange(6, 12)))
        esc = text.replace("&", "&amp;")
        x = 60 + (line % 3) * 30
        parts.append(
            f'<text x="{x}" y="{y}" font-family="{family}" font-size="{size}"{weight}{style} '
            f'fill="#1a1a2e">{esc}</text>'
        )
        y += size + 34
        line += 1
    parts.append(
        f'<text font-family="{families[0]}" font-size="36" fill="#c23b2e">'
        '<textPath href="#arc">Curved text along a path exercises shaping and positioning.</textPath></text>'
    )
    parts.append("</svg>")
    return "\n".join(parts) + "\n"


def text_heavy(rng: random.Random) -> str:
    families = ("sans-serif", "serif", "monospace", "sans-serif", "serif")
    return _text_heavy(rng, families)


def text_heavy_real(rng: random.Random) -> str:
    families = ("Noto Sans", "Noto Serif", "Noto Mono", "Noto Sans", "Noto Serif")
    return _text_heavy(rng, families)


def strokes(rng: random.Random) -> str:
    parts = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="1000" viewBox="0 0 1000 1000">',
        '<rect width="1000" height="1000" fill="#101418"/>',
    ]
    palette = ["#ffd23f", "#8ecae6", "#ff8fa3", "#95d5b2", "#e9c46a"]
    for i in range(420):
        x = rng.randrange(0, 1000)
        y = rng.randrange(0, 1000)
        x2 = x + rng.randrange(-220, 220)
        y2 = y + rng.randrange(-220, 220)
        x3 = x + rng.randrange(-260, 260)
        y3 = y + rng.randrange(-260, 260)
        c = palette[rng.randrange(len(palette))]
        dash = ' stroke-dasharray="14 7"' if i % 3 == 0 else ""
        cap = ("round", "square", "butt")[i % 3]
        join = ("round", "bevel", "miter")[i % 3]
        parts.append(
            f'<path d="M{x} {y} Q{x2} {y2} {x3} {y3}" fill="none" stroke="{c}" '
            f'stroke-width="{rng.randrange(1, 9)}" stroke-linecap="{cap}" stroke-linejoin="{join}"{dash} opacity="0.8"/>'
        )
    parts.append("</svg>")
    return "\n".join(parts) + "\n"


BUILDERS = [
    ("icon-small", "small icons", icon_small),
    ("icon-medium", "small icons", icon_medium),
    ("large-illustration", "large illustration", large_illustration),
    ("gradient-filter", "gradient/filter heavy", gradient_filter),
    ("text-heavy", "text heavy", text_heavy),
    ("text-heavy-real", "text heavy", text_heavy_real),
    ("strokes", "strokes and dashes", strokes),
]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("out_dir")
    args = ap.parse_args()
    os.makedirs(args.out_dir, exist_ok=True)
    manifest = []
    for name, category, builder in BUILDERS:
        rng = random.Random(20261223)
        svg = builder(rng) if builder is not icon_small else builder()
        path = os.path.join(args.out_dir, name + ".svg")
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(svg)
        data = svg.encode("utf-8")
        manifest.append(
            {
                "file": name + ".svg",
                "category": category,
                "bytes": len(data),
                "sha256": hashlib.sha256(data).hexdigest(),
            }
        )
        print(f"{name}.svg {len(data)} bytes")
    manifest_path = os.path.join(args.out_dir, "manifest.json")
    with open(manifest_path, "w", encoding="utf-8", newline="\n") as f:
        json.dump(manifest, f, indent=2)
        f.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
