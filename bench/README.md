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
| `text-heavy-real.svg` | text heavy | same layout and words with the Noto families named in `crates/resvg/tests/fonts` |
| `strokes.svg` | strokes and dashes | 420 stroked paths with varied caps, joins, and dashes |

Text rendering depends on fonts installed on the machine.
The generic family names keep the corpus portable.
Timing for the text case still measures each binary on the same input.
On a machine without Arial, Times New Roman and Courier New the generic
file renders no glyphs at all. Both binaries then drop all 17 text
elements with layout warnings and the file measures parsing and the
background rect only.
The real file names Noto Sans, Noto Serif and Noto Mono instead.
Pass the bundled test fonts to both binaries so the glyphs render on
any machine:

```sh
--cli-arg=--skip-system-fonts --cli-arg=--use-fonts-dir --cli-arg=crates/resvg/tests/fonts
```

`bench.py` records the CLI args in its results file.
`bench/glyph_check.py` proves the glyphs rasterize by counting ink
pixels against the corner background pixel and text characters in the
SVG. The text front subsection near the end of this file records the
proof numbers for the measured runs.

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
The final runs below used 7 timed reps and 2 warmup reps per file.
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

### Final runs

The final runs used the same corpus and method on 2026-12-23.
Upstream is commit `d08bae066591076d8a77abf5b834ad19b91ea9c2`, also the upstream main head on that date.
It was built with rustc 1.100.1 from the 1.100.1 toolchain.
The fork binary is commit `de4a9a1071e8c365eaa05d99d3ac55bd049bac3f`.
It was built with rustc 1.102.0-nightly from the pinned nightly-2026-11-13 toolchain in `rust-toolchain.toml`.
Both binaries used `cargo build --release -p resvg --bin resvg` on this machine.
Upstream binary size is 5,261,768 bytes, stripped size 3,937,992 bytes, sha256 `5dc406a3e048db401b818c09cf1f40e14ca089dd89359f438945d6b0410535e2`.
Fork binary size is 5,571,872 bytes, stripped size 4,200,104 bytes, sha256 `7fd96186c968b712762f281f86616498b1ac309b123f4458370f31217fb7ef2e`.
The stripped fork binary is 262,112 bytes larger, a 6.7 percent increase.
No `t3-lock` binary was on PATH or in `~/.local/bin` when these runs were measured.
`bench.py` took its flock on `/tmp/opencode/bench.lock` and each accepted run passed the `--max-load1 2` check after taking the lock and before measuring.
The concurrent build process list recorded at the start of each run is empty.
The load value stored in `results.json` is sampled when the results file is written, after measuring.

The calibration run in `results/2026-12-23-final-aa/` used the upstream binary in both slots.
Median wall time ratios between slots ranged from 0.8983 to 1.0631 across the six files.
Read that range as the noise band for the A/B run below.
A fork to upstream ratio inside 0.90 to 1.06 is not proof on this machine.

The main A/B run is in `results/2026-12-23-final-ab-3/`.
It used 7 timed reps and 2 warmup reps per file.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 271.9 | 376.5 | 1.3846 | 16,292 | 16,956 |
| icon-medium.svg | 10.2 | 10.3 | 1.0053 | 11,480 | 11,480 |
| icon-small.svg | 3.9 | 3.9 | 1.0034 | 11,488 | 11,484 |
| large-illustration.svg | 385.8 | 558.9 | 1.4488 | 30,368 | 31,408 |
| strokes.svg | 262.7 | 205.3 | 0.7816 | 14,548 | 15,436 |
| text-heavy.svg | 38.4 | 45.6 | 1.1878 | 19,364 | 19,532 |

The corpus total of the per-file medians is 972.9 ms upstream and 1,200.5 ms for the fork, a ratio of 1.2340.
The highest median RSS over the corpus is 30,368 KiB upstream and 31,408 KiB for the fork, both on `large-illustration.svg`.
Outside the calibration band, the fork is slower on gradient-filter, large-illustration and text-heavy, and faster on strokes.
The icon files sit inside the band in every run.

Two repeat A/B runs sit in `results/2026-12-23-final-ab/` and `results/2026-12-23-final-ab-2/`.
Absolute times rose under contention from other work on the machine, while the guard still passed at the start of each run.
Per-file ratios in those runs were 1.5318 and 1.6349 on gradient-filter, 1.6212 and 1.4015 on large-illustration, 0.7702 and 0.8732 on strokes, 1.1735 and 1.0147 on text-heavy, and 0.9548 to 1.0018 on the icon files.
The direction agrees with the main run on every file except text-heavy in the second repeat, where the ratio sits inside the calibration band.
Corpus total ratios in the repeat runs are 1.3875 and 1.3079.
Peak median RSS in the repeat runs is 30,360 KiB and 30,376 KiB upstream, against 31,364 KiB and 31,408 KiB for the fork.

The commands behind the final runs were these:

```sh
python3 bench/bench.py \
  --upstream /path/to/upstream-resvg --fork /path/to/upstream-resvg \
  --upstream-commit d08bae066591076d8a77abf5b834ad19b91ea9c2 \
  --fork-commit d08bae066591076d8a77abf5b834ad19b91ea9c2 \
  --reps 7 --warmup 2 --max-load1 2 \
  --corpus bench/corpus-generated --out bench/results/2026-12-23-final-aa
python3 bench/bench.py \
  --upstream /path/to/upstream-resvg --fork /path/to/fork-resvg \
  --upstream-commit d08bae066591076d8a77abf5b834ad19b91ea9c2 \
  --fork-commit de4a9a1071e8c365eaa05d99d3ac55bd049bac3f \
  --reps 7 --warmup 2 --max-load1 2 \
  --corpus bench/corpus-generated --out bench/results/2026-12-23-final-ab-3
```

The repeat runs used the same command with different output folders.

### Gradient front runs

These runs measure the gradient-filter front on top of the final runs
above. The fork binary is commit `41cc70e860763c068b80b0f0abb289abbbc27558`.
That head holds two commits from this front, `e7f3cec3` (pad gradient
span fills) and `41cc70e8` (normal layer compositing), rebased onto
`7ee2a304` from a sibling front. Upstream is commit
`d08bae066591076d8a77abf5b834ad19b91ea9c2` as above. Both binaries were
built with `cargo build --release -p resvg --bin resvg` on this machine.
The stripped fork binary is 4,200,104 bytes, the same byte count as at
`de4a9a10`. The unstripped fork binary is 5,591,792 bytes. Upstream sizes
are unchanged from the final runs.
No `t3-lock` binary was on PATH for these runs either. `bench.py` took
its flock on `/tmp/opencode/bench.lock` and each run passed the
`--max-load1 2` check after taking the lock and before measuring. The
recorded concurrent build list at the start of each run is empty. The
load value stored in `results.json` is sampled when the results file is
written, after measuring.

The A/B run is in `results/2026-12-23-gradient-ab-1/`. It used 7 timed
reps and 2 warmup reps per file.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 284.2 | 344.6 | 1.2125 | 16,292 | 16,964 |
| icon-medium.svg | 11.7 | 11.6 | 0.9884 | 11,396 | 11,396 |
| icon-small.svg | 5.0 | 4.5 | 0.8968 | 11,404 | 11,400 |
| large-illustration.svg | 387.4 | 454.2 | 1.1724 | 30,304 | 31,448 |
| strokes.svg | 262.8 | 184.3 | 0.7015 | 14,544 | 15,616 |
| text-heavy.svg | 38.3 | 46.8 | 1.2214 | 19,364 | 19,532 |

The corpus total of the per-file medians is 989.5 ms upstream and
1,046.1 ms for the fork, a ratio of 1.0572. The final run above measured
1.2340 at older commits. The gradient-filter ratio there was 1.3846
against 1.2125 here. Upstream medians moved between the two runs, so
compare ratios across runs and read the per-file table inside this run
for the current state. The large-illustration and strokes ratios also
moved. Commit `7ee2a304` from the sibling front is part of this head and
this front did not isolate its share on those files.
Peak median RSS over the corpus is 31,448 KiB for the fork on
large-illustration, against 31,408 KiB in the final run. On
gradient-filter the fork peak is 16,964 KiB, against 16,956 KiB in the
final run. Both differences sit inside run-to-run RSS noise.

The calibration run in `results/2026-12-23-gradient-aa-1/` used the
upstream binary in both slots, with the same rep counts. Load rose while
it measured, and absolute times in that run sit well above the A/B run.
Treat its band with care. Slot ratios there are 0.9675 on
gradient-filter, 1.0217 on icon-medium, 1.2916 on icon-small, 1.1219 on
large-illustration, 0.9911 on strokes and 0.9138 on text-heavy. The
icon-small ratio comes from medians near 5 ms, where small absolute
changes move the ratio a lot.

Instruction counts for `gradient-filter.svg` come from callgrind Ir on
one render per binary. Ir counts executed instructions and does not
depend on machine load. The fork binary at `c4d455f` executed
2,020,735,313 Ir. Upstream executed 1,349,583,177 Ir. The fork binary at
`41cc70e8` executed 1,622,914,030 Ir, which is 397,821,283 fewer
instructions than the fork at `c4d455f`. The gradient span commit
without the compositing commit executed 1,804,967,638 Ir, measured
before the rebase onto `7ee2a304`. One render of the baseline
`c4d455f` binary
also matched these counts through `perf stat` instructions within
0.01 percent.
Before this front, the largest fork-only Ir costs on this file were
`blend_pixel` at 222,782,160 and the pad gradient sampling calls at
about 426,000,000 combined (`LowpSink::put`, both `ramp_float` clones,
`sample_lowp_bytes`, `sample_straight_float`, `radial_t_value` and the
lowp sweep). PNG compression cost 794,122,943 Ir in the fork and
794,095,965 Ir in upstream, so that part is shared. The filtra kernels
also match upstream to the instruction. After this front, the gradient
span, its blend helper and the lowp sweep total about 210,000,000 Ir,
and `blend_pixel` no longer appears among the top costs because normal
compositing runs in the specialized loop. Pattern sampling stays the
largest remaining fork-only cost on this file at about 285,000,000 Ir
across the sampled sink and tile sampling. This front did not change
pattern or image sampling.

The cargo integration suite at `41cc70e8` passed 1859 tests and failed
0 in strict mode. `known-diffs.txt` is empty and unchanged. A separate
check rendered all 1850 suite SVGs and all six corpus files through the
CLI at width 300 with the baseline fork binary at `c4d455f` and with the
binary at `41cc70e8`, with the same font arguments. Every PNG file and
exit code matched byte for byte.

The commands behind these runs were these:

```sh
python3 bench/bench.py \
  --upstream /path/to/upstream-resvg --fork /path/to/upstream-resvg \
  --upstream-commit d08bae066591076d8a77abf5b834ad19b91ea9c2 \
  --fork-commit d08bae066591076d8a77abf5b834ad19b91ea9c2 \
  --reps 7 --warmup 2 --max-load1 2 \
  --corpus bench/corpus-generated --out bench/results/2026-12-23-gradient-aa-1
python3 bench/bench.py \
  --upstream /path/to/upstream-resvg --fork /path/to/fork-resvg \
  --upstream-commit d08bae066591076d8a77abf5b834ad19b91ea9c2 \
  --fork-commit 41cc70e860763c068b80b0f0abb289abbbc27558 \
  --reps 7 --warmup 2 --max-load1 2 \
  --corpus bench/corpus-generated --out bench/results/2026-12-23-gradient-ab-1
```

### Large illustration front runs

These runs measure the large-illustration front. The fork binary is
commit `9a79c953ed938ad2f6e7af35d2f33aa9344969d1`. That head holds
this front commit `9a79c953` on top of `8d58f3fb`, which records the
gradient front runs above. The code in the binary is the same as at
`347d846d`, the parent before the rebase onto `8d58f3fb`, because that
commit only changes `README.md` and `bench/`. Upstream is commit
`d08bae066591076d8a77abf5b834ad19b91ea9c2`. Both binaries were built
with `cargo build --release -p resvg --bin resvg` on this machine.
The stripped fork binary is 4,200,104 bytes, the same byte count as
at `de4a9a10` and at `41cc70e8`. The unstripped fork binary is
5,574,160 bytes. Upstream sizes are unchanged from the final runs.
No `t3-lock` binary was on PATH for these runs either. `bench.py`
took its flock on `/tmp/opencode/bench.lock` and each run passed the
`--max-load1 2` check after taking the lock and before measuring. The
recorded concurrent build list at the start of each run is empty.
Several attempts before the first accepted run were refused by the
load guard while other fronts worked on the same machine. The load
value stored in `results.json` is sampled when the results file is
written, after measuring.

The two A/B runs used 7 timed reps and 2 warmup reps per file.

Run 1 is in `results/2026-12-23-large-span-ab/`.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 277.4 | 329.2 | 1.1867 | 16,292 | 16,960 |
| icon-medium.svg | 11.3 | 9.3 | 0.8238 | 11,400 | 11,400 |
| icon-small.svg | 3.9 | 3.9 | 1.0054 | 11,412 | 11,408 |
| large-illustration.svg | 384.1 | 389.2 | 1.0134 | 30,304 | 31,448 |
| strokes.svg | 262.6 | 174.7 | 0.6651 | 14,052 | 15,484 |
| text-heavy.svg | 50.0 | 52.7 | 1.0546 | 19,364 | 19,660 |

Run 2 is in `results/2026-12-23-large-span-ab-2/`.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 284.1 | 333.2 | 1.1728 | 16,292 | 16,964 |
| icon-medium.svg | 10.6 | 9.5 | 0.8956 | 11,396 | 11,396 |
| icon-small.svg | 3.9 | 3.9 | 1.0152 | 11,412 | 11,408 |
| large-illustration.svg | 382.9 | 394.3 | 1.0298 | 30,304 | 31,452 |
| strokes.svg | 266.4 | 172.7 | 0.6485 | 14,048 | 15,492 |
| text-heavy.svg | 38.7 | 42.8 | 1.1038 | 19,364 | 19,660 |

The corpus total of the per-file medians is 989.2 ms upstream and
959.0 ms for the fork in run 1, and 986.7 ms against 956.5 ms in
run 2. Both ratios are 0.9694. On large-illustration the ratio was
1.4488 in the final run and 1.1724 at `41cc70e8` in the gradient
front run. It is 1.0134 and 1.0298 in these runs. Both sit inside
the final A/A calibration band of 0.8983 to 1.0631, so this file no
longer proves a fork loss on this machine. Gradient-filter stays
outside the band in both runs (1.1867 and 1.1728 here, 1.2125 at
`41cc70e8`). Strokes stays faster than upstream in both runs.
Text-heavy is 1.0546 in run 1 and 1.1038 in run 2. Its reps spread
wider than the other files in run 1, where both binaries took longer
absolute times than in run 2, so read that file with care. Icon-medium
is faster than upstream in both runs at medians near 10 ms, where
small absolute changes move the ratio a lot. Peak median RSS over
the corpus is 31,448 KiB and 31,452 KiB for the fork on
large-illustration, against 31,408 KiB in the final run. Upstream
peaks at 30,304 KiB in both runs. The fork peak sits about 40 KiB
above the final run value on a 31 MiB peak.

Callgrind Ir on one large-illustration render counts
3,554,325,087 instructions for the fork at `c4d455f`, 2,028,858,800
for upstream, and 1,905,729,658 at `9a79c953`. Ir counts executed
instructions and does not depend on machine load. At `c4d455f` the
largest fork costs were `blend_pixel` at 1,439,813,416 Ir (40.51
percent), the solid fill sweep at 403,817,222 Ir, `LowpSink::put` at
240,868,767 Ir, and `sample_lowp_bytes` at 321,059,991 Ir across its
two clones. PNG compression costs 758,828,039 Ir in the fork at
`c4d455f` and in upstream, so that part is shared. Renders with parts
of the file removed split the `blend_pixel` total. The sky and sun
gradients alone give 1,269,838,757 Ir in total. Adding the six
translucent layers brings `blend_pixel` to 1,328,236,492 Ir. Adding
the 900 small shapes instead brings it to 111,576,924 Ir. The solid
sweep splits the same way, 336,221,822 Ir for the layers and
67,595,339 Ir for the small shapes. At `9a79c953` the specialized
normal composite loop costs 407,480,512 Ir and the solid sweep costs
156,056,102 Ir. The lowp span path, its blend helper, and the lowp
sweep together cost about 344,000,000 Ir, against about 655,000,000
Ir for `put`, the sampling calls, and the sweep at `c4d455f`. The
sampling arithmetic in `paint.rs` belongs to the gradient front and
this front did not change it. This front kept the compositing
specialization from `41cc70e8` after a rebase instead of carrying a
duplicate copy of the same loop. Its own commit adds the solid span
fast path, the coverage-255 fallback for lowp paints without a span
form, slice saturating adds in the supersampler interior, span
pairing without a per-subrow allocation, and an inlined lowp straight
sample helper. Fork renders under callgrind differ from native
renders in some pixels already at `c4d455f`, so Ir here is an
instruction count only. Native renders were checked byte for byte
separately.

The cargo integration suite at this head passed 1859 tests and
failed 0 in strict mode. `known-diffs.txt` is empty and unchanged.
Native CLI renders of all six corpus files at this head match the
fork binary at `c4d455f` byte for byte. The strict run was taken on
the same code tree before the rebase onto `8d58f3fb`. That commit
changes only `README.md` and `bench/`, and the rebuilt binary at
`9a79c953` has the same sha256 as the binary built for the strict
run code, `9fff4141ca5e575bc8d3e4ac28338edbde217bcf0f4463fc1a3fd39e5e908712`.

The commands behind these runs were these:

```sh
python3 bench/bench.py \
  --upstream /path/to/upstream-resvg --fork /path/to/fork-resvg \
  --upstream-commit d08bae066591076d8a77abf5b834ad19b91ea9c2 \
  --fork-commit 9a79c953ed938ad2f6e7af35d2f33aa9344969d1 \
  --reps 7 --warmup 2 --max-load1 2 \
  --corpus bench/corpus-generated --out bench/results/2026-12-23-large-span-ab
python3 bench/bench.py \
  --upstream /path/to/upstream-resvg --fork /path/to/fork-resvg \
  --upstream-commit d08bae066591076d8a77abf5b834ad19b91ea9c2 \
  --fork-commit 9a79c953ed938ad2f6e7af35d2f33aa9344969d1 \
  --reps 7 --warmup 2 --max-load1 2 \
  --corpus bench/corpus-generated --out bench/results/2026-12-23-large-span-ab-2
```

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

### A/B runs

The final A/B runs above used this harness at the commits named there.
To rerun the comparison, build upstream and fork binaries with `cargo build --release`.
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

### Text fusion runs at `7ee2a304`

Commit `7ee2a3045136833b342dc01b367d54db2993336c` fuses curve subdivision
point emission in `crates/resvg/src/flatten.rs`. The README subsection
"Fused curve subdivision in glyph fills" describes the change. Builds for
these runs used `cargo build --release` in fresh target directories with
`CARGO_INCREMENTAL=0`. The mbx cargo wrapper otherwise compiles changed
crates incrementally, and incremental release code on this machine leaves
`SolidSink::put` out of line for about 67M extra Ir on the diagnostic file
(601,726,022 Ir for unchanged code compiled incrementally, against
534,468,702 Ir for a whitespace-only change compiled with incremental
off). Fork binary at `7ee2a304` is 5,571,808 bytes unstripped and 4,200,104
bytes stripped, sha256
`c0705e0054275f6f94762ea83011e9c78af524ff4b9db424d402935a8078d5c5`.
Upstream at `d08bae06` rebuilt the same way keeps sha256
`5dc406a3e048db401b818c09cf1f40e14ca089dd89359f438945d6b0410535e2`,
5,261,768 bytes unstripped and 3,937,992 bytes stripped.

The corpus `text-heavy.svg` renders no glyphs on this machine. Fontdb maps
the generic families to Arial, Times New Roman and Courier New and none of
those fonts is installed. Both binaries drop all 17 text elements with the
same warnings and produce byte-identical PNGs. The diagnostic file
`glyph-diag.svg` keeps the same words and sizes and names DejaVu Sans,
DejaVu Serif and DejaVu Sans Mono instead. Both binaries again produce
byte-identical PNGs on it. The diagnostic file is a profiling input only.
It is not part of the corpus.

Callgrind Ir totals come from single runs of
`valgrind --tool=callgrind` on each binary. Ir counts executed
instructions and does not depend on load.

| file | upstream Ir | fork `de4a9a10` Ir | fork `7ee2a304` Ir | fork `41cc70e8` Ir | fork `9a79c953` Ir |
|---|---|---|---|---|---|
| text-heavy.svg (corpus) | 216,176,202 | 264,465,645 | 264,460,759 | 266,585,956 | 221,491,184 |
| glyph-diag.svg (diagnostic) | 457,430,277 | 534,543,868 | 526,400,302 | 532,027,456 | 478,216,561 |

Sibling commits landed on top of `7ee2a304` before these runs were
finalized. `e7f3cec3` fills pad gradient spans from a row slice in
`paint.rs` and `raster.rs`. `41cc70e8` specializes normal layer
compositing in `surface.rs`. `9a79c953` fast-paths fully covered spans
in the solid and lowp fill sinks in `raster.rs`. The `9a79c953` fork
binary is 5,574,160 bytes unstripped and 4,200,104 bytes stripped,
sha256 `9fff4141ca5e575bc8d3e4ac28338edbde217bcf0f4463fc1a3fd39e5e908712`,
built with the direct nightly-2026-11-13 toolchain binaries. PNG output
at `9a79c953` stays byte-identical to the `de4a9a10` outputs on every
corpus file and on the diagnostic file. Sweep self cost on the
diagnostic file grows from 107,347,867 Ir at `7ee2a304` to 111,339,683
Ir at `41cc70e8`, then falls to 50,036,269 Ir at `9a79c953`. Flatten
self costs match between the fused builds to within a few hundred Ir
(2,980,855 Ir at `9a79c953` against 2,981,239 Ir at `7ee2a304`), so the
grow-back and the later fall sit in the scan converter changes, not in
subdivision.

The diagnostic fork delta is 8,143,566 Ir (1.52 percent). A whitespace-only
rebuild at `de4a9a10` measured 534,468,702 Ir on the same file, so build
layout variation alone accounts for 75,166 Ir. PNG deflate on the
diagnostic file takes 258,654,404 Ir in every binary. Allocator self costs
fall in the fused build. `_int_free` goes from 6,839,509 Ir to 4,794,723
Ir and `_int_realloc` from 1,738,937 Ir to 604,716 Ir.

The corpus fork delta is 4,886 Ir. No glyph subdivision runs on that file
here. Its 48,289,443 Ir fork excess over upstream sits in the scan
converter and encode paths. On that file fork `sweep` self cost is
62,328,903 Ir for the 1600 by 1200 background rect. Upstream spends
1,000,800 Ir in `blit_rect`, 719,874 Ir in `SuperBlitter::blit_h` and
446,607 Ir in `fill_path_impl` there, then 24,960,007 Ir in
`take_demultiplied`. Fork `encode_png` takes 11,520,042 Ir. Deflate takes
156,521,953 Ir in both binaries on that file.

On the diagnostic file fork `sweep` self cost is 107,347,867 Ir, its
supersampled sorts take about 17M Ir and `spans` takes 5,026,654 Ir.
Upstream fill stages on the same file are `fill_path_impl` at 21,679,842
Ir, `SuperBlitter::blit_h` at 13,999,567 Ir, `AlphaRuns::break_run` at
9,939,856 Ir plus 2,531,989 Ir in its second clone, lowp `load_dst_tail`
at 16,408,080 Ir, lowp `start` at 4,343,848 Ir, lowp `store_tail` at
2,670,552 Ir plus 1,507,416 Ir, `uniform_color` at 1,435,707 Ir,
`blit_anti_h` at 3,922,173 Ir and edge sorts at about 6.6M Ir. Report for
the scan converter scope, with no edits made there in this change:

- `sweep` at `crates/resvg/src/raster.rs:1109` builds an f64 `Edge` vec
  and runs a bounds pass over every point for every fill. Supersampled
  and center modes then rebuild their own segment vecs from the same
  points (`fill_supersampled` at line 492, `fill_center` at line 649),
  so the Edge vec is discarded work in those modes.
- `fill_supersampled` allocates a zeroed alpha vec sized to the fill
  bounds on every call (line 550) and sorts the active edge set on every
  subrow (line 583).
- `SolidSink::span` at line 377 called `put` (line 340) once per covered
  pixel, full coverage runs included, at `de4a9a10` through `41cc70e8`.
  `put` recomputes the pixel index with checked multiplies and runs
  div255 blending per pixel. Commit `9a79c953` fast-paths fully covered
  spans in the solid and lowp sinks. Corpus sweep self cost falls from
  62,328,903 Ir to 18,454,409 Ir with that commit. The first two bullets
  still describe open costs at `9a79c953`.

Wall runs at `9a79c953` passed the `--max-load1 2` gate. The load1 fields
in the results files are 1.48 (corpus) and 1.36 (diagnostic), with no
concurrent cargo or rustc processes recorded at either start. The gated
corpus run sits in `results/2026-12-23-text-fusion-ab/` (7 reps, 2
warmup). Its per-file medians sum to 971.3 ms upstream and 958.8 ms fork
(ratio 0.9871). The recorded quiet run at `de4a9a10` sums to 972.9 ms and
1200.5 ms (ratio 1.2340). Most of that corpus change comes from the
sibling commits named above. Text-heavy medians in the gated run are
38.3 ms upstream and 43.6 ms fork (ratio 1.1405), against 38.4 ms and
45.6 ms (ratio 1.1878) recorded. Gated runs at `7ee2a304` and `41cc70e8`
read 1.1549 and 1.1733 on the same file. The gated diagnostic run sits
in `results/2026-12-23-text-fusion-diag/` (15 reps, 3 warmup). Its
medians are 86.2 ms upstream and 91.7 ms fork (ratio 1.0643). The Ir
tables carry the before and after fork claims for subdivision. Peak RSS
in the gated corpus run is 30,308 KiB upstream and 31,444 KiB fork, both
on `large-illustration.svg`. Recorded quiet peaks are 30,368 KiB and
31,408 KiB. Text-heavy RSS medians in the gated run are 19,364 KiB
upstream and 19,660 KiB fork.

Strict suite passes 1859 of 1859 tests at `7ee2a304`, at `41cc70e8` and
at `9a79c953` with `RESVG_STRICT_DIFFS=1 cargo test --release --test
integration`. `known-diffs.txt` stays empty at all three commits.

Binary size attribution comes from `nm -S -C` on the unstripped binaries
at `9a79c953` and upstream `d08bae06`. The fork `resvg` crate holds
208,244 bytes of function symbols against 41,024 bytes upstream. Fork
modules are raster at 58,804 bytes (four `sweep` instantiations of about
10K each), curve_stroke at 44,592 bytes, flatten at 20,388 bytes (360
bytes under the pre-fusion flatten module measured at `7ee2a304`), paint
at 13,780 bytes and image at 16,420 bytes.
Risco holds 74,372 bytes in total and replaces tiny-skia at 134,132 bytes
plus tiny-skia-path at 46,640 bytes. The `core` namespace holds 519,128
bytes in the fork against 365,512 bytes upstream. `core::slice` alone
holds 257,068 bytes in the fork, mostly sort instantiations from fork
call sites. Usvg holds 370,848 bytes in the fork against 311,060 bytes
upstream. The fusion change itself keeps the stripped fork size at
4,200,104 bytes at `7ee2a304`, `41cc70e8` and `9a79c953`. No other size
cut landed in this scope. The four sweep copies belong to the scan
converter scope above.

### Text front runs with real glyphs

The corpus file `text-heavy.svg` renders no glyphs on this machine.
Both binaries drop all 17 text elements with layout warnings. The
render has zero ink pixels by the corner pixel rule in
`bench/glyph_check.py`. The corpus now also carries
`text-heavy-real.svg` with the same words, sizes and layout. It names
Noto Sans, Noto Serif and Noto Mono from `crates/resvg/tests/fonts`.
Both binaries receive `--skip-system-fonts` and `--use-fonts-dir` for
that directory through `--cli-arg` in these runs. The real file
renders with no layout warnings. It has 1,132 non-space text
characters and 144,946 ink pixels. Fork and upstream PNG output is
byte-identical on the file at sha256
`f0e4e871b5363b46c13ad577f595c29476869a0bded3cc50cb58e7b885241bd9`.

Usvg flattens text into one path per run, and both backends fill that
path per run. Upstream tiny-skia 0.12 builds edges on every fill call
and holds no glyph cache. The fork does the same per run. A glyph
cache keyed on exact device outlines would mostly miss on fractional
advances, and flattening itself costs only about 3.4M Ir of self time
on this file, so no cache landed in this scope.

Callgrind Ir totals come from single renders of
`text-heavy-real.svg` with the bundled fonts. Ir does not depend on
machine load. The fork commits in order are the edge-copy commit (no discarded
Edge vec or intersection copy), `c1d0bf82` (active edges stay sorted
across subrows) and `eb28641b` (counting sort on activation subrow).
The counting sort commit was measured on its parent tree before the
rebase onto `a9072dcb`. The stored binary at `eb28641b` and the final
head at `03275f26` include sibling commits named in the main README.

| binary | total Ir |
|---|---|
| upstream `d08bae06` | 460,755,443 |
| fork `9a79c953` | 482,061,081 |
| fork edge-copy commit | 476,496,737 |
| fork `c1d0bf82` | 468,675,991 |
| fork counting sort tree | 464,740,627 |
| fork `eb28641b` | 463,769,108 |
| fork `03275f26` | 464,370,104 |

PNG deflate, filtering and adler take 304,987,622 Ir in every binary.
Fork `encode_png` takes 11,520,042 Ir against 24,960,007 Ir in
upstream `take_demultiplied`. At `9a79c953` the largest fork costs on
this file were `sweep` self time at 51,517,602 Ir and stable sort
helpers at about 25M Ir across the per-subrow sorts. An instrumented
build counted 7,029 per-subrow sorts on this file. The background
rect accounts for 4,818 of them at 2 edges. Text lines account for the
rest at 30 to over 100 edges per subrow. The maintained active set
removes the per-subrow sorts. The counting sort removes the remaining
per-fill activation sort on small top ranges. Per-fill allocation and
`memmove` shifts in the active list remain the largest fork-only
costs after these changes. At the final head the fork excess over
upstream is 3,614,661 Ir. That sits inside the final A/A calibration
band of 0.8983 to 1.0631 read as a wall time band, and the Ir totals
themselves carry no load noise.

Discarded candidates on this file follow. A stable insertion sort
for active sets up to 32 edges counts 476,725,611 Ir against
476,496,737 Ir at its parent, a rise of 228,874 Ir. Copy-shift
insertion passes and bubble insertion for new edges count
488,208,417 Ir against 468,675,991 Ir at the maintained active set
commit, a rise of 19,532,426 Ir. Bounds-checked per-element copies
lose to bulk `memmove` shifts at these active set sizes.

Guard runs at the counting sort tree count 1,887,182,754 Ir on
`large-illustration.svg` against 1,905,680,300 Ir for the fork at
`9a79c953` in the same session, and 1,567,310,237 Ir on
`gradient-filter.svg` against 1,572,168,885 Ir. PNG output matches
the baseline fork binary on both files. Renders of all seven corpus
files at `03275f26` match the `9a79c953` fork binary byte for byte
with the bundled font arguments.

The strict integration suite passes 1859 of 1859 tests at the final
code head with `RESVG_STRICT_DIFFS=1 cargo test --release --test
integration`. `known-diffs.txt` stays empty.

The gated wall run sits in `results/2026-12-23-text-ab-1/`. It used
upstream at `d08bae06` and the fork at
`03275f26276dcf9edd17571f29ed52a1f976de42`, with 7 timed reps and 2
warmup reps per file under `--max-load1 2`. Both binaries received
the bundled font arguments recorded in the results file. Two earlier
attempts were refused at load1 3.99 and 3.18. The accepted run
passed the gate at load1 1.71 after taking the flock. Its results
file records concurrent cargo and rustc processes at the start from
other fronts on the same machine, and absolute times sit above the
quietest recorded runs. Read the ratios with that caveat.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 407.861 | 490.549 | 1.2027 | 16,292 | 16,420 |
| icon-medium.svg | 21.591 | 18.781 | 0.8699 | 11,652 | 11,652 |
| icon-small.svg | 10.881 | 11.496 | 1.0565 | 11,476 | 11,476 |
| large-illustration.svg | 481.136 | 519.147 | 1.0790 | 30,296 | 26,072 |
| strokes.svg | 332.389 | 201.481 | 0.6062 | 14,072 | 11,672 |
| text-heavy-real.svg | 109.783 | 100.955 | 0.9196 | 23,848 | 16,336 |
| text-heavy.svg | 46.314 | 47.010 | 1.0150 | 19,108 | 11,940 |

On `text-heavy-real.svg` the ratio sits inside the final A/A
calibration band of 0.8983 to 1.0631. The wall run proves neither a
fork win nor a fork loss on the real-glyph file. The Ir table above
carries the comparison that does not depend on load. The corpus
total of the per-file medians is 1,410.0 ms upstream and 1,389.4 ms
for the fork across all seven files. That total mixes the new real
file with the zero-glyph generic file and with files owned by other
fronts, so read the per-file rows instead. Gradient-filter stays
outside the band for the fork in this run. Large-illustration sits
just above the band. Strokes stays faster than upstream. The
stripped fork binary is 4,134,568 bytes in this run against
3,937,992 bytes upstream. The fork binary at `03275f26` includes the
encode commit from the binary size front and the streaming alpha
commits from the RSS front. Their size and RSS shares sit in those
fronts. Peak median RSS over the corpus is 26,072 KiB for the fork
on `large-illustration.svg` against 30,296 KiB upstream in this run.
