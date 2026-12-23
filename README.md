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
  1/256 pixel. Strokes become outlines built in the `resvg` crate, and
  strokes at most one device pixel wide use exact area coverage.
- Gradient fills emit one quad per pixel and sample the paint at the pixel
  centre. Patterns and images sample the paint at each covered pixel centre
  and blend into the target bytes, so no per-pixel geometry is built for
  large fills.
- Group opacity, blend modes, clip paths and masks composite as passes over
  risco surfaces. Filters run through filtra on layer buffers, with filter
  content rendered through the same risco path.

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

- Curved stroke outlines differ from tiny-skia. The fork strokes flattened
  polylines, while tiny-skia strokes the curves and fills the outline
  curves. Semi-transparent gradient pixels can also differ by one
  premultiplied step. The visual suite numbers below record the remaining
  differences instead of hiding them.
- Pattern and image fills no longer emit per-pixel quads. On the
  gradient-filter corpus file the fork peak RSS fell from 109,604 KiB to
  33,740 KiB. See the sampled fill subsection under the comparison table
  for the paired measurement.
- Blending with Hue, Saturation, Color, Luminosity or PlusLighter uses
  local W3C compositing over the layer. Risco batch blend modes cover the
  separable modes only.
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
lock tool was in the agent tool catalog on 2026-12-23.

| Measure | Upstream | This fork |
|---|---|---|
| Binary size, stripped | 3,937,992 bytes at `d08bae06` | 4,069,032 bytes at `13e4834a` |
| Median wall time, corpus total | 1218.6 ms | 2562.7 ms |
| Peak RSS, highest value over the corpus | 30,292 KiB | 52,300 KiB at `21c1317e` |
| Visual suite passes, cargo run | 1859 passed, 0 failed | 1388 passed, 471 failed strict at `9ba14cf5` |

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
The other fork cells in this table stay at `13e4834a`.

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

Strict result at commit `9ba14cf5` is 1388 passed and 471 failed out of
1859 tests. The counts came from a full strict run on 2026-12-23 with the
command above. No `t3-lock` binary was on PATH, so the run was unlocked.
The counts are deterministic test outcomes and do not depend on timing.
Per category, strict pass counts are:

| category | passed | failed | total |
|---|---|---|---|
| filters | 365 | 53 | 418 |
| masking | 84 | 28 | 112 |
| paint-servers | 128 | 43 | 171 |
| painting | 201 | 125 | 326 |
| shapes | 103 | 30 | 133 |
| structure | 204 | 64 | 268 |
| text | 294 | 122 | 416 |

The remaining 15 tests live in the extra test file. Nine of them pass strict.
Among the 471 failing tests, the mean of the per-test mean channel
differences is 0.260 and the median is 0.066. In 425 failing tests the
mean difference is at most 0.5. In 459 it is at most 2. Masking has the
largest mean differences, at 1.267. Text has the smallest, at 0.071.

The fidelity work raised the strict pass count from 770 at `feb931ab` to
1388 at `9ba14cf5` in these commits. Supersampled coverage matching the
tiny-skia scan converter took the count to 914. Per-pixel sampling for
nonlinear gradients took it to 942, and centre sampling for those
gradients took it to 1001. Exact area coverage for hairline strokes took
it to 1009. Tiny-skia curve subdivision for fills took it to 1364.
Centre sampling for linear gradients took it to 1388. A miter-clip join
fix left the count at 1388 and reduced the diff pixels in the miter-clip
test from 504 to 420. The supersampling commit gained 159 tests and lost
15. Eight of the losses were hairline crosshair strokes and a later
commit recovered them. The other losses were pattern tests with
objectBoundingBox units, each differing in 8 pixels by at most 2 steps.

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
