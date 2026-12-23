# Bench results

Started at 2026-12-23T04:29:55.561690+00:00.
Machine. aarch64 CPU part 0xd0c, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5260952 bytes, stripped 3937992 bytes.
Fork commit 13e4834a, binary 5425152 bytes, stripped 4069032 bytes.
Reps per file. 5. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 338.513 | 824.817 | 2.4366 | 16332 | 109596 |
| icon-medium.svg | 13.195 | 14.661 | 1.1111 | 11472 | 11472 |
| icon-small.svg | 5.034 | 4.868 | 0.967 | 11536 | 11536 |
| large-illustration.svg | 471.911 | 1238.724 | 2.6249 | 30288 | 52300 |
| strokes.svg | 331.998 | 410.984 | 1.2379 | 14548 | 15444 |
| text-heavy.svg | 57.998 | 68.681 | 1.1842 | 19364 | 19492 |
