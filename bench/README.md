# Benchmark and fidelity harness

This directory holds the comparison between the upstream resvg CLI and this fork.
The fork replaces the tiny-skia backend with risco.
usvg parsing and rustybuzz text shaping stay unchanged.
Filters run as passes over the risco surface.

Results are raw files under `results/`.
This file explains how the numbers are produced.
Read the caveats before quoting a number.

## Layout

- `gen_corpus.py` writes a deterministic SVG corpus. One seed, byte-identical output.
- `bench.py` times both CLI binaries on the same corpus. It records wall time and peak RSS per run.
- `fidelity.py` compares rendered output with the upstream visual test references. It also parses cargo test output for the integration suite.
- `corpus-generated/` is generated output. It is not committed. Regenerate it with the command below.
- `results/` holds committed raw results, one folder per run.

## Corpus

The corpus covers four required shapes plus one stroke case.

| file | category | notes |
|---|---|---|
| `icon-small.svg` | small icons | 48 by 48, a few shapes |
| `icon-medium.svg` | small icons | 256 by 256, 240 shapes |
| `large-illustration.svg` | large illustration | 2000 by 1500, layered paths and blobs |
| `gradient-filter.svg` | gradient/filter heavy | gradients, pattern, blur, drop shadow, turbulence, clip, mask |
| `text-heavy.svg` | text heavy | repeated text lines in three generic families, plus text on a path |
| `strokes.svg` | strokes and dashes | 420 stroked paths with varied caps, joins, and dashes |

Text rendering depends on fonts installed on the machine.
The generic family names keep the corpus portable.
Timing for the text case still measures each binary on the same input.

## Reproduce

Build both binaries with the same profile on the same machine.

```sh
cargo build --release -p resvg --bin resvg   # in the upstream checkout
cargo build --release -p resvg --bin resvg   # in this fork
```

Point `--upstream` and `--fork` at the two resulting binaries.
Record the commit for each binary with `--upstream-commit` and `--fork-commit`.
The script stores binary size, stripped size, and sha256 for each binary.

Generate the corpus and run the timing comparison.

```sh
python3 bench/gen_corpus.py bench/corpus-generated
python3 bench/bench.py \
  --upstream /path/to/upstream-resvg --fork /path/to/fork-resvg \
  --upstream-commit <sha> --fork-commit <sha> \
  --corpus bench/corpus-generated --out bench/results/<run-name>
```

Defaults are 5 timed reps and 1 warmup rep per file.
Rep order alternates between the two binaries to reduce order bias.
Pass `--max-load1 <cpus>` to refuse a contended run.
The script checks the 1 minute load average after taking the lock and before measuring.
A contended run still records useful noise data.
It does not prove an A/B difference.
Wall time comes from a monotonic clock around the child process.
Peak RSS comes from `wait4` rusage for that child. Units are KiB on Linux.

Serialize bench runs on a shared machine.
Use the exclusive bench lock when the machine provides one.
On the measurement workbox used for the first runs, no `t3-lock` binary was on PATH and no lock tool was in the agent tool catalog on 2026-12-23.
Both were checked before measuring.
`bench.py` therefore takes an exclusive `flock` on `/tmp/opencode/bench.lock` when that directory exists.
Pass `--lock-file` to use another path.
A run records the 1 minute load average and any concurrent cargo or rustc processes at start.
Do not run two bench runs at the same time on one machine.
Concurrent builds pollute wall times.
The A/A calibration run in `results/` shows the noise floor under the load recorded there.
Treat A/B differences smaller than that noise band as unproven on that machine at that time.

## Fidelity

The upstream visual suite lives in `crates/resvg/tests/tests/`.
It holds about 1850 SVG and reference PNG pairs in seven categories.
Categories are filters, masking, paint-servers, painting, shapes, structure, and text.
The integration harness renders at width 300.
A pixel differs when any channel differs by more than 1.
Pixels with alpha 0 on both sides never differ.
A test passes only when the differing pixel count is zero.

The authoritative pass count comes from the cargo integration suite in the fork tree.

```sh
cargo test -p resvg --test integration --release 2>&1 | tee suite.log
python3 bench/fidelity.py parse-cargo --log suite.log \
  --binary-commit <fork-sha> --out bench/results/<run-name>/cargo-suite.json
```

The CLI pixel comparison is a second view.
It renders the same Normal mode tests through the CLI at width 300.
It loads only the fonts in `crates/resvg/tests/fonts`.
It sets the same family names the integration harness sets.
System fonts stay disabled.

```sh
python3 bench/fidelity.py cli --bin /path/to/fork-resvg \
  --tests-dir crates/resvg/tests --binary-commit <fork-sha> \
  --out bench/results/<run-name>/fidelity-fork.json
```

The CLI view has known limits.
CLI defaults can differ from harness defaults in edge cases.
PNG encoding can differ between backends even when pixels match upstream rules.
Run the CLI view for the upstream binary as a calibration baseline.
Differences between the two CLI views carry more weight than the raw fail count of one view.
Pixel stats use mean absolute difference over all four channels and the maximum channel difference.
Category means average the per-file means with equal weight per file.

## Current numbers

Results land in `results/` as they are measured.
Update this section from the newest committed run.
Report losses with the same prominence as wins.
Note the exact commits behind each number.
A number without a commit pair is not comparable.
