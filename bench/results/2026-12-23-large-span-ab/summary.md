# Bench results

Started at 2026-12-23T13:02:01.107104+00:00.
Machine. aarch64 CPU part 0xd0c, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5261768 bytes, stripped 3937992 bytes.
Fork commit 9a79c953ed938ad2f6e7af35d2f33aa9344969d1, binary 5574160 bytes, stripped 4200104 bytes.
Reps per file. 7. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 277.365 | 329.159 | 1.1867 | 16292 | 16960 |
| icon-medium.svg | 11.257 | 9.273 | 0.8238 | 11400 | 11400 |
| icon-small.svg | 3.868 | 3.889 | 1.0054 | 11412 | 11408 |
| large-illustration.svg | 384.099 | 389.239 | 1.0134 | 30304 | 31448 |
| strokes.svg | 262.644 | 174.685 | 0.6651 | 14052 | 15484 |
| text-heavy.svg | 50.013 | 52.745 | 1.0546 | 19364 | 19660 |
