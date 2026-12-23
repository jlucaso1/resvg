# Bench results

Started at 2026-12-23T12:54:13.436842+00:00.
Machine. aarch64 CPU part 0xd0c, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5261768 bytes, stripped 3937992 bytes.
Fork commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5261768 bytes, stripped 3937992 bytes.
Reps per file. 7. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 315.548 | 305.289 | 0.9675 | 16292 | 16292 |
| icon-medium.svg | 16.808 | 17.173 | 1.0217 | 11400 | 11400 |
| icon-small.svg | 5.065 | 6.542 | 1.2916 | 11584 | 11584 |
| large-illustration.svg | 484.649 | 543.712 | 1.1219 | 30288 | 30304 |
| strokes.svg | 319.358 | 316.514 | 0.9911 | 14544 | 14548 |
| text-heavy.svg | 50.174 | 45.848 | 0.9138 | 19364 | 19364 |
