# Bench results

Started at 2026-12-23T10:44:48.162211+00:00.
Machine. aarch64 CPU part 0xd0c, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5261768 bytes, stripped 3937992 bytes.
Fork commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5261768 bytes, stripped 3937992 bytes.
Reps per file. 7. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 276.376 | 278.879 | 1.0091 | 16292 | 16292 |
| icon-medium.svg | 11.654 | 10.469 | 0.8983 | 11404 | 11404 |
| icon-small.svg | 3.971 | 3.925 | 0.9884 | 11416 | 11412 |
| large-illustration.svg | 390.97 | 386.443 | 0.9884 | 30376 | 30376 |
| strokes.svg | 267.817 | 284.721 | 1.0631 | 14544 | 14544 |
| text-heavy.svg | 43.76 | 46.465 | 1.0618 | 19364 | 19364 |
