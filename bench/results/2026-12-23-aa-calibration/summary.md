# Bench results

Started at 2026-12-23T03:46:24.657593+00:00.
Machine. unknown, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5260848 bytes, stripped 3937992 bytes.
Fork commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5260848 bytes, stripped 3937992 bytes.
Reps per file. 7. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 654.701 | 648.426 | 0.9904 | 16336 | 16336 |
| icon-medium.svg | 23.848 | 24.904 | 1.0443 | 11356 | 11356 |
| icon-small.svg | 9.888 | 13.102 | 1.325 | 11364 | 11360 |
| large-illustration.svg | 1279.888 | 735.107 | 0.5744 | 30272 | 30292 |
| strokes.svg | 691.543 | 641.54 | 0.9277 | 14536 | 14548 |
| text-heavy.svg | 105.074 | 112.688 | 1.0725 | 19364 | 19364 |
