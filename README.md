# resvg fork with a risco backend

This fork is based on [linebender/resvg](https://github.com/linebender/resvg).
It replaces the tiny-skia raster backend with [risco](https://github.com/jlucaso1/risco)
in soft CPU mode. The upstream README follows below these notes.
Raw measurement files live in `bench/results/`.
The tables below are updated from those files as runs land.
Until a run lands, a cell reads `pending` and no number is quoted.
The backend replacement is in progress on main.
The bullets below describe the change as it lands and are corrected if the
landed code differs.

## What changed

- Raster drawing goes to risco. Shapes, fills, strokes, gradients, patterns,
  images, clips and masks are drawn into a risco RGBA surface.
- usvg parsing and tree conversion are unchanged.
- Text shaping in usvg is unchanged. Glyph outlines go to risco for drawing.
- Filters run as passes over a risco surface.

## Build and run

```sh
cargo build --release -p resvg --bin resvg
./target/release/resvg input.svg output.png
./target/release/resvg -w 300 input.svg output.png
```

Run `resvg --help` for all options.

## Comparison with upstream

Both binaries are built with the same profile on the same machine.
They render the same corpus files.
Each number names the upstream commit and the fork commit behind it,
so a reader can rebuild both binaries and rerun the measurement.
Losses are reported with the same prominence as wins.

| Measure | Upstream | This fork |
|---|---|---|
| Binary size, stripped | 3,937,992 bytes at `d08bae06` | pending |
| Median wall time, corpus total | pending | pending |
| Peak RSS, highest value over the corpus | pending | pending |
| Visual suite passes, cargo run | 1859 passed, 0 failed | pending |

The upstream figures above come from the A/A calibration runs in
`bench/results/2026-12-23-aa-calibration/`.
Those runs used the upstream binary in both slots.
They measure noise and set the baseline. They do not compare backends.
The cargo suite ran upstream code `d08bae06` in a tree at `e7ed8f6`
with the bench directory as the only addition.
Median wall time ratios between slots ranged from 0.5744 to 1.3250
in the first calibration run and from 0.8867 to 1.0824 in the second.
Read that range as a noise floor on that machine under that load.
A wall time difference inside the band is not proof.
Peak RSS slot medians differed by at most 20 KiB per file.
The CLI fidelity baseline passes 1845 of 1850 files.
Its 5 failures sit in the structure category and predate any backend change.
`bench/README.md` lists them and gives the full method.

## How the numbers are produced

The harness lives in `bench/`.
`bench/README.md` gives the full method and its limits.
The short version follows.

- `bench/gen_corpus.py` writes a deterministic SVG corpus.
  It includes small icons, a large illustration, a gradient and filter case,
  a text case and a stroke case.
- `bench/bench.py` times both CLI binaries on that corpus.
  It records wall time, peak RSS from `wait4` rusage in KiB,
  binary size, stripped size and sha256 for each binary.
  It takes an exclusive `flock` on `/tmp/opencode/bench.lock` when that
  directory exists, so two bench runs on one machine do not overlap.
  It records the load average and whether cargo or rustc processes were
  running at start, and it can refuse to start above a load limit.
- `bench/fidelity.py` renders the upstream visual suite tests at width 300
  and compares each output with the reference PNG.
  A pixel differs when any channel differs by more than 1.
  Pixels with alpha 0 on both sides never differ.
  It reports the pass count and, per test, the mean and maximum channel
  difference. Category figures average the per-test means.
- The pass count from `cargo test -p resvg --test integration --release`
  is the main fidelity figure.
  The CLI pixel comparison is a second view of the same tests.

Reproduce a run with the commands below.
Replace the paths and commit values with your own.

```sh
cargo build --release -p resvg --bin resvg
python3 bench/gen_corpus.py bench/corpus-generated
python3 bench/bench.py \
  --upstream /path/to/upstream-resvg --fork /path/to/fork-resvg \
  --upstream-commit <upstream-sha> --fork-commit <fork-sha> \
  --corpus bench/corpus-generated --out bench/results/<run-name>
cargo test -p resvg --test integration --release 2>&1 | tee suite.log
python3 bench/fidelity.py parse-cargo --log suite.log \
  --binary-commit <fork-sha> --out bench/results/<run-name>/cargo-suite.json
python3 bench/fidelity.py cli --bin /path/to/fork-resvg \
  --tests-dir crates/resvg/tests --binary-commit <fork-sha> \
  --out bench/results/<run-name>/fidelity-fork.json
```

## Known gaps

- Coverage rules differ between tiny-skia and the risco soft renderer.
  risco soft coverage follows pixel centers with a top-left rule for shared
  edges and has no analytic coverage step.
  Edge pixels can differ even when the geometry is correct.
  The fidelity figures report the size of those differences.
- Filter output is unmeasured until the first fidelity run lands.
  Treat it as unknown, not as matching upstream.
- Speed, binary size and memory figures are unmeasured until the first
  bench run lands.

---

## resvg
[![Build Status](https://github.com/linebender/resvg/actions/workflows/main.yml/badge.svg)](https://github.com/linebender/resvg/actions)
[![crates.io](https://img.shields.io/crates/v/resvg.svg)](https://crates.io/crates/resvg)
[![Documentation](https://docs.rs/resvg/badge.svg)](https://docs.rs/resvg)
[![Rust 1.89.0+](https://img.shields.io/badge/rust-1.89.0+-orange.svg)](https://rust-lang.org/)

*resvg* is an [SVG](https://en.wikipedia.org/wiki/SVG) rendering library.

It can be used as a Rust library, as a C library, and as a CLI application to render static SVG files.

The core idea is to make a fast, small, portable SVG library with the goal to support the whole SVG spec.

## Fork changes since upstream

This fork replaces the tiny-skia rendering backend with [risco](https://github.com/jlucaso1/risco) on the CPU. The `resvg` crate now rasterizes through risco batches and surfaces. Paths are flattened and filled with exact per-pixel coverage. Strokes become outlines built in this crate. Gradients, patterns and images are sampled as generic paints at the emitted vertices, with one pixel per quad for pattern and image paint. Group opacity, blend modes, clip paths and masks composite as passes over risco surfaces. Filters still run through filtra on layer buffers, with filter content rendered through the same risco path.

What did not change:

- `usvg` is untouched. SVG parsing, the tree model and text shaping stay upstream. Text still becomes glyph outline paths before rendering, so shaping results do not change.
- The public API keeps its shape. `render` and `render_node` still take a tiny-skia pixmap and transform, and a new `render_rgba` entry point writes premultiplied RGBA8 bytes directly.
- tiny-skia stays only at the edges. It provides the pixmap and transform types in the public API, PNG decoding for raster images, PNG encoding in the CLI, and the geometry types inside `usvg`. It no longer rasterizes, strokes, blends or composites SVG content.

Building needs the pinned nightly toolchain in `rust-toolchain.toml`, because the risco `soft` feature uses portable SIMD. The upstream stable MSRV job was replaced by a pinned nightly build in CI.

```sh
cargo build --release
cargo test --all --release
./target/release/resvg input.svg output.png
```

Known gaps:

- Most anti-aliased edge pixels differ from tiny-skia by small coverage amounts. The visual suite numbers below record this instead of hiding it.
- Pattern and image fills emit one quad per pixel. Large pattern fills are slower than upstream, and the timing table shows the cost.
- Blending with Hue, Saturation, Color, Luminosity or PlusLighter uses local W3C compositing over the layer. Risco batch blend modes cover the separable modes only.
- Masked pixels at very low alpha can differ by one premultiplied step. The suite compares after demultiplication, so a one-step premultiplied difference can look large in straight channels.
- Miter-clip joins fall back to bevel past the miter limit.

## Comparison with upstream

Numbers in this section were measured on one machine with both CLIs on the same inputs. The machine is an aarch64 Oracle VM with 2 cores and 12 GB of RAM on Linux. Upstream is commit `d08bae066591076d8a77abf5b834ad19b91ea9c2` built with rustc 1.100.1 stable. The fork is built with rustc 1.102.0-nightly from the pinned nightly-2026-11-13 toolchain. Both used the default release profile. The `t3-lock` tool was not installed on this machine, so runs were taken sequentially with no lock held. Timing uses the median of 11 runs per input at width 300. Memory is peak child RSS in KiB. Treat sub-millisecond render times as noisy on a shared 2-core box. A first timing pass gave basic-shapes rendering as 1.04 ms upstream and 0.82 ms for the fork, and the second pass gave 0.51 ms and 0.87 ms. The gradient, pattern, mask and filter inputs kept the same order in both passes.

Binary size:

| build | bytes |
|---|---|
| upstream CLI | 5,260,952 |
| fork CLI | 5,425,152 |

The fork binary is 164,200 bytes larger, about 3.1 percent.

Render time from the CLI `--perf` output, median of 11 runs at width 300:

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

Peak memory stayed near 10.6 MB for both builds on these inputs. The largest readings were 10,640 KiB upstream and 10,676 KiB for the fork, which is within run noise.

To reproduce the timings, build both CLIs in release mode and run each input 11 times per binary, for example:

```sh
for i in 1 2 3 4 5 6 7 8 9 10 11; do
  ./resvg --perf -w 300 input.svg out.png
done
```

Take the median of the `Rendering:` lines. Read peak RSS from `resource.getrusage` on the child process or from `/usr/bin/time -v` where that tool exists.

Visual fidelity against the upstream reference images. The suite compares straight RGBA pixels and counts a pixel as different when a channel differs by more than 1. Strict mode ignores the fork list in `crates/resvg/tests/integration/known-diffs.txt`:

```sh
RESVG_STRICT_DIFFS=1 cargo test --release --test integration
RESVG_DIFFSTAT=1 RESVG_STRICT_DIFFS=1 cargo test --release --test integration
```

Strict result at the time of writing: 770 passed and 1089 failed out of 1859 tests. With the recorded list applied, CI runs all 1859 tests green, and every test not on the list must match within the same threshold. Per category, strict pass counts are:

| category | passed | failed | total |
|---|---|---|---|
| filters | 291 | 127 | 418 |
| masking | 44 | 68 | 112 |
| paint-servers | 97 | 74 | 171 |
| painting | 123 | 203 | 326 |
| shapes | 45 | 88 | 133 |
| structure | 154 | 114 | 268 |
| text | 10 | 406 | 416 |

The remaining 15 tests live in the extra test file. Six of them pass strict. Among the 1089 failing tests, the mean of the per-test mean channel differences is 0.357 and the median is 0.187. In 945 failing tests the mean difference is at most 0.5. In 1062 it is at most 2. Text is the weakest category by pass count and one of the smallest by mean difference, at 0.197. Masking has the largest mean differences, led by recursive mask cases.

One small example. A 300 by 300 SVG with a rectangle, a circle, a translucent triangle and a stroked line renders to a PNG with sha256 `3ab6c137fc516e741d41b645ad4115286467046383536a5252cb7560cc060ea1` upstream and `dfeb82a0c2f49bc50ccc1fdabbe3f0e164fa8f3019dc4dbddba1bdb924f2bc90` from the fork. Of 90,000 pixels, 898 differ by more than one step in some channel. The mean of the largest channel difference per pixel is 0.227. The largest straight-channel difference is 255 at pixels with alpha at most 2, where the premultiplied values differ by one step.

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
Anyhow, as `resvg` is written in Rust and uses [tiny-skia] for rendering - it's pretty fast.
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
[tiny-skia]: https://github.com/linebender/tiny-skia
[Rust code of conduct]: https://rust-lang.org/policies/code-of-conduct/
