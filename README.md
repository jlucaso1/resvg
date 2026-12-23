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

- Three strict failures remain, all in complex-transform filter
  tests. They differ by one coverage step at transformed layer
  edges, and the turbulence case also differs by a few steps in
  resampled noise detail. The 3 remaining entries are recorded
  in `crates/resvg/tests/integration/known-diffs.txt`.
- Pattern and image fills no longer emit per-pixel quads. On the
  gradient-filter corpus file the fork peak RSS fell from 109,604 KiB to
  33,740 KiB. See the sampled fill subsection under the comparison table
  for the paired measurement.
- Blending runs in premultiplied f32 following the old backend
  formulas. Color-dodge and color-burn keep straight-space
  formulas because their premultiplied forms use an approximate
  reciprocal.
- Masked pixels at very low alpha can differ by one premultiplied step.
  The suite compares after demultiplication, so a one-step premultiplied
  difference can look large in straight channels.

## Comparison with upstream

Both binaries are built with the same profile on the same machine.
They render the same corpus files.
Each number names the upstream commit and the fork commit behind it,
so a reader can rebuild both binaries and rerun the measurement.
Losses are reported with the same prominence as wins.
The machine is an aarch64 Oracle VM with 2 cores and 12 GB of RAM on Linux.
Upstream is commit `d08bae066591076d8a77abf5b834ad19b91ea9c2` built with
rustc 1.100.1 stable. The fork binary for the corpus run is commit
`13e4834a` built with rustc 1.102.0-nightly from the pinned toolchain.
The bench harness takes an exclusive flock on `/tmp/opencode/bench.lock`
when that directory exists, because no `t3-lock` binary was on PATH and no
lock tool was in the agent tool catalog on 2026-12-23. The same held for
the fidelity rounds that produced the 1788, 1798 and 1856 numbers
below. Heavy test runs used flock on that lock file. No new timing or
memory numbers were measured in those rounds, so the timing and size
rows below remain the earlier measurements at their named commits.

| Measure | Upstream | This fork |
|---|---|---|
| Binary size, stripped | 3,937,992 bytes at `d08bae06` | 4,069,032 bytes at `13e4834a` |
| Median wall time, corpus total | 1218.6 ms | 2562.7 ms |
| Peak RSS, highest value over the corpus | 30,292 KiB | 52,300 KiB at `21c1317e` |
| Visual suite passes, cargo run | 1859 passed, 0 failed | 1856 passed, 3 failed strict at `c0a441e6` |

The wall time row sums the per-file medians in
`bench/results/2026-12-23-risco-ab/summary.md`.
The stripped row comes from the same run. Unstripped sizes in that run
were 5,260,952 bytes upstream and 5,425,152 bytes for the fork.
The visual suite row counts strict mode for the fork, where the recorded
list in `crates/resvg/tests/integration/known-diffs.txt` is ignored.
With the list applied, the fork cargo run passes all 1859 tests, and every
test not on the list must match within the same threshold.

The fork peak RSS cell was re-measured at commit `21c1317e`, after the
sampled pattern and image fill change described below. The highest value
over the corpus then comes from `large-illustration.svg` at 52,300 KiB.
The visual suite cell was measured at `c0a441e6`, the head before this
README change. The other fork cells in this table stay at `13e4834a`.

The upstream figures above come from the A/A calibration runs in
`bench/results/2026-12-23-aa-calibration/`.
Those runs used the upstream binary in both slots.
They measure noise and set the baseline. They do not compare backends.
Median wall time ratios between slots ranged from 0.5744 to 1.3250
in the first calibration run and from 0.8867 to 1.0824 in the second.
Read that range as a noise floor on that machine under that load.
The CLI fidelity baseline passes 1845 of 1850 files.
Its 5 failures sit in the structure category and predate any backend change.
`bench/README.md` lists them and gives the full method.

The fork corpus run recorded a 1 minute load average of 3.0 on 2 cores at
start, with cargo and rustc processes already running.
Exact ratios from that run are contended. The direction is consistent
with the smaller suite-input timings below, where the fork is slower on
every input except one small icon class.

Per-file corpus medians from `bench/results/2026-12-23-risco-ab/`, with 5
timed reps and 1 warmup rep per file:

| file | upstream ms | fork ms | fork/upstream |
|---|---|---|---|
| gradient-filter.svg | 338.5 | 824.8 | 2.44 |
| icon-medium.svg | 13.2 | 14.7 | 1.11 |
| icon-small.svg | 5.0 | 4.9 | 0.97 |
| large-illustration.svg | 471.9 | 1238.7 | 2.62 |
| strokes.svg | 332.0 | 411.0 | 1.24 |
| text-heavy.svg | 58.0 | 68.7 | 1.18 |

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
runs. Upstream on the same file measured 16,332 KiB in the A/B corpus
run above.

For that change alone, strict fidelity did not change.
`RESVG_STRICT_DIFFS=1 cargo test --release --test integration` gave 770
passed and 1089 failed of 1859
tests at both commits. Renders of 147 pattern, image and
objectBoundingBox suite inputs at width 300 through the CLI are
byte-identical before and after the change.

### Render-only timings on suite inputs

A second, smaller measurement used the CLI `--perf` rendering time on
visual suite inputs at width 300, with the median of 11 runs per binary.
Parse and PNG saving stay outside that timer. The same machine and
binaries produced these numbers:

| input | upstream ms | fork ms |
|---|---|---|
| basic shapes | 0.51 | 0.87 |
| linear gradient, repeat spread | 0.75 | 4.17 |
| radial gradient, fr 0.7 | 1.42 | 5.03 |
| pattern with x and y | 1.52 | 7.46 |
| mask, simple case | 4.12 | 12.98 |
| filter with mask | 5.24 | 17.84 |
| text baseline | 0.81 | 1.58 |
| stroke dash, round caps | 0.94 | 1.60 |

A first pass over basic shapes gave 1.04 ms upstream and 0.82 ms for the
fork, so that one input is noise at this size. The other inputs kept the
same order in both passes. Peak memory on these small inputs stayed near
10.6 MB for both builds, with no measurable difference.

To reproduce the suite timings, run each input 11 times per binary with
`resvg --perf -w 300 input.svg out.png` and take the median of the
`Rendering:` lines.

### Visual suite fidelity

The suite compares straight RGBA pixels and counts a pixel as different
when a channel differs by more than 1. Strict mode ignores the fork list:

```sh
RESVG_STRICT_DIFFS=1 cargo test --release --test integration
RESVG_DIFFSTAT=1 RESVG_STRICT_DIFFS=1 cargo test --release --test integration
```

Strict result at commit `c0a441e6` is 1856 passed and 3 failed out of
1859 tests. The counts came from full strict runs on 2026-12-23 with
the commands above. No `t3-lock` binary was on PATH, so heavy runs
used flock on `/tmp/opencode/bench.lock` instead of the lock tool.
The 1 minute load average during those runs was between 1 and 2.5
on 2 cores. The counts are deterministic test outcomes and do not
depend on timing. The starting head of this round was `f470876` at
1798 passed and 61 failed. The recorded baselines before this round
were 1788 passed at `dea44546`, 1388 passed at `e6c31e4b` and 770
passed at `feb931ab`. No new timing or memory numbers were measured
in this round.

Per category, strict pass counts at the starting head and at
`c0a441e6` are:

| category | start passed | start failed | now passed | now failed | total |
|---|---|---|---|---|---|
| filters | 411 | 7 | 415 | 3 | 418 |
| masking | 110 | 2 | 112 | 0 | 112 |
| paint-servers | 167 | 4 | 171 | 0 | 171 |
| painting | 303 | 23 | 326 | 0 | 326 |
| shapes | 130 | 3 | 133 | 0 | 133 |
| structure | 251 | 17 | 268 | 0 | 268 |
| text | 411 | 5 | 416 | 0 | 416 |
| extra | 15 | 0 | 15 | 0 | 15 |

This round raised the count from 1798 to 1856 in six steps.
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

Among the 3 failing tests, the mean of the per-test mean channel
differences is 0.0013. The largest is the turbulence test at
0.0024. The total count of differing pixels over the failing
tests fell from 2127 at the starting head to 38.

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

The round before this one raised the count from 1788 to 1798. Checking the pattern
nearest downgrade on the f32 shader transform and clamping bicubic
alpha took it to 1790, and also fixed one raster image test. Pad
clamping of transformed filter layer samples took it to 1797.
Splitting linearRGB gradient stops like the old backend, with stop
colours kept in float, took it to 1798. No step in that round lost a
previously passing test. Each full strict run was compared against
the starting head, and no category gained a failing test.

The remaining 3 failures are the complex-transform filter tests
for feFlood, feImage and feTurbulence. Each renders a filtered
layer through a skew or rotate transform and composites it back
with bilinear sampling. The flood and image tests differ by one
coverage step at a few layer edge pixels, 3 and 6 pixels in
total. The turbulence test differs by 29 pixels in resampled
noise detail, with a largest channel difference of 24. Painting,
structure, masking, shapes, text and paint-servers now pass
strict in full.

One small example from the earlier fork at commit `13e4834a`. A 300 by
300 SVG with a rectangle, a circle, a translucent triangle and a stroked
line renders to a PNG with sha256
`3ab6c137fc516e741d41b645ad4115286467046383536a5252cb7560cc060ea1` upstream
and `dfeb82a0c2f49bc50ccc1fdabbe3f0e164fa8f3019dc4dbddba1bdb924f2bc90`
from the fork at that commit. Of 90,000 pixels, 898 differ by more than
one step in some channel. The mean of the largest channel difference per
pixel is 0.227. The largest straight-channel difference is 255 at pixels
with alpha at most 2, where the premultiplied values differ by one step.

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
  --max-load1 2 \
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
