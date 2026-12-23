# Bench results

Started at 2026-12-23T05:18:52.763904+00:00.
Machine. aarch64 CPU part 0xd0c, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit feb931ab, binary 5424992 bytes, stripped 4069032 bytes.
Fork commit 21c1317e, binary 5432064 bytes, stripped 4069032 bytes.
Reps per file. 5. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 3490.476 | 3607.419 | 1.0335 | 109524 | 33740 |
| icon-medium.svg | 105.724 | 92.231 | 0.8724 | 11512 | 11460 |
| icon-small.svg | 47.526 | 44.03 | 0.9264 | 11520 | 11520 |
| large-illustration.svg | 5262.706 | 6520.817 | 1.2391 | 52276 | 52300 |
| strokes.svg | 1689.909 | 1752.395 | 1.037 | 14964 | 15448 |
| text-heavy.svg | 293.12 | 312.746 | 1.067 | 19492 | 19492 |
