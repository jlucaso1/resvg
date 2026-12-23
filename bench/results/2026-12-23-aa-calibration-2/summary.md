# Bench results

Started at 2026-12-23T03:47:16.328877+00:00.
Machine. unknown, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5260848 bytes, stripped 3937992 bytes.
Fork commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5260848 bytes, stripped 3937992 bytes.
Reps per file. 7. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 731.147 | 753.764 | 1.0309 | 16336 | 16336 |
| icon-medium.svg | 29.473 | 27.349 | 0.9279 | 11348 | 11348 |
| icon-small.svg | 10.653 | 10.323 | 0.969 | 11360 | 11356 |
| large-illustration.svg | 923.363 | 937.774 | 1.0156 | 30292 | 30292 |
| strokes.svg | 683.731 | 606.238 | 0.8867 | 14532 | 14512 |
| text-heavy.svg | 92.698 | 100.339 | 1.0824 | 19364 | 19364 |
