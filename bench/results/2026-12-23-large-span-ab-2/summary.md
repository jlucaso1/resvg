# Bench results

Started at 2026-12-23T13:02:43.693668+00:00.
Machine. aarch64 CPU part 0xd0c, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5261768 bytes, stripped 3937992 bytes.
Fork commit 9a79c953ed938ad2f6e7af35d2f33aa9344969d1, binary 5574160 bytes, stripped 4200104 bytes.
Reps per file. 7. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 284.134 | 333.236 | 1.1728 | 16292 | 16964 |
| icon-medium.svg | 10.585 | 9.48 | 0.8956 | 11396 | 11396 |
| icon-small.svg | 3.871 | 3.93 | 1.0152 | 11412 | 11408 |
| large-illustration.svg | 382.935 | 394.339 | 1.0298 | 30304 | 31452 |
| strokes.svg | 266.381 | 172.735 | 0.6485 | 14048 | 15492 |
| text-heavy.svg | 38.745 | 42.768 | 1.1038 | 19364 | 19660 |
