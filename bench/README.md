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

The first runs are calibration runs.
Both slots use the same binary.
The binary is upstream resvg at commit `d08bae066591076d8a77abf5b834ad19b91ea9c2`.
It was built with `cargo build --release` on this machine.
Size is 5260848 bytes.
Stripped size is 3937992 bytes.
Sha256 is `a159d3277eebe08c836e54f98b9754a3f7bd77a4bd6332932a0d1538efaf7775`.

Machine facts for these runs.
The machine is aarch64 with 2 CPUs.
Load was high.
The 1 minute load average at bench start was 5.69 in run 1 and 5.50 in run 2.
Other sessions had cargo and rustc processes running at both starts.
The bench lock record is in each `results.json`.
No `t3-lock` tool was available, as described above.
An exclusive `flock` on `/tmp/opencode/bench.lock` serialized the runs.
These runs measure noise. They do not compare backends.

### Bench A/A calibration

Each run used 7 timed reps and 2 warmup reps per file.
Rep order alternated between slots.
Raw samples are in `results/2026-12-23-aa-calibration/results.json`.
The second run is in `results/2026-12-23-aa-calibration-2/results.json`.
The corpus manifest with file hashes sits in each folder.

| file | run 1 median ratio | run 2 median ratio |
|---|---|---|
| gradient-filter.svg | 0.9904 | 1.0309 |
| icon-medium.svg | 1.0443 | 0.9279 |
| icon-small.svg | 1.3250 | 0.9690 |
| large-illustration.svg | 0.5744 | 1.0156 |
| strokes.svg | 0.9277 | 0.8867 |
| text-heavy.svg | 1.0725 | 1.0824 |

Ratios are slot B median over slot A median for the same binary.
Run 1 spans 0.5744 to 1.3250.
Run 2 spans 0.8867 to 1.0824.
The sign of the deviation flips between runs for most files.
Wall time on this loaded machine is noisy at this rep count.
Peak RSS behaved well.
Slot medians differed by at most 20 KiB per file.

Read the table as a noise floor.
An A/B wall time difference inside this band is not proof on this machine under this load.
A fair A/B run needs a quiet machine.
Use `--max-load1 2` with the defaults of 5 reps and 1 warmup.
Use more reps when the machine stays busy.
Report the load average and concurrent builds with every run.

### Fidelity calibration

The cargo integration suite ran in the fork tree.
The tree commit was `e7ed8f6`.
Code under test was still upstream `d08bae0`.
The bench directory was the only addition.
Result is 1859 passed and 0 failed.
Parsed counts sit in `results/2026-12-23-aa-calibration/cargo-suite.json`.
The raw log sits next to it as `cargo-test.log`.

| category | pass | fail |
|---|---|---|
| filters | 418 | 0 |
| masking | 112 | 0 |
| paint-servers | 171 | 0 |
| painting | 327 | 0 |
| shapes | 133 | 0 |
| structure | 268 | 0 |
| text | 416 | 0 |
| extra | 14 | 0 |

The CLI fidelity view rendered 1850 test files at width 300.
Two full runs with the same binary produced identical per-file records.
Both runs pass 1845 files and fail 5 files.
Identical records cover mean diff, max diff, diff pixel count and pass state for every file.
The harness is deterministic.

| category | pass | fail | mean of mean abs diff | max diff |
|---|---|---|---|---|
| filters | 419 | 0 | 0.008726 | 1 |
| masking | 112 | 0 | 0.000192 | 1 |
| paint-servers | 172 | 0 | 0.001197 | 1 |
| painting | 326 | 0 | 0.005302 | 1 |
| shapes | 133 | 0 | 0.000461 | 1 |
| structure | 267 | 5 | 0.098677 | 255 |
| text | 416 | 0 | 0.000069 | 1 |

The 5 CLI failures are baseline CLI behavior at this commit.
They are not backend results.
One failure is `tests/structure/style/universal-selector`.
Its mean abs diff is 26.265289 and its max diff is 255.
Three failures exit with code 1 through the CLI.
They are `negative-size`, `zero-size` and `not-UTF-8-encoding` under `tests/structure/svg/`.
One failure is a size mismatch.
It is `tests/structure/svg/no-size`.

Many passing files show max diff 1 through the CLI.
The harness demultiplies alpha before comparison.
The CLI PNG path rounds differently.
Channel diffs of 1 pass under the upstream rule.

### A/B readiness

The harness is ready for the first risco backend commit.
Build upstream and fork binaries with `cargo build --release`.
Generate the corpus.
Run `bench.py` with both binary paths and both commit ids.
Add `--max-load1 2`.
Run the cargo suite in the fork tree.
Run `fidelity.py cli` for the fork binary.
Compare fork CLI failures against the 5 baseline failures above.
Compare pixel means per category against the table above.
Quote wall time only with its load record.
Quote RSS and binary size from `results.json`.
Report losses with wins.
