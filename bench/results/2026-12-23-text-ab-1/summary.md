# Bench results

Started at 2026-12-23T14:14:29.993730+00:00.
Machine. aarch64 CPU part 0xd0c, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5261768 bytes, stripped 3937992 bytes.
Fork commit 03275f26276dcf9edd17571f29ed52a1f976de42, binary 5500592 bytes, stripped 4134568 bytes.
Reps per file. 7. Warmup runs excluded. Order alternates per rep.
CLI args for both binaries. ['--skip-system-fonts', '--use-fonts-dir', 'crates/resvg/tests/fonts'].

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 407.861 | 490.549 | 1.2027 | 16292 | 16420 |
| icon-medium.svg | 21.591 | 18.781 | 0.8699 | 11652 | 11652 |
| icon-small.svg | 10.881 | 11.496 | 1.0565 | 11476 | 11476 |
| large-illustration.svg | 481.136 | 519.147 | 1.079 | 30296 | 26072 |
| strokes.svg | 332.389 | 201.481 | 0.6062 | 14072 | 11672 |
| text-heavy-real.svg | 109.783 | 100.955 | 0.9196 | 23848 | 16336 |
| text-heavy.svg | 46.314 | 47.01 | 1.015 | 19108 | 11940 |
