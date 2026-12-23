#!/usr/bin/env python3
"""Fidelity checks against the upstream visual regression suite.

Two modes.

cli renders every Normal mode test (tests/tests/<category>/...) with a CLI
binary at width 300 and compares it with the reference PNG. Font loading
matches the integration harness as closely as the CLI allows. It uses the
same fonts directory and family settings, and it skips system fonts.
Pixel diffs follow the integration harness rule. A pixel differs when any
channel differs by more than 1, unless both pixels are fully transparent.

parse-cargo reads cargo test output for the integration suite and counts
pass and fail per category. The cargo run is the authoritative pass count
because it uses the exact upstream harness, including extra tests that
the CLI cannot reproduce.

Examples:

    python3 bench/fidelity.py cli --bin work/bin/resvg-fork \
      --tests-dir crates/resvg/tests --out bench/results/run1/fidelity-fork.json

    cargo test -p resvg --test integration --release 2>&1 | tee suite.log
    python3 bench/fidelity.py parse-cargo --log suite.log \
      --out bench/results/run1/cargo-suite.json
"""

import argparse
import concurrent.futures
import json
import os
import re
import struct
import subprocess
import sys
import zlib
from datetime import datetime, timezone


def decode_png(path):
    with open(path, "rb") as f:
        data = f.read()
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        raise ValueError("not a PNG file")
    pos = 8
    idat = bytearray()
    palette = None
    trns = None
    width = height = bit_depth = color_type = interlace = None
    while pos + 12 <= len(data):
        length = struct.unpack(">I", data[pos : pos + 4])[0]
        ctype = data[pos + 4 : pos + 8]
        chunk = data[pos + 8 : pos + 8 + length]
        if ctype == b"IHDR":
            width, height, bit_depth, color_type, _comp, _filt, interlace = struct.unpack(
                ">IIBBBBB", chunk
            )
        elif ctype == b"PLTE":
            palette = chunk
        elif ctype == b"tRNS":
            trns = chunk
        elif ctype == b"IDAT":
            idat.extend(chunk)
        elif ctype == b"IEND":
            break
        pos += 12 + length
    if width is None:
        raise ValueError("missing IHDR")
    if interlace != 0:
        raise ValueError("interlaced PNG not supported")
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}[color_type]
    if bit_depth not in (1, 2, 4, 8, 16):
        raise ValueError(f"bit depth {bit_depth} not supported")
    raw = zlib.decompress(bytes(idat))
    bits_per_pixel = channels * bit_depth
    stride = (width * bits_per_pixel + 7) // 8
    bpp = max(1, (bits_per_pixel + 7) // 8)
    out = bytearray(height * stride)
    prev = bytearray(stride)
    p = 0
    for y in range(height):
        filt = raw[p]
        p += 1
        row = bytearray(raw[p : p + stride])
        p += stride
        if filt == 0:
            pass
        elif filt == 1:
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 0xFF
        elif filt == 2:
            for i in range(stride):
                row[i] = (row[i] + prev[i]) & 0xFF
        elif filt == 3:
            for i in range(stride):
                left = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((left + prev[i]) >> 1)) & 0xFF
        elif filt == 4:
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                b = prev[i]
                c = prev[i - bpp] if i >= bpp else 0
                pa = abs(b - c)
                pb = abs(a - c)
                pc = abs(a + b - c - c)
                pred = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                row[i] = (row[i] + pred) & 0xFF
        else:
            raise ValueError(f"unknown PNG filter {filt}")
        out[y * stride : (y + 1) * stride] = row
        prev = row
    if bit_depth == 16:
        samples = bytearray(height * width * channels)
        for i in range(height * width * channels):
            samples[i] = out[i * 2]
        out = samples
    elif bit_depth < 8:
        maxval = (1 << bit_depth) - 1
        mask = maxval
        samples = bytearray(height * width * channels)
        for px in range(width * height):
            for ch in range(channels):
                bitpos = (px * channels + ch) * bit_depth
                byte = out[bitpos // 8]
                shift = 8 - bit_depth - (bitpos % 8)
                s = (byte >> shift) & mask
                samples[px * channels + ch] = s * 255 // maxval if color_type == 0 else s
        out = samples
    rgba = bytearray(width * height * 4)
    if color_type == 6:
        rgba[:] = out
    elif color_type == 2:
        for i in range(width * height):
            rgba[i * 4 : i * 4 + 3] = out[i * 3 : i * 3 + 3]
            rgba[i * 4 + 3] = 255
    elif color_type == 0:
        for i in range(width * height):
            g = out[i]
            rgba[i * 4 : i * 4 + 3] = bytes((g, g, g))
            rgba[i * 4 + 3] = 255
    elif color_type == 4:
        for i in range(width * height):
            g = out[i * 2]
            rgba[i * 4 : i * 4 + 3] = bytes((g, g, g))
            rgba[i * 4 + 3] = out[i * 2 + 1]
    elif color_type == 3:
        if palette is None:
            raise ValueError("palette PNG without PLTE")
        for i in range(width * height):
            idx = out[i]
            rgba[i * 4 : i * 4 + 3] = palette[idx * 3 : idx * 3 + 3]
            rgba[i * 4 + 3] = trns[idx] if trns is not None and idx < len(trns) else 255
    return width, height, bytes(rgba)


def compare(ref, got):
    rw, rh, rdata = ref
    gw, gh, gdata = got
    if (rw, rh) != (gw, gh):
        return {
            "size_match": False,
            "ref_size": [rw, rh],
            "got_size": [gw, gh],
            "mean_abs_diff": None,
            "max_diff": None,
            "diff_pixels_gt1": None,
            "diff_pct": None,
            "pass": False,
        }
    npx = rw * rh
    if rdata == gdata:
        return {
            "size_match": True,
            "ref_size": [rw, rh],
            "got_size": [gw, gh],
            "mean_abs_diff": 0.0,
            "max_diff": 0,
            "diff_pixels_gt1": 0,
            "diff_pct": 0.0,
            "pass": True,
        }
    total = 0
    max_diff = 0
    diff_pixels = 0
    for i in range(npx):
        o = i * 4
        ra, ga = rdata[o + 3], gdata[o + 3]
        if ra == 0 and ga == 0:
            continue
        dmax = 0
        for c in range(4):
            d = abs(rdata[o + c] - gdata[o + c])
            total += d
            if d > dmax:
                dmax = d
        if dmax > max_diff:
            max_diff = dmax
        if dmax > 1:
            diff_pixels += 1
    mean = total / (npx * 4) if npx else 0.0
    return {
        "size_match": True,
        "ref_size": [rw, rh],
        "got_size": [gw, gh],
        "mean_abs_diff": round(mean, 6),
        "max_diff": max_diff,
        "diff_pixels_gt1": diff_pixels,
        "diff_pct": round(100.0 * diff_pixels / npx, 4) if npx else 0.0,
        "pass": diff_pixels == 0,
    }


FONT_ARGS = [
    "--skip-system-fonts",
    "--serif-family", "Noto Serif",
    "--sans-serif-family", "Noto Sans",
    "--cursive-family", "Yellowtail",
    "--fantasy-family", "Sedgwick Ave Display",
    "--monospace-family", "Noto Mono",
]


def render_one(task):
    binary, svg, ref_png, category, name, tests_dir, width, tmpdir, timeout = task
    out_png = os.path.join(tmpdir, name.replace("/", "_") + ".png")
    cmd = [
        binary,
        "-w", str(width),
        "--use-fonts-dir", os.path.join(tests_dir, "fonts"),
        *FONT_ARGS,
        svg,
        out_png,
    ]
    rec = {"name": name, "category": category, "svg": svg, "ref_png": ref_png}
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        rec.update({"error": "timeout", "pass": False})
        return rec
    except OSError as e:
        rec.update({"error": f"exec failed: {e}", "pass": False})
        return rec
    if r.returncode != 0:
        rec.update(
            {
                "error": f"exit {r.returncode}",
                "stderr_tail": (r.stderr or "")[-1000:],
                "pass": False,
            }
        )
        return rec
    try:
        got = decode_png(out_png)
        ref = decode_png(ref_png)
    except (OSError, ValueError, zlib.error) as e:
        rec.update({"error": f"png decode failed: {e}", "pass": False})
        return rec
    rec.update(compare(ref, got))
    return rec


def aggregate(records):
    cats = {}
    for rec in records:
        c = rec.get("category", "unknown")
        cats.setdefault(c, []).append(rec)
    summary = {}
    for cat, items in sorted(cats.items()):
        passed = [r for r in items if r.get("pass")]
        means = [r["mean_abs_diff"] for r in items if r.get("mean_abs_diff") is not None]
        maxs = [r["max_diff"] for r in items if r.get("max_diff") is not None]
        summary[cat] = {
            "total": len(items),
            "pass": len(passed),
            "fail": len(items) - len(passed),
            "mean_of_mean_abs_diff": round(sum(means) / len(means), 6) if means else None,
            "max_diff": max(maxs) if maxs else None,
        }
    return summary


def cmd_cli(args) -> int:
    tests_root = os.path.join(args.tests_dir, "tests")
    svgs = []
    for dirpath, _dirs, files in os.walk(tests_root):
        for fn in sorted(files):
            if fn.endswith(".svg"):
                full = os.path.join(dirpath, fn)
                rel = os.path.relpath(full, tests_root)
                category = rel.split(os.sep)[0]
                name = "tests/" + rel[:-4].replace(os.sep, "/")
                svgs.append((full, category, name))
    svgs.sort(key=lambda t: t[2])
    if args.category:
        svgs = [s for s in svgs if s[1] in set(args.category.split(","))]
    if args.limit:
        svgs = svgs[: args.limit]
    import tempfile

    tmpdir = tempfile.mkdtemp(prefix="resvg-fidelity-")
    tasks = []
    for full, category, name in svgs:
        ref_png = full[:-4] + ".png"
        tasks.append(
            (
                os.path.abspath(args.bin),
                full,
                ref_png,
                category,
                name,
                args.tests_dir,
                args.width,
                tmpdir,
                args.timeout,
            )
        )
    records = []
    try:
        executor = concurrent.futures.ProcessPoolExecutor(max_workers=args.jobs)
    except (OSError, RuntimeError):
        executor = concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs)
    with executor as ex:
        for i, rec in enumerate(ex.map(render_one, tasks, chunksize=8)):
            records.append(rec)
            if (i + 1) % 200 == 0:
                print(f"{i + 1}/{len(tasks)}", file=sys.stderr)
    records.sort(key=lambda r: r["name"])
    summary = aggregate(records)
    total_pass = sum(s["pass"] for s in summary.values())
    doc = {
        "started_at": datetime.now(timezone.utc).isoformat(),
        "mode": "cli width=300 vs reference PNG, diff threshold >1 per channel, both-transparent pixels ignored",
        "binary": os.path.abspath(args.bin),
        "binary_commit": args.binary_commit,
        "tests_dir": os.path.abspath(args.tests_dir),
        "total": len(records),
        "pass": total_pass,
        "fail": len(records) - total_pass,
        "by_category": summary,
        "records": records,
    }
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump(doc, f, indent=2)
        f.write("\n")
    md_path = os.path.splitext(args.out)[0] + "-summary.md"
    lines = [
        "# Fidelity summary (CLI)",
        "",
        f"Binary commit {args.binary_commit}. Total {doc['total']}, pass {doc['pass']}, fail {doc['fail']}.",
        "",
        "| category | pass | fail | mean of mean abs diff | max diff |",
        "|---|---|---|---|---|",
    ]
    for cat, s in sorted(summary.items()):
        lines.append(
            f"| {cat} | {s['pass']} | {s['fail']} | {s['mean_of_mean_abs_diff']} | {s['max_diff']} |"
        )
    worst = sorted(
        [r for r in records if r.get("mean_abs_diff") is not None],
        key=lambda r: r["mean_abs_diff"],
        reverse=True,
    )[:15]
    lines += ["", "## Worst by mean abs diff", ""]
    for r in worst:
        lines.append(
            f"- {r['name']} mean {r['mean_abs_diff']} max {r['max_diff']} diff pct {r['diff_pct']}"
        )
    lines.append("")
    with open(md_path, "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    print(f"total {doc['total']} pass {doc['pass']} fail {doc['fail']}")
    print(f"wrote {args.out} and {md_path}")
    return 0


CATEGORIES = [
    "paint-servers",
    "paint_servers",
    "filters",
    "masking",
    "painting",
    "shapes",
    "structure",
    "text",
]


def category_of_test(name):
    low = name.rsplit("::", 1)[-1].lower()
    if low.startswith("paint"):
        return "paint-servers" if "paint_servers" in low or "paint-servers" in low else "painting"
    for prefix, label in [
        ("filters", "filters"),
        ("masking", "masking"),
        ("painting", "painting"),
        ("shapes", "shapes"),
        ("structure", "structure"),
        ("text", "text"),
    ]:
        if low.startswith(prefix):
            return label
    return "extra/other"


def cmd_parse_cargo(args) -> int:
    with open(args.log, encoding="utf-8", errors="replace") as f:
        text = f.read()
    pattern = re.compile(r"^test (\S+) \.\.\. (ok|FAILED|ignored)$", re.M)
    records = []
    for name, status in pattern.findall(text):
        records.append(
            {"test": name, "category": category_of_test(name), "status": status}
        )
    cats = {}
    for rec in records:
        s = cats.setdefault(
            rec["category"], {"total": 0, "pass": 0, "fail": 0, "ignored": 0}
        )
        s["total"] += 1
        if rec["status"] == "ok":
            s["pass"] += 1
        elif rec["status"] == "FAILED":
            s["fail"] += 1
        else:
            s["ignored"] += 1
    result_lines = re.findall(r"test result:.*", text)
    doc = {
        "parsed_at": datetime.now(timezone.utc).isoformat(),
        "log": os.path.abspath(args.log),
        "binary_commit": args.binary_commit,
        "total": len(records),
        "pass": sum(1 for r in records if r["status"] == "ok"),
        "fail": sum(1 for r in records if r["status"] == "FAILED"),
        "ignored": sum(1 for r in records if r["status"] == "ignored"),
        "test_result_lines": result_lines,
        "by_category": cats,
        "records": records,
    }
    parent = os.path.dirname(os.path.abspath(args.out))
    os.makedirs(parent, exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump(doc, f, indent=2)
        f.write("\n")
    print(
        f"total {doc['total']} pass {doc['pass']} fail {doc['fail']} ignored {doc['ignored']}"
    )
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="mode", required=True)
    cli = sub.add_parser("cli")
    cli.add_argument("--bin", required=True)
    cli.add_argument("--tests-dir", required=True, help="crates/resvg/tests directory")
    cli.add_argument("--out", required=True)
    cli.add_argument("--binary-commit", default="unknown")
    cli.add_argument("--width", type=int, default=300)
    cli.add_argument("--jobs", type=int, default=2)
    cli.add_argument("--limit", type=int, default=0)
    cli.add_argument("--category", default=None)
    cli.add_argument("--timeout", type=float, default=30.0)
    cli.set_defaults(fn=cmd_cli)

    pc = sub.add_parser("parse-cargo")
    pc.add_argument("--log", required=True)
    pc.add_argument("--out", required=True)
    pc.add_argument("--binary-commit", default="unknown")
    pc.set_defaults(fn=cmd_parse_cargo)

    args = ap.parse_args()
    return args.fn(args)


if __name__ == "__main__":
    sys.exit(main())
