# Bench results

Started at 2026-12-23T13:04:41.771659+00:00.
Machine. aarch64 CPU part 0xd0c, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5261768 bytes, stripped 3937992 bytes.
Fork commit 9a79c953ed938ad2f6e7af35d2f33aa9344969d1, binary 5574160 bytes, stripped 4200104 bytes.
Reps per file. 7. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 273.062 | 328.22 | 1.202 | 16292 | 16964 |
| icon-medium.svg | 10.639 | 9.977 | 0.9378 | 11288 | 11288 |
| icon-small.svg | 3.884 | 3.885 | 1.0003 | 11296 | 11292 |
| large-illustration.svg | 381.889 | 395.055 | 1.0345 | 30308 | 31444 |
| strokes.svg | 263.593 | 177.997 | 0.6753 | 14536 | 15492 |
| text-heavy.svg | 38.265 | 43.643 | 1.1405 | 19364 | 19660 |
