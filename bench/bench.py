#!/usr/bin/env python3
"""Time two resvg CLI binaries on the same corpus and record peak RSS.

Linux only. Peak RSS comes from wait4 rusage for each child, in KiB.

Example:

    python3 bench/bench.py \
      --upstream work/bin/resvg-upstream --fork work/bin/resvg-fork \
      --upstream-commit HEAD --fork-commit HEAD \
      --corpus bench/corpus-generated --out bench/results/run1

Set --lock-file to serialize against other bench runs on this machine.
The default path is /tmp/opencode/bench.lock when that directory exists.
"""

import argparse
import fcntl
import hashlib
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone


def sha256_of(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def stripped_size(path, tmpdir):
    if shutil.which("strip") is None:
        return None
    dst = os.path.join(tmpdir, "stripped-bin")
    shutil.copyfile(path, dst)
    r = subprocess.run(["strip", dst], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if r.returncode != 0:
        return None
    return os.path.getsize(dst)


def run_once(binary, svg, out_png, timeout_s, cli_args=()):
    err_path = out_png + ".stderr"
    start = time.perf_counter_ns()
    pid = os.fork()
    if pid == 0:
        fd = os.open(err_path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o644)
        os.dup2(fd, 2)
        devnull = os.open(os.devnull, os.O_RDONLY)
        os.dup2(devnull, 0)
        try:
            os.execv(binary, [binary, *cli_args, svg, out_png])
        except OSError:
            os._exit(127)
    deadline = start + int(timeout_s * 1e9)
    while True:
        done_pid, status, rusage = os.wait4(pid, os.WNOHANG)
        if done_pid == pid:
            break
        if time.perf_counter_ns() > deadline:
            os.kill(pid, 9)
            _, status, rusage = os.wait4(pid, 0)
            elapsed_ms = (time.perf_counter_ns() - start) / 1e6
            err = ""
            try:
                with open(err_path, encoding="utf-8", errors="replace") as f:
                    err = f.read()[-2000:]
            except OSError:
                pass
            return {
                "ok": False,
                "timeout": True,
                "exit_code": None,
                "wall_ms": round(elapsed_ms, 3),
                "rss_kb": int(rusage.ru_maxrss),
                "stderr_tail": err,
            }
        time.sleep(0.001)
    elapsed_ms = (time.perf_counter_ns() - start) / 1e6
    if os.WIFEXITED(status):
        code = os.WEXITSTATUS(status)
    elif os.WIFSIGNALED(status):
        code = -os.WTERMSIG(status)
    else:
        code = None
    err = ""
    try:
        with open(err_path, encoding="utf-8", errors="replace") as f:
            err = f.read()[-2000:]
    except OSError:
        pass
    out_bytes = os.path.getsize(out_png) if os.path.exists(out_png) else 0
    return {
        "ok": code == 0 and out_bytes > 0,
        "timeout": False,
        "exit_code": code,
        "wall_ms": round(elapsed_ms, 3),
        "rss_kb": int(rusage.ru_maxrss),
        "out_png_bytes": out_bytes,
        "stderr_tail": err if code != 0 else "",
    }


def summarize(samples):
    times = sorted(s["wall_ms"] for s in samples if s["ok"])
    rss = sorted(s["rss_kb"] for s in samples if s["ok"])
    if not times:
        return {"n_ok": 0}
    return {
        "n_ok": len(times),
        "median_ms": round(statistics.median(times), 3),
        "min_ms": round(times[0], 3),
        "mean_ms": round(statistics.fmean(times), 3),
        "rss_median_kb": int(statistics.median(rss)),
        "rss_max_kb": int(rss[-1]),
    }


def machine_info():
    cpu_model = "unknown"
    cpu_part = None
    try:
        with open("/proc/cpuinfo", encoding="utf-8", errors="replace") as f:
            for line in f:
                low = line.lower()
                if low.startswith("model name"):
                    cpu_model = line.split(":", 1)[1].strip()
                    break
                if line.startswith("Hardware"):
                    cpu_model = line.split(":", 1)[1].strip()
                if line.startswith("CPU part"):
                    cpu_part = line.split(":", 1)[1].strip()
    except OSError:
        pass
    if cpu_model == "unknown" and cpu_part:
        cpu_model = f"aarch64 CPU part {cpu_part}"
    mem_total_kb = None
    try:
        with open("/proc/meminfo", encoding="utf-8") as f:
            for line in f:
                if line.startswith("MemTotal:"):
                    mem_total_kb = int(line.split()[1])
                    break
    except OSError:
        pass
    try:
        load1 = round(os.getloadavg()[0], 2)
    except (AttributeError, OSError):
        load1 = None
    return {
        "platform": platform.platform(),
        "machine": platform.machine(),
        "cpu_model": cpu_model,
        "cpus": os.cpu_count(),
        "mem_total_kb": mem_total_kb,
        "python": platform.python_version(),
        "loadavg_1min_at_start": load1,
    }


def concurrent_builds():
    try:
        out = subprocess.run(
            ["ps", "-eo", "stat=,comm="], capture_output=True, text=True, timeout=10
        ).stdout
    except (OSError, subprocess.TimeoutExpired):
        return []
    names = set()
    for line in out.splitlines():
        parts = line.split()
        if len(parts) >= 2 and "Z" not in parts[0] and parts[1] in ("cargo", "rustc"):
            names.add(parts[1])
    return sorted(names)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--upstream", required=True)
    ap.add_argument("--fork", required=True)
    ap.add_argument("--upstream-label", default="upstream")
    ap.add_argument("--fork-label", default="fork")
    ap.add_argument("--upstream-commit", default="unknown")
    ap.add_argument("--fork-commit", default="unknown")
    ap.add_argument("--corpus", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--reps", type=int, default=5)
    ap.add_argument("--warmup", type=int, default=1)
    ap.add_argument("--timeout", type=float, default=120.0)
    ap.add_argument("--lock-file", default=None)
    ap.add_argument(
        "--max-load1",
        type=float,
        default=None,
        help="abort before measuring when the 1 minute load average exceeds this value",
    )
    ap.add_argument("--files", default=None, help="comma separated subset of corpus file names")
    ap.add_argument(
        "--cli-arg",
        action="append",
        default=[],
        help="extra argument passed to both binaries before the input path; repeatable; write --cli-arg=VALUE when VALUE starts with --",
    )
    args = ap.parse_args()

    lock_path = args.lock_file
    if lock_path is None and os.path.isdir("/tmp/opencode"):
        lock_path = "/tmp/opencode/bench.lock"
    lock_fh = None
    lock_info = {"path": lock_path, "acquired": False}
    if lock_path:
        lock_fh = open(lock_path, "a+")
        print(f"waiting for bench lock {lock_path}", file=sys.stderr)
        fcntl.flock(lock_fh.fileno(), fcntl.LOCK_EX)
        lock_info["acquired"] = True
        lock_info["acquired_at"] = datetime.now(timezone.utc).isoformat()
        print(f"bench lock acquired {lock_path}", file=sys.stderr)

    try:
        files = sorted(f for f in os.listdir(args.corpus) if f.endswith(".svg"))
        if args.files:
            wanted = set(args.files.split(","))
            files = [f for f in files if f in wanted]
        if not files:
            print("no corpus files found", file=sys.stderr)
            return 2

        os.makedirs(args.out, exist_ok=True)
        tmpdir = tempfile.mkdtemp(prefix="resvg-bench-")
        binaries = [
            ("upstream", args.upstream_label, os.path.abspath(args.upstream), args.upstream_commit),
            ("fork", args.fork_label, os.path.abspath(args.fork), args.fork_commit),
        ]
        bin_info = {}
        for key, _label, path, commit in binaries:
            bin_info[key] = {
                "path": path,
                "commit": commit,
                "bytes": os.path.getsize(path),
                "sha256": sha256_of(path),
                "stripped_bytes": stripped_size(path, tmpdir),
            }

        builds_at_start = concurrent_builds()
        if args.max_load1 is not None:
            load1 = machine_info().get("loadavg_1min_at_start")
            if load1 is not None and load1 > args.max_load1:
                print(
                    f"load average {load1} exceeds --max-load1 {args.max_load1}; refusing to measure",
                    file=sys.stderr,
                )
                return 3
        results = {"files": {}}
        failures = 0
        for fname in files:
            svg = os.path.abspath(os.path.join(args.corpus, fname))
            entry = {"category_file": fname, "runs": {"upstream": [], "fork": []}}
            for key, _label, path, _commit in binaries:
                for _ in range(args.warmup):
                    run_once(path, svg, os.path.join(tmpdir, f"warm-{key}.png"), args.timeout, args.cli_arg)
            for rep in range(args.reps):
                order = binaries if rep % 2 == 0 else list(reversed(binaries))
                for key, _label, path, _commit in order:
                    out_png = os.path.join(tmpdir, f"{key}-{rep}.png")
                    sample = run_once(path, svg, out_png, args.timeout, args.cli_arg)
                    entry["runs"][key].append(sample)
                    if not sample["ok"]:
                        failures += 1
                        print(f"FAIL {key} {fname} rep {rep}: {sample}", file=sys.stderr)
            for key in ("upstream", "fork"):
                entry[key] = summarize(entry["runs"][key])
            u, f = entry.get("upstream", {}), entry.get("fork", {})
            if u.get("n_ok") and f.get("n_ok"):
                entry["fork_over_upstream_median"] = round(
                    f["median_ms"] / u["median_ms"], 4
                ) if u["median_ms"] else None
            results["files"][fname] = entry
            print(f"done {fname}")

        doc = {
            "started_at": datetime.now(timezone.utc).isoformat(),
            "machine": machine_info(),
            "concurrent_build_processes_at_start": builds_at_start,
            "lock": lock_info,
            "binaries": bin_info,
            "reps": args.reps,
            "warmup": args.warmup,
            "corpus_dir": os.path.abspath(args.corpus),
            "cli_args": args.cli_arg,
            "results": results["files"],
        }
        with open(os.path.join(args.out, "results.json"), "w", encoding="utf-8") as fh:
            json.dump(doc, fh, indent=2)
            fh.write("\n")

        lines = [
            "# Bench results",
            "",
            f"Started at {doc['started_at']}.",
            f"Machine. {doc['machine']['cpu_model']}, {doc['machine']['cpus']} CPUs, "
            f"{doc['machine']['machine']}, Python {doc['machine']['python']}.",
            f"Upstream commit {bin_info['upstream']['commit']}, binary {bin_info['upstream']['bytes']} bytes, "
            f"stripped {bin_info['upstream']['stripped_bytes']} bytes.",
            f"Fork commit {bin_info['fork']['commit']}, binary {bin_info['fork']['bytes']} bytes, "
            f"stripped {bin_info['fork']['stripped_bytes']} bytes.",
            f"Reps per file. {args.reps}. Warmup runs excluded. Order alternates per rep.",
        f"CLI args for both binaries. {args.cli_arg or 'none'}.",
            "",
            "| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |",
            "|---|---|---|---|---|---|",
        ]
        for fname in files:
            e = results["files"][fname]
            u, f = e.get("upstream", {}), e.get("fork", {})
            ratio = e.get("fork_over_upstream_median")
            lines.append(
                f"| {fname} | {u.get('median_ms')} | {f.get('median_ms')} | "
                f"{ratio} | {u.get('rss_median_kb')} | {f.get('rss_median_kb')} |"
            )
        lines.append("")
        with open(os.path.join(args.out, "summary.md"), "w", encoding="utf-8") as fh:
            fh.write("\n".join(lines))
        print(f"wrote {args.out}/results.json and summary.md")
        return 1 if failures else 0
    finally:
        if lock_fh is not None:
            fcntl.flock(lock_fh.fileno(), fcntl.LOCK_UN)
            lock_fh.close()


if __name__ == "__main__":
    sys.exit(main())
