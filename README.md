# resvg fork with a risco backend

This fork is based on [linebender/resvg](https://github.com/linebender/resvg).
It replaces the tiny-skia raster backend with [risco](https://github.com/jlucaso1/risco)
in soft CPU mode. The upstream README follows below these notes.
Raw measurement files live in `bench/results/`.
`bench/README.md` gives the full method and its limits.

## What changed

- Raster drawing goes to risco. Shapes, fills, strokes, gradients, patterns,
  images, clips and masks are drawn into a risco RGBA surface.
- Fills use the tiny-skia 4 by 4 supersampling scan converter. Curves are
  subdivided with the tiny-skia forward-difference method and truncated to
  1/256 pixel. Curves that extend past the target bounds are clipped to
  those bounds before subdivision, following the old backend edge
  clipper, so subdivision points on partly outside curves come from the
  clipped control points. Strokes become outlines built in the `resvg`
  crate, and strokes at most one device pixel wide use exact area
  coverage.
- Gradient fills emit one quad per pixel and sample the paint at the pixel
  centre. Patterns and images sample the paint at each covered pixel centre
  and blend into the target bytes, so no per-pixel geometry is built for
  large fills.
- Group opacity, blend modes, clip paths and masks composite as passes over
  risco surfaces. Filters run through filtra on layer buffers, with filter
  content rendered through the same risco path.
- Curve strokes use a device-space curve stroker and contour
  measure dasher in `crates/resvg/src/curve_stroke.rs`. Solid
  hairline strokes use an antialiased hairline walker.
- Solid and pad gradient fills use the low-precision u16
  pipeline arithmetic of the old backend. Pad linear gradients
  also evaluate their parameter and stop interpolation in f32
  like the old lowp stage. Patterns, images and the remaining
  gradients sample in premultiplied float and blend with one
  store rounding.

## Implementation notes

- usvg parsing and tree conversion are unchanged.
- Text shaping in usvg is unchanged. Glyph outlines go to risco for drawing,
  so shaping results do not change.
- The public API changed shape. `render` and `render_node` take a
  `usvg::Transform` and the fork-owned `PixmapMut` defined in the `resvg`
  crate. A `render_rgba` entry point writes premultiplied RGBA8 bytes
  directly.
- tiny-skia is gone from the dependency graph. The `usvg` crate defines its
  own geometry types (`Point`, `Rect`, `NonZeroRect`, `Size`, `IntSize`,
  `IntRect` and `Transform`) and its own path types under
  `usvg::geom::path` (`Path`, `PathBuilder`, `PathSegment`, `Stroke` and
  related types). The `resvg` crate defines its own `Pixmap`, `PixmapMut`
  and `PixmapRef` types and does PNG decoding and encoding through the
  `png` crate. Code that named `tiny_skia` types must switch to these
  types. This is a breaking API change.
- Building needs the pinned nightly toolchain in `rust-toolchain.toml`,
  because the risco `soft` feature uses portable SIMD. The upstream stable
  MSRV job was replaced by a pinned nightly build in CI.

```sh
cargo build --release -p resvg --bin resvg
cargo test --all --release
./target/release/resvg input.svg output.png
./target/release/resvg -w 300 input.svg output.png
```

Run `resvg --help` for all options.

Known gaps:

- No strict failures remain. The strict visual suite passes 1859
  of 1859 tests at commit `de4a9a1071e8c365eaa05d99d3ac55bd049bac3f`,
  and `crates/resvg/tests/integration/known-diffs.txt` is empty.
- The fork is slower than upstream on the gradient-filter and
  large-illustration corpus files (ratios 1.3846 and 1.4488 in the
  final run) and on text-heavy (1.1878). It is faster on strokes
  (0.7816). The icon files match upstream within the calibration
  noise band. See the comparison table below. A later front moved the
  gradient-filter ratio. Its run sits in the gradient front subsection
  below. A later front moved the large-illustration ratio too. Its
  runs sit in the large illustration front subsection below.
- The fork binary is larger than upstream (stripped size
  4,200,104 bytes against 3,937,992 bytes). Peak RSS on the large
  corpus files is also slightly higher for the fork. See the
  comparison table below.
- Pattern and image fills no longer emit per-pixel quads. On the
  gradient-filter corpus file the fork peak RSS fell from 109,604 KiB to
  33,740 KiB in that change. See the sampled fill subsection under the
  comparison table for the paired measurement.
- Blending runs in premultiplied f32 following the old backend
  formulas. Color-dodge and color-burn keep straight-space
  formulas because their premultiplied forms use an approximate
  reciprocal.

## Comparison with upstream

Both binaries were built with `cargo build --release -p resvg --bin resvg`
on the same machine. They render the same corpus files. Each row names
the commits behind the numbers, so a reader can rebuild both binaries
and rerun the measurement. Losses are reported with the same prominence
as wins.
The machine is an aarch64 Oracle VM with 2 cores and 12 GB of RAM on Linux.
Upstream is commit `d08bae066591076d8a77abf5b834ad19b91ea9c2`, built with
rustc 1.100.1 from the 1.100.1 toolchain. That commit was also the
upstream main head when the final runs were measured.
The fork binary is commit `de4a9a1071e8c365eaa05d99d3ac55bd049bac3f`, built
with rustc 1.102.0-nightly from the pinned nightly-2026-11-13 toolchain.
The fork needs that nightly toolchain because the risco `soft` feature
uses portable SIMD. Commits after `de4a9a10` in this series only add
bench results and text. They do not change the code the binary was built
from.
No `t3-lock` binary was on PATH or in `~/.local/bin` on 2026-12-23. The
bench script therefore took an exclusive flock on `/tmp/opencode/bench.lock`
and each accepted run passed its `--max-load1 2` check after taking the
lock and before measuring. The recorded list of concurrent cargo and
rustc processes at the start of each final run is empty. Heavy test runs
used flock on the same lock file.

| Measure | Upstream | This fork |
|---|---|---|
| Binary size, stripped | 3,937,992 bytes at `d08bae06` | 4,200,104 bytes at `de4a9a10` |
| Binary size, unstripped | 5,261,768 bytes | 5,571,872 bytes |
| Median wall time, corpus total | 972.9 ms | 1,200.5 ms |
| Peak RSS, highest median over the corpus | 30,368 KiB | 31,408 KiB |
| Visual suite passes, strict cargo run | 1859 passed, 0 failed | 1859 passed, 0 failed at `de4a9a10` |

The wall time row sums the per-file medians in
`bench/results/2026-12-23-final-ab-3/summary.md`, with 7 timed reps and
2 warmup reps per file. The size rows come from the same run. The bench
script strips a copy of each binary to measure the stripped size and
records the sha256 of each binary in `results.json`.
The visual suite row counts strict mode, where the recorded list in
`crates/resvg/tests/integration/known-diffs.txt` is ignored. That list is
now empty, so the strict and normal cargo runs give the same count for
the fork. The upstream cell is the calibration cargo run with upstream
code recorded in `bench/README.md`, which passed all 1859 tests.
Peak RSS is the highest per-file median RSS over the corpus. Both peaks
come from `large-illustration.svg`. Per-file RSS medians sit in
`bench/README.md`.

The final A/A calibration run in `bench/results/2026-12-23-final-aa/`
used the upstream binary in both slots. It measures noise and sets the
baseline. It does not compare backends. Median wall time ratios between
slots ranged from 0.8983 to 1.0631 across the six files. Treat a fork to
upstream ratio inside roughly 0.90 to 1.06 as unproven on this machine.
Earlier calibration runs under higher load gave wider bands, from 0.5744
to 1.3250 in the first and from 0.8867 to 1.0824 in the second. Those
runs sit in `bench/results/2026-12-23-aa-calibration/` and
`bench/results/2026-12-23-aa-calibration-2/`.
The CLI fidelity baseline passes 1845 of 1850 files.
Its 5 failures sit in the structure category and predate any backend change.
`bench/README.md` lists them and gives the full method.

Two repeat A/B runs sit in `bench/results/2026-12-23-final-ab/` and
`bench/results/2026-12-23-final-ab-2/`. Absolute times rose under
contention from other work on the machine. The load guard still passed
at the start of each run. Corpus total ratios in those runs are 1.3875
and 1.3079, against 1.2340 in the main run. Per-file ratios there are
1.5318 and 1.6349 on gradient-filter, 1.6212 and 1.4015 on
large-illustration, 0.7702 and 0.8732 on strokes, 1.1735 and 1.0147 on
text-heavy, and 0.9548 to 1.0018 on the icon files. The fork is slower
than upstream on gradient-filter and large-illustration in every run,
and faster on strokes in every run. Text-heavy sits inside the
calibration band in the second repeat run.

Per-file corpus medians from `bench/results/2026-12-23-final-ab-3/`, with
7 timed reps and 2 warmup reps per file:

| file | upstream ms | fork ms | fork/upstream |
|---|---|---|---|
| gradient-filter.svg | 271.9 | 376.5 | 1.3846 |
| icon-medium.svg | 10.2 | 10.3 | 1.0053 |
| icon-small.svg | 3.9 | 3.9 | 1.0034 |
| large-illustration.svg | 385.8 | 558.9 | 1.4488 |
| strokes.svg | 262.7 | 205.3 | 0.7816 |
| text-heavy.svg | 38.4 | 45.6 | 1.1878 |

### Gradient front runs

A later front targeted `gradient-filter.svg`. Its code commits are
`e7f3cec3` (pad gradient spans fill a row slice with row constants
hoisted out of the per-pixel sampling) and `41cc70e8` (normal layer
compositing runs the `blend_pixel` arithmetic in a specialized loop).
Both sit on `7ee2a304` from a sibling front. Every floating point
expression keeps its old form, so sampled colours and blends do not
change. The strict suite passes 1859 of 1859 at `41cc70e8`, and renders
of all 1850 suite files and all six corpus files match the `c4d455f`
fork binary byte for byte through the CLI.

The A/B run in `bench/results/2026-12-23-gradient-ab-1/` used upstream
at `d08bae06` and the fork at `41cc70e8`, with 7 timed reps and 2 warmup
reps per file under the `--max-load1 2` guard. Corpus totals of the
per-file medians are 989.5 ms upstream and 1,046.1 ms for the fork, a
ratio of 1.0572 against 1.2340 in the final run above. On
gradient-filter the ratio moved from 1.3846 to 1.2125 (284.2 ms against
344.6 ms in this run). Upstream medians moved between runs, so ratios
carry the comparison and the table in `bench/README.md` carries the raw
numbers for this run. The stripped fork binary is still 4,200,104
bytes. Peak RSS on gradient-filter is 16,964 KiB for the fork in this
run, against 16,956 KiB in the final run.

Callgrind Ir on one gradient-filter render counts 2,020,735,313
instructions for the fork at `c4d455f`, 1,622,914,030 at `41cc70e8`, and
1,349,583,177 for upstream. Before this front, pad gradient sampling
cost about 426,000,000 Ir and `blend_pixel` cost 222,782,160 Ir on that
file. PNG compression and the filtra kernels match upstream to the
instruction, before and after. Pattern sampling remains the largest
fork-only cost on the file and this front did not change it. Details,
the A/A calibration run for this session and the losses on the other
corpus files sit in `bench/README.md`.

### Large illustration front runs

A later front targeted `large-illustration.svg`. Its code commit is
`9a79c953` (fully covered spans in the solid and lowp fill sinks take
row slice fast paths, the supersampler adds interior coverage over a
slice with saturating adds, and span pairing no longer allocates per
subrow). It sits on `8d58f3fb`. The normal compositing specialization
at `41cc70e8` from the gradient front is part of the same head and
carries the compositing half of the gain on this file. Both changes
keep the old arithmetic and rounding, so output bytes do not change.
The strict suite passes 1859 of 1859 at this head, and renders of all
six corpus files match the `c4d455f` fork binary byte for byte.

Two A/B runs sit in `bench/results/2026-12-23-large-span-ab/` and
`bench/results/2026-12-23-large-span-ab-2/`. Both used upstream at
`d08bae06` and the fork at `9a79c953`, with 7 timed reps and 2 warmup
reps per file under the `--max-load1 2` guard. On large-illustration
the fork to upstream ratio is 1.0134 in the first run (389.2 ms
against 384.1 ms) and 1.0298 in the second run (394.3 ms against
382.9 ms). The ratio was 1.4488 in the final run and 1.1724 at
`41cc70e8` in the gradient front run. Both new ratios sit inside the
final A/A calibration band of 0.8983 to 1.0631, so this file no longer
proves a fork loss on this machine. Corpus totals of the per-file
medians are 989.2 ms upstream and 959.0 ms for the fork in the first
run, and 986.7 ms against 956.5 ms in the second run. The stripped
fork binary is still 4,200,104 bytes. Peak fork RSS on
large-illustration is 31,448 KiB in the first run and 31,452 KiB in
the second run, against 31,408 KiB in the final run and 31,448 KiB at
`41cc70e8`. Upstream peaks at 30,304 KiB in both new runs.

Callgrind Ir on one large-illustration render counts 3,554,325,087
instructions for the fork at `c4d455f`, 1,905,729,658 at `9a79c953`,
and 2,028,858,800 for upstream. Before this front the largest costs
on this file were `blend_pixel` at 1,439,813,416 Ir (40.51 percent)
and the solid fill sweep at 403,817,222 Ir. The six translucent
layers account for 1,328,236,492 Ir of the `blend_pixel` total and
the 900 small shapes for 111,576,924 Ir, from renders with those
parts removed. At `9a79c953` the specialized composite loop costs
407,480,512 Ir and the solid sweep costs 156,056,102 Ir. PNG
compression costs 758,828,039 Ir in both fork binaries and in
upstream. Gradient sampling proper stays in `paint.rs` and this
front did not change it. Details and the per-file tables for both
runs sit in `bench/README.md`.

### Sampled pattern and image fill

Pattern and image fills used to emit one quad per pixel into a batch and
hold that batch for the whole path fill. They now sample the paint at
each covered pixel centre and blend into the target bytes. Tiling,
filtering, transforms and opacity keep the sampling rules in
`crates/resvg/src/paint.rs`.

Paired A/B run on `bench/corpus-generated/gradient-filter.svg` (1200 by
900, generated by `bench/gen_corpus.py`), before at `feb931ab` and after
at `21c1317e`. Method is `bench/bench.py` with 7 timed reps and 1 warmup
rep, order alternating between the two binaries. Raw results are in
`bench/results/2026-12-23-sampled-fill-ab/` (gradient-filter only) and
`bench/results/2026-12-23-sampled-fill-corpus/` (full corpus, 5 reps).

| measure, gradient-filter.svg | before `feb931ab` | after `21c1317e` |
|---|---|---|
| Median wall time | 963.5 ms | 720.4 ms |
| Peak RSS, median over reps | 109,604 KiB | 33,740 KiB |

Wall time here is indicative, not proof. The 1 minute load average was
3.8 at the start of that run, with cargo and rustc processes from other
work running on the same 2 core machine. A second paired run at load
average 6.6 gave 2220.0 ms before against 2236.3 ms after, inside the
noise band described in `bench/README.md`. No `t3-lock` binary was on
PATH or in `~/.local/bin` when these runs were measured. `bench.py` took
its flock on `/tmp/opencode/bench.lock`, which serializes bench runs
only. RSS comes from `wait4` rusage per child. The after value was
33,740 KiB in the paired run, the second paired run and the full corpus
run. The before value ranged from 109,524 KiB to 109,604 KiB across
runs. In the final A/B run above, upstream measured 16,292 KiB on the
same file and the fork measured 16,956 KiB.

For that change alone, strict fidelity did not change.
`RESVG_STRICT_DIFFS=1 cargo test --release --test integration` gave 770
passed and 1089 failed of 1859
tests at both commits. Renders of 147 pattern, image and
objectBoundingBox suite inputs at width 300 through the CLI are
byte-identical before and after the change.

### Fused curve subdivision in glyph fills

Commit `7ee2a3045136833b342dc01b367d54db2993336c` changes curve subdivision in
`crates/resvg/src/flatten.rs`. Before, `quad_piece` and `cubic_piece` built a
Vec of integer points and a second Vec converted those points to f64 values.
Subdivision now appends the scaled f64 points directly into one Vec for the
piece. The integer arithmetic, chop order and point order stay unchanged.
The piece list and the subpath list reserve capacity from the segment count
instead of growing by doubling. PNG output stays byte-identical before and
after on every corpus file and on the diagnostic file described next.

The corpus file `text-heavy.svg` renders no glyphs on the measurement
machine. Fontdb maps the generic families to Arial, Times New Roman and
Courier New, and none of those fonts is installed. Usvg drops all 17 text
elements and both binaries print the same 17 layout warnings. Timing on
that file covers the background rect, parsing and PNG encoding. A
diagnostic copy keeps the same words, sizes and layout and names the
installed DejaVu families instead. Sans-serif becomes DejaVu Sans, serif
becomes DejaVu Serif and monospace becomes DejaVu Sans Mono. That file
renders real glyphs and runs the changed subdivision code.

Callgrind Ir counts executed instructions and does not depend on load.
Both binaries were built fresh with `cargo build --release` and
incremental compilation off. On the diagnostic file the totals are:

| binary | total Ir |
|---|---|
| upstream `d08bae06` | 457,430,277 |
| fork `de4a9a10` | 534,543,868 |
| fork `7ee2a304` | 526,400,302 |
| fork `41cc70e8` | 532,027,456 |
| fork `9a79c953` | 478,216,561 |

The fork total falls by 8,143,566 Ir (1.52 percent) at `7ee2a304`. PNG deflate takes
258,654,404 Ir in every binary on this file and does not change, because
the encoded pixels stay identical. Allocator free and realloc costs fall
with the removed intermediate Vec per curve piece. A whitespace-only
rebuild measured 75,166 Ir of layout variation on the same file. The fork
delta is about one hundred times that variation.

On the corpus file the totals are 216,176,202 Ir upstream, 264,465,645 Ir
for the fork at `de4a9a10`, 264,460,759 Ir at `7ee2a304`, 266,585,956 Ir
at `41cc70e8` and 221,491,184 Ir at `9a79c953`. The fusion delta on that
file is 4,886 Ir. No glyph subdivision runs on that file here, so the
change has nothing to fuse there. Sibling commits landed on top of
`7ee2a304` before this text was finalized. `e7f3cec3` fills pad gradient
spans from a row slice in `paint.rs` and `raster.rs`. `41cc70e8`
specializes normal layer compositing in `surface.rs`. `9a79c953`
fast-paths fully covered spans in the solid and lowp fill sinks. At
`41cc70e8` the diagnostic fork total (532,027,456 Ir in the table above)
still sits 2,516,412 Ir under the `de4a9a10` baseline. The grow-back from
`7ee2a304` to `41cc70e8` sits in sweep self cost on glyph spans
(111,339,683 Ir against 107,347,867 Ir). The span fast-path then cuts
sweep self cost on glyph spans to 50,036,269 Ir at `9a79c953` and the
diagnostic total to 478,216,561 Ir. Flatten self costs at `9a79c953`
match the fused build at `7ee2a304` to within a few hundred Ir
(2,980,855 against 2,981,239 Ir). PNG output stays byte-identical at
every commit named here. The corpus gap sits in the scan
converter. `sweep` in `crates/resvg/src/raster.rs:1109` builds an f64 Edge
vec and a bounds pass over every point, then the supersampled path in
`fill_supersampled` at line 492 rebuilds fixed-point segments from the
same points. At `de4a9a10`, `SolidSink` span output at line 377 called
`put` for every covered pixel, full coverage runs included. On the
corpus file one 1600 by 1200 rect fill then cost the fork 62,328,903 Ir
in `sweep` self time. Upstream spends about 2.2M Ir on the same rect in
its rect blitter and scan fill, then 24,960,007 Ir in
`take_demultiplied` at encode time. Fork `encode_png` takes 11,520,042
Ir there. On the diagnostic file at `7ee2a304` fork sweep and its
supersampled sorts take about 129M Ir on glyph spans, against about 75M
Ir in upstream `fill_path_impl`, `SuperBlitter`, `AlphaRuns` and the
lowp pipeline stages. The span fast-path in `9a79c953` cuts the corpus
rect cost to 18,454,409 Ir in `sweep` self time and the diagnostic sweep
self cost from 107,347,867 Ir to 50,036,269 Ir. The discarded f64 Edge
vec, the per-fill alpha vec and the per-subrow edge sorts still run at
`9a79c953`. Those lines belong to the scan converter scope. This change
reports them and edits none of them. The sibling fast-path commit edits
the span lines.

Wall runs at `9a79c953` passed the `--max-load1 2` gate (load1 fields 1.48
corpus and 1.36 diagnostic in the results files). The gated corpus run
(7 reps, 2 warmup) sums its per-file medians to 971.3 ms upstream and
958.8 ms fork (ratio 0.9871). The recorded quiet run at `de4a9a10` sums
to 972.9 ms and 1200.5 ms (ratio 1.2340). Most of that corpus change comes
from the sibling commits named above, not from this fusion change.
Text-heavy reads 1.1405 in the gated run at `9a79c953`, 1.1733 at
`41cc70e8`, 1.1549 at `7ee2a304` and 1.1878 in the recorded run. The
gated diagnostic run (15 reps, 3 warmup) gives medians of 86.2 ms
upstream and 91.7 ms fork (ratio 1.0643). The Ir tables above carry the
before and after fork claim for subdivision. Raw results sit in
`bench/results/2026-12-23-text-fusion-ab/` and
`bench/results/2026-12-23-text-fusion-diag/`.

Strict fidelity passes 1859 of 1859 tests at `7ee2a304`, at `41cc70e8`
and at `9a79c953` with `RESVG_STRICT_DIFFS=1 cargo test --release --test
integration`. `crates/resvg/tests/integration/known-diffs.txt` stays
empty and no test changed in any of those commits.

The stripped fork binary stays 4,200,104 bytes at `7ee2a304`, at
`41cc70e8` and at `9a79c953`. The unstripped fork binary goes from
5,571,872 bytes at `de4a9a10` to 5,571,808 bytes at `7ee2a304` and
5,574,160 bytes at `9a79c953` (direct toolchain build). Upstream
stripped size stays 3,937,992 bytes. Symbol sizes on the unstripped
`9a79c953` binary attribute the 262,112 byte stripped gap mostly to fork
code outside glyph subdivision. The fork `resvg` crate holds about
203.4 KiB of function code against 40.1 KiB in the upstream `resvg`
crate. Fork raster code holds 57.4 KiB across four `sweep` sink
instantiations, curve stroke code holds 43.5 KiB, flatten holds 19.9 KiB
and paint holds 13.5 KiB. Risco holds 72.6 KiB and replaces tiny-skia at
131.0 KiB plus tiny-skia-path at 45.5 KiB, so the backend swap itself
shrinks code. Core generic code holds 507.0 KiB in the fork against
356.9 KiB upstream, a difference of about 150 KiB in slice sort and
pointer helper instantiations from fork code paths. Usvg holds 362.2 KiB
against 303.8 KiB upstream because the fork carries its own geometry
types. The fusion change itself adds no size cut beyond keeping the
stripped size flat. Cutting the four sweep copies is scan converter
work.

### Text front runs with real glyphs

The corpus file `text-heavy.svg` renders no glyphs on the measurement
machine. Both binaries drop all 17 text elements with layout warnings
and the output has zero ink pixels. The bench corpus now also carries
`text-heavy-real.svg`. It keeps the same words, sizes and layout and
names Noto Sans, Noto Serif and Noto Mono from the bundled test fonts
in `crates/resvg/tests/fonts`. Bench runs pass
`--skip-system-fonts` and `--use-fonts-dir` with that directory to
both binaries. On the real file both binaries emit no layout warnings
and render 144,946 ink pixels from 1,132 text characters. Fork and
upstream PNGs are byte-identical on the file.

Callgrind Ir on one render of the real file counts 460,755,443
instructions for upstream at `d08bae06`. The fork at `9a79c953`
counts 482,061,081. Three commits from this front cut the scan
conversion work between those points. The edge-copy commit stops building
the f64 Edge vec that supersampled and center fills discarded, and
passes the sorted intersections to the span loop without a copy. It
counts 476,496,737 Ir. Commit `c1d0bf82` keeps the supersampled active
edges sorted across subrows. Edge x values advance by their slope each
subrow, new edges insert at their sorted position, and the activation
index breaks equal-x ties in the same order the old stable sort used.
It counts 468,675,991 Ir. Commit `eb28641b` orders segments by a
counting sort on their activation subrow when the top range is small
against the segment count, and keeps the stable sort otherwise. It
counts 464,740,627 Ir on the tree measured for that commit. Two
sibling commits landed on top during this front. Commit `a9072dcb`
counts 463,769,108 Ir at `eb28641b`. The three commits from the RSS
front on top of it count 464,370,104 Ir at `03275f26`. The final fork
excess over upstream on this file is 3,614,661 Ir, under one percent
and inside the A/A calibration band. PNG deflate, filtering and adler
take 304,987,622 Ir in both binaries and do not change. Text shaping
and layout take 5,412,038 Ir of self time in the fork and 2,610,912 Ir
in upstream, so this file does not prove a shaping loss either. The
upstream comparison on the real file is bound by shared PNG encoding
and by small fork-only costs in per-fill allocation and edge list
movement, which remain open below.

Two ideas were measured and discarded. A stable insertion sort for
active sets up to 32 edges counts 476,725,611 Ir against 476,496,737
Ir for its parent. Active sets on text lines hold 30 to over 100 edges
per subrow, so the threshold rarely triggers. Copy-shift insertion
and bubble insertion in place of the memmove shifts count
488,208,417 Ir against 468,675,991 Ir for the maintained active set.
Bounds-checked per-element copies cost more than bulk memmove here.

Guard profiles on the other corpus files at the counting sort commit
count 1,887,182,754 Ir on `large-illustration.svg` against
1,905,680,300 Ir for the fork at `9a79c953`, and 1,567,310,237 Ir on
`gradient-filter.svg` against 1,572,168,885 Ir. Both files keep
byte-identical PNG output. Renders of all seven corpus files at the
final head match the `9a79c953` fork binary byte for byte. The strict
suite passes 1859 of 1859 tests at the final code head, and
`known-diffs.txt` stays empty. The gated wall run in
`bench/results/2026-12-23-text-ab-1/` used upstream at `d08bae06` and
the fork at `03275f26` with 7 timed reps and 2 warmup reps per file
under the `--max-load1 2` guard. It passed the gate at load1 1.71
after two refused attempts at 3.99 and 3.18. Concurrent cargo and
rustc processes from other fronts were recorded at its start, so
absolute times sit above the quietest runs. On `text-heavy-real.svg`
the medians are 109.783 ms upstream and 100.955 ms fork, a ratio of
0.9196. That ratio sits inside the final A/A calibration band of
0.8983 to 1.0631, so the wall run does not prove a fork win or loss
on this file. The Ir totals above carry the load-free comparison.
The stripped fork binary in that run is 4,134,568 bytes against
3,937,992 bytes upstream. Peak fork RSS on `text-heavy-real.svg` is
16,336 KiB against 23,848 KiB upstream in that run. The streaming
alpha commits from the RSS front sit in that head.

### Visual suite fidelity

The suite compares straight RGBA pixels and counts a pixel as different
when a channel differs by more than 1. Strict mode ignores the fork list:

```sh
RESVG_STRICT_DIFFS=1 cargo test --release --test integration
RESVG_DIFFSTAT=1 RESVG_STRICT_DIFFS=1 cargo test --release --test integration
```

Strict result at commit `de4a9a1071e8c365eaa05d99d3ac55bd049bac3f` is
1859 passed and 0 failed out of 1859 tests. The counts came from full
strict runs on 2026-12-23 with the commands above. Heavy runs used flock
on `/tmp/opencode/bench.lock` because no `t3-lock` binary was on PATH.
The counts are deterministic test outcomes and do not depend on timing.
The starting head of the final round was `60970c1e` at 1856 passed and
3 failed. The recorded baselines before the final round were 1856
passed at `c0a441e6`, 1798 passed at `f470876`, 1788 passed at
`dea44546`, 1388 passed at `e6c31e4b` and 770 passed at `feb931ab`.

Per category, strict pass counts at `60970c1e` and at `de4a9a10` are:

| category | passed at `60970c1e` | failed there | passed now | failed now | total |
|---|---|---|---|---|---|
| filters | 415 | 3 | 418 | 0 | 418 |
| masking | 112 | 0 | 112 | 0 | 112 |
| paint-servers | 171 | 0 | 171 | 0 | 171 |
| painting | 326 | 0 | 326 | 0 | 326 |
| shapes | 133 | 0 | 133 | 0 | 133 |
| structure | 268 | 0 | 268 | 0 | 268 |
| text | 416 | 0 | 416 | 0 | 416 |
| extra | 15 | 0 | 15 | 0 | 15 |

The round from 1798 to 1856 raised the count in six steps.
Clipping curves to the target bounds before subdivision, as the
old backend edge builder did, took it to 1844. Painting failures
fell from 23 to 6 and structure failures from 17 to 1 in that step.
Sampling patterns and images in f32 took it to 1851.
Compositing transformed layers in f32 took it to 1852 and cut the
turbulence diff from 188 pixels to 29. Evaluating pad linear
gradients in f32 took it to 1853. Blending sampled paints in f32
took it to 1856. A fix to the inverse translation entry in the
usvg Transform copy, to match tiny-skia-path, landed between the
sampling and composite steps at an unchanged strict count of
1851. No step lost a previously passing test. Each full strict
run was compared against the starting head.

At `60970c1e`, among the 3 failing tests, the mean of the per-test mean
channel differences is 0.0013. The largest is the turbulence test at
0.0024. The total count of differing pixels over the failing tests was
38 there, down from 2127 at `f470876`.

The earlier fidelity work raised the strict pass count from 770 at
`feb931ab` to 1388 at `e6c31e4b`. Supersampled coverage matching the
tiny-skia scan converter took the count to 914. Per-pixel sampling for
nonlinear gradients took it to 942, and centre sampling for those
gradients took it to 1001. Exact area coverage for hairline strokes took
it to 1009. Tiny-skia curve subdivision for fills took it to 1364.
Centre sampling for linear gradients took it to 1388.

The round before that raised the count from 1388 to 1788. Premultiplied float
sampling for patterns and images with low-precision gradient
arithmetic took it to 1462. Div255 mask scaling and premultiplied
f32 compositing took it to 1473. The curve stroker took it to
1536. F32 fill mapping took it to 1553. Solid low-precision fills
took it to 1712. The contour measure dasher took it to 1731. The
antialiased hairline walker took it to
1777. The non-antialiased walk and crisp curve subdivision took it
to 1784. Premultiplied f32 blending took it to 1788. No step in that
round lost a previously passing test on net. Two tests gained a
one-pixel difference from the solid fill change and later passed
again under the hairline walker.

The round from 1788 to 1798 raised the count in three steps. Checking the pattern
nearest downgrade on the f32 shader transform and clamping bicubic
alpha took it to 1790, and also fixed one raster image test. Pad
clamping of transformed filter layer samples took it to 1797.
Splitting linearRGB gradient stops like the old backend, with stop
colours kept in float, took it to 1798. No step in that round lost a
previously passing test. Each full strict run was compared against
the starting head, and no category gained a failing test.

The 3 failures at `60970c1e` were the complex-transform filter tests
for feFlood, feImage and feTurbulence. Each renders a filtered layer
through a skew or rotate transform and composites it back with bilinear
sampling. The flood and image tests differed by one coverage step at a
few layer edge pixels, 3 and 6 pixels in total, with a largest channel
difference of 16. The turbulence test differed by 29 pixels in resampled
noise detail, with a largest channel difference of 24.

The final round raised the count from 1856 to 1859 in two steps.
Blending transformed layers in premultiplied f32 like the old pattern
pipeline, instead of through 255-scaled f64 values and an FMA, took it
to 1857 at `8de0464e` and cleared the 29 turbulence pixels. Clipping
transformed layer coverage edges to the target rect like the old edge
clipper, instead of clamping spans of unclipped edges, took it to 1859
at `d13c95ca` and cleared the 3 flood pixels and the 6 feImage pixels.
Those pixels sat on layer edges that extend past the canvas, where the
clipped segment slope differs from the unclipped slope by one
supersample step. No test, threshold or reference image changed in
either step. The 3 known-diffs entries were removed at `de4a9a10` after
the full strict run passed at 1859. Each full strict run was compared
against the starting head, and no category gained a failing test.

### Reproduce the comparison

`bench/README.md` gives the full method, the corpus layout and the limits
of each number. The commands below produce the corpus timings and the
strict suite counts.

```sh
cargo build --release -p resvg --bin resvg
python3 bench/gen_corpus.py bench/corpus-generated
python3 bench/bench.py \
  --upstream /path/to/upstream-resvg --fork /path/to/fork-resvg \
  --upstream-commit <upstream-sha> --fork-commit <fork-sha> \
  --reps 7 --warmup 2 --max-load1 2 \
  --corpus bench/corpus-generated --out bench/results/<run-name>
RESVG_STRICT_DIFFS=1 cargo test --release --test integration
```

The bench script stores the size and sha256 of each binary in its results
file. Quote a timing only with the load average recorded next to it.

## resvg
[![Build Status](https://github.com/linebender/resvg/actions/workflows/main.yml/badge.svg)](https://github.com/linebender/resvg/actions)
[![crates.io](https://img.shields.io/crates/v/resvg.svg)](https://crates.io/crates/resvg)
[![Documentation](https://docs.rs/resvg/badge.svg)](https://docs.rs/resvg)
[![Rust 1.89.0+](https://img.shields.io/badge/rust-1.89.0+-orange.svg)](https://rust-lang.org/)

*resvg* is an [SVG](https://en.wikipedia.org/wiki/SVG) rendering library.

It can be used as a Rust library, as a C library, and as a CLI application to render static SVG files.

The core idea is to make a fast, small, portable SVG library with the goal to support the whole SVG spec.

## Features

### Designed for edge-cases

SVG is a very complicated format with a large specification (SVG 1.1 is almost 900 pages).
You basically need a web browser to handle all of it. But the truth is that even browsers
fail at this (see [SVG support](https://github.com/linebender/resvg#svg-support)).
Yes, unlike `resvg`, browsers do support dynamic SVG features like animations and scripting.
But using a browser to render SVG _correctly_ is sadly not an option.

To prove its correctness, `resvg` has a vast test suite that includes around 1600 tests.
And those are only SVG-to-PNG regression tests. This doesn't include tests in `resvg` dependencies.
And the best thing is that `resvg` test suite is available to everyone. It's not tied to `resvg`
in any way. Which should help people who plan to develop their own SVG libraries.

### Safety

It's hard not to mention safety when we talk about Rust and processing of a random input.
And we're talking not only about SVG/XML, but also about CSS, TTF, PNG, JPEG, GIF, and GZIP.

While `resvg` is not the only SVG library written in Rust, it's the only one that
is written completely in Rust. There is no non-Rust code in the final binary.

Moreover, there is almost no `unsafe` code either. Still, some dependencies have some `unsafe` code
and font memory-mapping is inherently `unsafe`, but it's best you can get in terms of memory safety.

However, this doesn't stop at memory safety. `resvg` has extensive checks to prevent endless loops (freezes)
and stack overflows (via recursion).

### Zero bloat

Right now, the `resvg` CLI application is less than 5MB in size and doesn't require any external dependencies.
The binary contains nothing that isn't needed for rendering SVG files.

### Portable

`resvg` is guaranteed to work everywhere where you can compile the Rust itself,
including WASM. There are some rough edges with obscure CPU architectures and
mobile OSs (mainly system fonts loading), but it should be pretty painless otherwise.

### SVG preprocessing

Another major difference from other SVG rendering libraries is that in `resvg`
SVG parsing and rendering are two completely separate steps.
Those steps are also split into two separate libraries: `resvg` and [usvg].
Meaning you can easily write your own renderer on top of `usvg` using any 2D library of your liking.

### Performance

Comparing performance between different SVG rendering libraries is like comparing apples and oranges.
Everyone has a very different set of supported features, languages, build flags, etc...
Anyhow, as `resvg` is written in Rust and uses [risco](https://github.com/jlucaso1/risco) for rendering in this fork, it is fairly fast.
There should also still be quite a lot of room for improvement.

### Reproducibility

Since `resvg` doesn't rely on any system libraries it allows us to have reproducible results
on all supported platforms. Meaning if you render an SVG file on x86 Windows and then render it
on ARM macOS - the produced image will be identical. Each pixel would have the same value.

## Limitations

- No animations<br>
  There are no plans on implementing them either.
- No native text rendering<br>
  `resvg` doesn't rely on any system libraries, which implies that we cannot use native text rendering.
  Nevertheless, native text rendering is optimized for small horizontal text, which is not
  that common in SVG.
- Unicode-only<br>
  It's the 21st century. Text files that aren't UTF-8 encoded are no longer relevant.

## SVG support

`resvg` aims to only support the [static](https://www.w3.org/TR/SVG11/feature#SVG-static)
SVG subset; i.e. no `a`, `script`, `view` or `cursor` elements, no events and no animations.

[SVG 2](https://www.w3.org/TR/SVG2/) support is being worked on.
You can search for relevant issues with the
[svg2 tag](https://github.com/linebender/resvg/issues?q=is%3Aissue+is%3Aopen+label%3Asvg2)
or our [SVG 2 changelog](https://github.com/linebender/resvg/blob/main/docs/svg2-changelog.md).

[SVG Tiny 1.2](https://www.w3.org/TR/SVGTiny12/) is not supported and support is also not planned.

Results of the [resvg test suite](https://github.com/linebender/resvg-test-suite):

![](./.github/chart.svg)

SVG 2 only results:

![](./.github/chart-svg2.svg)

You can find a complete table of supported features
[here](https://linebender.org/resvg-test-suite/svg-support-table.html).
It also includes some alternative libraries.

We're not testing against all SVG libraries since many of them are pretty bad.
Some libraries are not on the list because they don't pass the 25% mark.
Such libraries are: wxSvg, LunaSVG and nanosvg.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/license/mit>)

at your option.

## Contribution

Contributions are welcome by pull request.
The [Rust code of conduct] applies.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be licensed as above, without any additional terms or conditions.

[usvg]: https://github.com/linebender/resvg/tree/main/crates/usvg
[Rust code of conduct]: https://rust-lang.org/policies/code-of-conduct/
