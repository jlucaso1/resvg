# Bench results

Started at 2026-12-23T10:45:16.169999+00:00.
Machine. aarch64 CPU part 0xd0c, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5261768 bytes, stripped 3937992 bytes.
Fork commit de4a9a1071e8c365eaa05d99d3ac55bd049bac3f, binary 5571872 bytes, stripped 4200104 bytes.
Reps per file. 7. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 282.124 | 432.164 | 1.5318 | 16292 | 16964 |
| icon-medium.svg | 10.358 | 10.308 | 0.9952 | 11476 | 11476 |
| icon-small.svg | 3.941 | 3.948 | 1.0018 | 11484 | 11480 |
| large-illustration.svg | 597.054 | 967.915 | 1.6212 | 30360 | 31364 |
| strokes.svg | 268.878 | 207.094 | 0.7702 | 14536 | 15428 |
| text-heavy.svg | 40.246 | 47.228 | 1.1735 | 19364 | 19532 |
